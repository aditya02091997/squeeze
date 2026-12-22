use crate::state::{
    encoder_cache_key, os_version, read_encoder_cache, write_encoder_cache, AppState, Detected, FileItem,
};
use base64::Engine as _;
use engine::estimate::{instant_for_res, refined_bytes};
use engine::ffargs::EncoderKind;
use engine::intake::{expand_paths, Rejected};
use engine::naming::{output_name, unique_path_avoiding};
use engine::plan::{cap_at_source, free_bytes, plan_job, resolution_options, target_option as engine_target_option};
use engine::plan::{ResOption, TargetOption};
use engine::probe::VideoInfo;
use engine::queue::{fmt_bytes, run_queue, summary_text, ItemEvent, QueueConfig, QueueItem, QueueSummary};
use engine::runner::{probe, thumbnail, CancelToken, Tools};
use engine::sizing::{available_resolutions, output_dims, Choice, Codec, Res, AUDIO_KBPS};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_notification::NotificationExt;

const TARGET_PRESETS_MB: [f64; 5] = [10.0, 20.0, 25.0, 50.0, 100.0];
const FFMPEG_NOT_FOUND: &str = "FFmpeg not found";

// ---------- helpers ----------

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

fn tools(st: &AppState) -> Result<&Tools, String> {
    st.tools.as_ref().ok_or_else(|| FFMPEG_NOT_FOUND.to_string())
}

fn detected(st: &AppState) -> Result<&Detected, String> {
    st.detected.get().ok_or_else(|| "Not initialized".to_string())
}

/// The encoder that instant/refined estimates assume: the first hardware
/// encoder for the codec, else software (same pick the export queue makes).
fn estimate_encoder(encoders: &[(EncoderKind, Codec)], codec: Codec) -> EncoderKind {
    encoders
        .iter()
        .find(|(e, c)| e.is_hardware() && *c == codec)
        .map(|(e, _)| *e)
        .unwrap_or(EncoderKind::Software)
}

fn hw_slots(encoder: EncoderKind) -> usize {
    match encoder {
        EncoderKind::VideoToolbox => 2,
        EncoderKind::Nvenc => 3,
        _ => 1,
    }
}

/// A file never upscales: presets above its short edge fall back to Original.
fn effective_res(info: &VideoInfo, res: Res) -> Res {
    if available_resolutions(info.width, info.height).contains(&res) { res } else { Res::Original }
}

fn audio_for(info: &VideoInfo) -> u32 {
    if info.has_audio { AUDIO_KBPS } else { 0 }
}

fn instant_file_bytes(info: &VideoInfo, res: Res, codec: Codec, enc: EncoderKind) -> u64 {
    cap_at_source(info, instant_for_res(info.width, info.height, info.fps, info.duration_s,
        effective_res(info, res), codec, enc, audio_for(info)))
}

/// Single-file export: the path the user picked in the save dialog, always
/// ending in `.mp4` (output is MP4 only), and never an existing file. A typed
/// video extension (`.mov`, `.mkv`, ...) is replaced; any other suffix
/// (`my.final`) is kept as part of the name and `.mp4` is appended. A video
/// extension the save panel already suffixed (`typed.mov.mp4`) is dropped.
pub fn single_file_output(picked: &Path) -> PathBuf {
    let ext = picked.extension().map(|e| e.to_string_lossy().to_ascii_lowercase());
    let p = match ext.as_deref() {
        // `typed.mov.mp4`: the macOS save panel appended .mp4 to a typed video extension.
        Some("mp4") => match picked.file_stem().map(Path::new) {
            Some(stem) if engine::probe::is_supported_path(stem) => picked.with_file_name(stem).with_extension("mp4"),
            _ => picked.to_path_buf(),
        },
        Some(_) if engine::probe::is_supported_path(picked) => picked.with_extension("mp4"),
        Some(_) => {
            let mut s = picked.as_os_str().to_os_string();
            s.push(".mp4");
            PathBuf::from(s)
        }
        None => picked.with_extension("mp4"),
    };
    unique_path_avoiding(&p, &[])
}

pub fn disk_space_error(needed: u64, free: Option<u64>) -> Option<String> {
    match free {
        Some(free) if free < needed => {
            Some(format!("Not enough free space: needs ~{}, {} free", fmt_bytes(needed), fmt_bytes(free)))
        }
        _ => None,
    }
}

pub fn notification_body(s: &QueueSummary) -> Option<String> {
    if s.cancelled {
        return None;
    }
    if s.done == 0 && !s.failed.is_empty() {
        return Some(format!("Export failed: {}", s.failed[0].1));
    }
    Some(summary_text(s))
}

/// The export slot, held from before the export's first await so a Cancel that
/// arrives during validation (free-space check, etc.) reaches it. Dropping the
/// claim frees the slot; `hand_off` leaves it set for the queue thread to clear.
struct ExportClaim<'a> {
    slot: &'a Mutex<Option<CancelToken>>,
    token: CancelToken,
    armed: bool,
}

impl ExportClaim<'_> {
    fn token(&self) -> &CancelToken {
        &self.token
    }

    fn hand_off(mut self) -> CancelToken {
        self.armed = false;
        self.token.clone()
    }
}

impl Drop for ExportClaim<'_> {
    fn drop(&mut self) {
        if self.armed {
            *self.slot.lock().unwrap() = None;
        }
    }
}

fn claim_export(slot: &Mutex<Option<CancelToken>>, background: bool) -> Result<ExportClaim<'_>, String> {
    let mut s = slot.lock().unwrap();
    if s.is_some() {
        return Err("An export is already running".into());
    }
    let token = CancelToken::new();
    token.set_low_priority(background);
    *s = Some(token.clone());
    Ok(ExportClaim { slot, token, armed: true })
}

fn cancel_slot(slot: &Mutex<Option<CancelToken>>) {
    if let Some(t) = slot.lock().unwrap().as_ref() {
        t.cancel();
    }
}

/// What the UI gets when Cancel lands before the queue started: nothing was written.
fn cancelled_before_start() -> QueueDone {
    QueueDone { summary: QueueSummary { cancelled: true, ..Default::default() }, text: String::new() }
}

fn thumb_data_url(bytes: &[u8]) -> String {
    format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes))
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.to_string_lossy().into_owned())
}

// ---------- DTOs ----------

#[derive(Serialize, Clone, Copy)]
#[serde(rename_all = "camelCase")]
pub struct EncoderDto {
    pub kind: EncoderKind,
    pub codec: Codec,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InitResult {
    pub encoders: Vec<EncoderDto>,
    pub has_hardware: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AddResult {
    pub added: Vec<FileItem>,
    pub rejected: Vec<Rejected>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Options {
    pub resolutions: Vec<ResOption>,
    pub targets: Vec<TargetOption>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct EstimateRefined {
    pub res: Res,
    pub codec: Codec,
    pub total_bytes: u64,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct QueueDone {
    pub summary: QueueSummary,
    pub text: String,
}

#[derive(Deserialize, Debug, Clone, PartialEq)]
#[serde(untagged)]
pub enum Dest {
    File { file: PathBuf },
    Folder { folder: PathBuf },
}

// ---------- commands ----------

#[tauri::command]
pub async fn init(app: AppHandle, state: State<'_, AppState>) -> Result<InitResult, String> {
    let tools = tools(&state)?.clone();
    let det = match state.detected.get() {
        Some(d) => d.clone(),
        None => {
            let cache_path = app.path().app_data_dir().ok().map(|d| d.join("encoders.json"));
            let d = tauri::async_runtime::spawn_blocking(move || {
                let key = encoder_cache_key(&tools.ffmpeg, std::env::consts::OS, &os_version());
                let cached = cache_path
                    .as_ref()
                    .and_then(|p| std::fs::read_to_string(p).ok())
                    .and_then(|t| read_encoder_cache(&t, &key));
                cached.unwrap_or_else(|| {
                    let d = Detected {
                        encoders: engine::runner::detect_encoders(&tools),
                        caps: engine::runner::detect_caps(&tools),
                    };
                    if let Some(p) = &cache_path {
                        if let Some(dir) = p.parent() {
                            let _ = std::fs::create_dir_all(dir);
                        }
                        let _ = std::fs::write(p, write_encoder_cache(&key, &d));
                    }
                    d
                })
            })
            .await
            .map_err(err)?;
            let _ = state.detected.set(d);
            state.detected.get().unwrap().clone()
        }
    };
    Ok(InitResult {
        has_hardware: det.encoders.iter().any(|(e, _)| e.is_hardware()),
        encoders: det.encoders.iter().map(|&(kind, codec)| EncoderDto { kind, codec }).collect(),
    })
}

#[tauri::command]
pub async fn add_paths(app: AppHandle, paths: Vec<PathBuf>) -> Result<AddResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let st = app.state::<AppState>();
        let tools = tools(&st)?;
        let (found, mut rejected) = expand_paths(&paths);
        let existing: Vec<PathBuf> = st.files.lock().unwrap().iter().map(|f| f.path.clone()).collect();
        let found: Vec<PathBuf> = found.into_iter().filter(|p| !existing.contains(p)).collect();

        // Probe + thumbnail in parallel with a bounded pool, keeping input order.
        let slots: Vec<Mutex<Option<Result<(VideoInfo, String), String>>>> =
            found.iter().map(|_| Mutex::new(None)).collect();
        let next = AtomicUsize::new(0);
        let workers = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(2, 8);
        std::thread::scope(|s| {
            for _ in 0..workers.min(found.len()) {
                s.spawn(|| loop {
                    let i = next.fetch_add(1, Ordering::SeqCst);
                    let Some(path) = found.get(i) else { break };
                    let r = probe(tools, path).map(|info| {
                        let thumb = thumbnail(tools, path, info.duration_s)
                            .map(|b| thumb_data_url(&b))
                            .unwrap_or_default();
                        (info, thumb)
                    });
                    *slots[i].lock().unwrap() = Some(r);
                });
            }
        });

        let mut added = Vec::new();
        let mut files = st.files.lock().unwrap();
        for (path, slot) in found.into_iter().zip(slots) {
            match slot.into_inner().unwrap() {
                Some(Ok((info, thumb))) => {
                    if files.iter().any(|f| f.path == path) {
                        continue;
                    }
                    let id = (st.next_id.fetch_add(1, Ordering::SeqCst) + 1).to_string();
                    let item = FileItem {
                        id,
                        name: file_name(&path),
                        size_bytes: info.size_bytes,
                        path,
                        info,
                        thumb,
                    };
                    files.push(item.clone());
                    added.push(item);
                }
                Some(Err(reason)) => rejected.push(Rejected { name: file_name(&path), reason }),
                None => rejected.push(Rejected { name: file_name(&path), reason: "Can't read this file".into() }),
            }
        }
        Ok(AddResult { added, rejected })
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub fn remove_file(state: State<'_, AppState>, id: String) {
    state.files.lock().unwrap().retain(|f| f.id != id);
}

#[tauri::command]
pub fn clear_files(state: State<'_, AppState>) {
    state.files.lock().unwrap().clear();
}

fn infos(st: &AppState) -> Vec<VideoInfo> {
    st.files.lock().unwrap().iter().map(|f| f.info.clone()).collect()
}

#[tauri::command]
pub fn options(state: State<'_, AppState>, codec: Codec) -> Result<Options, String> {
    let enc = estimate_encoder(&detected(&state)?.encoders, codec);
    let infos = infos(&state);
    Ok(Options {
        resolutions: resolution_options(&infos, codec, enc),
        targets: TARGET_PRESETS_MB.iter().map(|&mb| engine_target_option(&infos, mb, codec)).collect(),
    })
}

#[tauri::command]
pub fn target_option(state: State<'_, AppState>, mb: f64, codec: Codec) -> Result<TargetOption, String> {
    if !(mb.is_finite() && mb > 0.0) {
        return Err("Enter a size above 0 MB".into());
    }
    Ok(engine_target_option(&infos(&state), mb, codec))
}

#[tauri::command]
pub async fn refine(app: AppHandle, state: State<'_, AppState>, res: Res, codec: Codec) -> Result<(), String> {
    let tools = tools(&state)?.clone();
    let det = detected(&state)?.clone();
    let token = CancelToken::new();
    token.set_low_priority(true);
    if let Some(old) = state.refine.lock().unwrap().replace(token.clone()) {
        old.cancel();
    }
    let files: Vec<FileItem> = state.files.lock().unwrap().clone();
    let enc = estimate_encoder(&det.encoders, codec);

    std::thread::spawn(move || {
        let st = app.state::<AppState>();
        let mut total = 0u64;
        for f in &files {
            if token.is_cancelled() {
                return;
            }
            let eff = effective_res(&f.info, res);
            let key = (f.path.clone(), eff, codec);
            if let Some(&b) = st.refine_cache.lock().unwrap().get(&key) {
                total += b;
                continue;
            }
            let (w, h) = output_dims(f.info.width, f.info.height, eff);
            match refined_bytes(&tools, &f.path, &f.info, w, h, codec, enc, det.caps, AUDIO_KBPS, &token) {
                Ok(b) => {
                    let b = cap_at_source(&f.info, b);
                    st.refine_cache.lock().unwrap().insert(key, b);
                    total += b;
                }
                Err(_) if token.is_cancelled() => return,
                // A sample that won't encode: fall back to the instant figure.
                Err(_) => total += instant_file_bytes(&f.info, res, codec, enc),
            }
        }
        // Only report if still the newest refine and the file list is unchanged.
        let ids: Vec<String> = files.iter().map(|f| f.id.clone()).collect();
        let now: Vec<String> = st.files.lock().unwrap().iter().map(|f| f.id.clone()).collect();
        if token.is_cancelled() || ids != now {
            return;
        }
        let _ = app.emit("estimate-refined", EstimateRefined { res, codec, total_bytes: total });
    });
    Ok(())
}

#[tauri::command]
pub fn suggested_name(state: State<'_, AppState>, choice: Choice, codec: Codec) -> Result<String, String> {
    let files = state.files.lock().unwrap();
    let f = files.first().ok_or("No files")?;
    let choice = match choice {
        Choice::Resolution(r) => Choice::Resolution(effective_res(&f.info, r)),
        c => c,
    };
    Ok(output_name(&f.path, &choice, codec))
}

fn total_estimate(st: &AppState, files: &[FileItem], choice: Choice, codec: Codec, enc: EncoderKind) -> u64 {
    match choice {
        Choice::TargetMb(mb) => {
            let infos: Vec<VideoInfo> = files.iter().map(|f| f.info.clone()).collect();
            engine_target_option(&infos, mb, codec).total_bytes
        }
        Choice::Resolution(res) => {
            let cache = st.refine_cache.lock().unwrap();
            files
                .iter()
                .map(|f| {
                    let key = (f.path.clone(), effective_res(&f.info, res), codec);
                    cache.get(&key).copied().unwrap_or_else(|| instant_file_bytes(&f.info, res, codec, enc))
                })
                .sum()
        }
    }
}

#[tauri::command]
pub async fn export(
    app: AppHandle,
    state: State<'_, AppState>,
    choice: Choice,
    codec: Codec,
    dest: Dest,
    background: bool,
) -> Result<(), String> {
    let tools = tools(&state)?.clone();
    let det = detected(&state)?.clone();
    if let Choice::TargetMb(mb) = choice {
        if !(mb.is_finite() && mb > 0.0) {
            return Err("Enter a size above 0 MB".into());
        }
    }
    // Claim the slot before any await; any early return below frees it.
    let claim = claim_export(&state.export, background)?;
    let files: Vec<FileItem> = state.files.lock().unwrap().clone();
    if files.is_empty() {
        return Err("No files to export".into());
    }
    let out_dir = match &dest {
        Dest::File { file } => file.parent().map(Path::to_path_buf).unwrap_or_default(),
        Dest::Folder { folder } => folder.clone(),
    };
    if !out_dir.is_dir() {
        return Err("The destination folder doesn't exist".into());
    }
    if matches!(dest, Dest::File { .. }) && files.len() != 1 {
        return Err("A file destination needs exactly one video".into());
    }

    let enc = estimate_encoder(&det.encoders, codec);
    let needed = total_estimate(&state, &files, choice, codec, enc);
    let free = {
        let d = out_dir.clone();
        tauri::async_runtime::spawn_blocking(move || free_bytes(&d)).await.map_err(err)?
    };
    if let Some(e) = disk_space_error(needed, free) {
        return Err(e);
    }
    if claim.token().is_cancelled() {
        drop(claim);
        let _ = app.emit("queue-done", cancelled_before_start());
        return Ok(());
    }
    let token = claim.hand_off();
    // Free the machine for the real work.
    if let Some(r) = state.refine.lock().unwrap().take() {
        r.cancel();
    }

    let mut taken: Vec<PathBuf> = Vec::new();
    let items: Vec<QueueItem> = files
        .iter()
        .map(|f| {
            let mut job = plan_job(&f.info, &f.path, choice, codec, &out_dir, &taken);
            if let Dest::File { file } = &dest {
                job.output = single_file_output(file);
            }
            taken.push(job.output.clone());
            QueueItem { id: f.id.clone(), input: f.path.clone(), info: f.info.clone(), job }
        })
        .collect();

    let cfg = QueueConfig {
        codec,
        encoders: det.encoders.clone(),
        caps: det.caps,
        hw_slots: hw_slots(enc),
        sw_slots: 1,
    };

    std::thread::spawn(move || {
        let emitter = app.clone();
        let summary = run_queue(&tools, items, &cfg, &token, move |e: ItemEvent| {
            let _ = emitter.emit("item-event", e);
        });
        *app.state::<AppState>().export.lock().unwrap() = None;
        let _ = app.emit("queue-done", QueueDone { text: summary_text(&summary), summary: summary.clone() });
        if let Some(body) = notification_body(&summary) {
            let _ = app.notification().builder().title("Squeeze").body(body).show();
        }
    });
    Ok(())
}

#[tauri::command]
pub fn cancel_export(state: State<'_, AppState>) {
    cancel_slot(&state.export);
}

#[tauri::command]
pub fn set_background(state: State<'_, AppState>, on: bool) {
    if let Some(t) = state.export.lock().unwrap().as_ref() {
        t.set_low_priority(on);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_estimates_never_exceed_the_source() {
        let info = VideoInfo {
            width: 1280, height: 720, rotation: 0, fps: 30.0, duration_s: 60.0, size_bytes: 2_000_000,
            has_audio: true, hdr: false, video_codec: "vp9".into(), creation_time: None,
        };
        // The uncapped Original estimate is 7_747_430 (engine plan tests).
        assert_eq!(instant_file_bytes(&info, Res::Original, Codec::H264, EncoderKind::Software), 2_000_000);
    }

    #[test]
    fn single_file_output_never_overwrites() {
        let dir = std::env::temp_dir().join(format!("squeeze-single-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let want = dir.join("clip_720p.mp4");
        assert_eq!(single_file_output(&want), want);
        assert_eq!(single_file_output(&dir.join("clip")), dir.join("clip.mp4"));
        std::fs::write(&want, b"x").unwrap();
        assert_eq!(single_file_output(&want), dir.join("clip_720p (2).mp4"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn single_file_output_is_always_mp4() {
        let dir = std::env::temp_dir().join(format!("squeeze-single-ext-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // A typed non-mp4 extension is replaced (the output is MP4 only).
        assert_eq!(single_file_output(&dir.join("clip.mov")), dir.join("clip.mp4"));
        assert_eq!(single_file_output(&dir.join("clip.mkv")), dir.join("clip.mp4"));
        // An unknown "extension" is part of the name: .mp4 is appended, not substituted.
        assert_eq!(single_file_output(&dir.join("my.final")), dir.join("my.final.mp4"));
        // Any-case .mp4 is kept as typed.
        assert_eq!(single_file_output(&dir.join("CLIP.MP4")), dir.join("CLIP.MP4"));
        // The macOS save panel appends .mp4 to a typed video extension: drop the typed one.
        assert_eq!(single_file_output(&dir.join("typed.mov.mp4")), dir.join("typed.mp4"));
        assert_eq!(single_file_output(&dir.join("clip.MKV.mp4")), dir.join("clip.mp4"));
        assert_eq!(single_file_output(&dir.join("clip.mp4.mp4")), dir.join("clip.mp4"));
        // A non-video suffix before .mp4 stays part of the name.
        assert_eq!(single_file_output(&dir.join("my.final.mp4")), dir.join("my.final.mp4"));
        // The corrected name still never overwrites.
        std::fs::write(dir.join("clip.mp4"), b"x").unwrap();
        assert_eq!(single_file_output(&dir.join("clip.mov")), dir.join("clip (2).mp4"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn export_claim_is_cancellable_before_the_queue_starts() {
        let slot: Mutex<Option<CancelToken>> = Mutex::new(None);
        let claim = claim_export(&slot, false).unwrap();
        // A second export is refused while the first holds the slot.
        assert_eq!(claim_export(&slot, false).err().as_deref(), Some("An export is already running"));
        // Cancel during validation (e.g. the free-space check) reaches this export.
        cancel_slot(&slot);
        assert!(claim.token().is_cancelled());
        let done = cancelled_before_start();
        assert!(done.summary.cancelled);
        assert_eq!((done.summary.done, done.text.as_str()), (0, ""));
        assert_eq!(notification_body(&done.summary), None);
        // Abandoning the claim (error or early cancel) frees the slot.
        drop(claim);
        assert!(slot.lock().unwrap().is_none());
        // Handing off keeps the token in the slot for the queue thread to clear.
        let token = claim_export(&slot, true).unwrap().hand_off();
        assert!(token.low_priority());
        assert!(slot.lock().unwrap().is_some());
    }

    #[test]
    fn disk_space_error_text() {
        assert_eq!(
            disk_space_error(2_100_000_000, Some(58_000_000)).as_deref(),
            Some(if cfg!(windows) {
                "Not enough free space: needs ~2.0 GB, 55 MB free"
            } else {
                "Not enough free space: needs ~2.1 GB, 58 MB free"
            })
        );
        assert_eq!(disk_space_error(10, Some(10)), None);
        assert_eq!(disk_space_error(10, None), None);
    }

    #[test]
    fn notification_body_rules() {
        let mut s = QueueSummary { done: 1, in_bytes: 690_000_000, out_bytes: 19_000_000, ..Default::default() };
        let expected = if cfg!(windows) { "1 video · 658 MB → 18 MB" } else { "1 video · 690 MB → 19 MB" };
        assert_eq!(notification_body(&s).as_deref(), Some(expected));
        s.cancelled = true;
        assert_eq!(notification_body(&s), None);
        let s = QueueSummary { failed: vec![("1".into(), "Invalid data".into())], ..Default::default() };
        assert_eq!(notification_body(&s).as_deref(), Some("Export failed: Invalid data"));
    }

    #[test]
    fn slots_and_estimate_encoder() {
        assert_eq!(hw_slots(EncoderKind::VideoToolbox), 2);
        assert_eq!(hw_slots(EncoderKind::Nvenc), 3);
        assert_eq!(hw_slots(EncoderKind::Software), 1);
        let encs = [(EncoderKind::VideoToolbox, Codec::H264), (EncoderKind::Software, Codec::Hevc)];
        assert_eq!(estimate_encoder(&encs, Codec::H264), EncoderKind::VideoToolbox);
        assert_eq!(estimate_encoder(&encs, Codec::Hevc), EncoderKind::Software);
    }

    #[test]
    fn dest_deserializes_both_shapes() {
        let f: Dest = serde_json::from_str(r#"{"file":"/a/b.mp4"}"#).unwrap();
        assert_eq!(f, Dest::File { file: "/a/b.mp4".into() });
        let d: Dest = serde_json::from_str(r#"{"folder":"/a"}"#).unwrap();
        assert_eq!(d, Dest::Folder { folder: "/a".into() });
    }
}

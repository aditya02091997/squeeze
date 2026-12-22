//! The export queue: hardware and software workers pull from one shared queue, with
//! hardware-to-software fallback, cancel, background mode and a batch summary.

use crate::ffargs::{build_args, Caps, EncodeJob, EncoderKind};
use crate::naming::unique_path_avoiding;
use crate::plan::{redo_rate, PlannedJob};
use crate::probe::VideoInfo;
use crate::runner::{run_ffmpeg, CancelToken, EncodeError, Tools};
use crate::sizing::Codec;
use serde::Serialize;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct QueueItem {
    pub id: String,
    pub input: PathBuf,
    pub info: VideoInfo,
    pub job: PlannedJob,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum ItemEvent {
    Progress { id: String, fraction: f64, eta_s: Option<f64> },
    /// The first encode came out bigger than the source; a second, smaller one starts.
    Redoing { id: String },
    /// `output` is the path actually written (after collision renaming).
    Done { id: String, bytes: u64, output: String },
    Failed { id: String, reason: String },
    Cancelled { id: String },
}

#[derive(Debug, Clone)]
pub struct QueueConfig {
    pub codec: Codec,
    /// Working encoders found at startup.
    pub encoders: Vec<(EncoderKind, Codec)>,
    pub caps: Caps,
    pub hw_slots: usize,
    pub sw_slots: usize,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueSummary {
    /// Items that finished.
    pub done: usize,
    /// `(id, reason)` for each failed item.
    pub failed: Vec<(String, String)>,
    /// Source bytes of the finished items.
    pub in_bytes: u64,
    /// Output bytes of the finished items.
    pub out_bytes: u64,
    pub cancelled: bool,
}

const OUTPUT_EXISTS: &str = "Output file already exists";
const PROGRESS_INTERVAL: Duration = Duration::from_millis(250);
const BACKGROUND_POLL: Duration = Duration::from_millis(100);

fn background_threads() -> u32 {
    let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2) as u32;
    (cores / 2).max(1)
}

fn encode(
    tools: &Tools,
    item: &QueueItem,
    cfg: &QueueConfig,
    encoder: EncoderKind,
    control: &CancelToken,
    on_event: &(impl Fn(ItemEvent) + Send + Sync),
) -> Result<(), EncodeError> {
    let job = &item.job;
    if std::fs::symlink_metadata(&job.output).is_ok() {
        return Err(EncodeError::Failed(OUTPUT_EXISTS.to_string()));
    }
    let threads = (encoder == EncoderKind::Software && control.low_priority()).then(background_threads);
    let args = build_args(&EncodeJob {
        input: &item.input,
        output: &job.output,
        info: &item.info,
        codec: cfg.codec,
        encoder,
        rate: job.rate,
        width: job.width,
        height: job.height,
        // 0 means a silent source: `None` maps to `-an`.
        audio_kbps: (job.audio_kbps > 0).then_some(job.audio_kbps),
        threads,
        range: None,
        caps: cfg.caps,
    });
    let mut last: Option<Instant> = None;
    run_ffmpeg(tools, &args, item.info.duration_s, control, |p| {
        if last.is_none_or(|t| t.elapsed() >= PROGRESS_INTERVAL) {
            last = Some(Instant::now());
            on_event(ItemEvent::Progress { id: item.id.clone(), fraction: p.fraction(), eta_s: p.eta_s() });
        }
    })
}

fn len(p: &Path) -> u64 {
    std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)
}

/// A finished fixed-quality export bigger than its source is redone at the
/// source's size. The first encode is set aside until the redo finishes, and the
/// smaller of the two is kept; a failed redo keeps the first, a cancel keeps neither.
/// `announce` is called once the redo is about to start.
fn redo_if_bigger(
    item: &QueueItem,
    run: &impl Fn(&QueueItem) -> Result<(), EncodeError>,
    announce: impl Fn(),
) -> Result<(), EncodeError> {
    let out = &item.job.output;
    let first_bytes = len(out);
    let Some(rate) = redo_rate(&item.info, &item.job, first_bytes) else { return Ok(()) };
    let name = out.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let aside = unique_path_avoiding(&out.with_file_name(format!(".{name}.first")), &[]);
    if std::fs::rename(out, &aside).is_err() {
        return Ok(());
    }
    // Dot-files are hidden on macOS but not on Windows.
    set_hidden(&aside, true);
    announce();
    let mut redo = item.clone();
    redo.job.rate = rate;
    let keep_first = |remove_out: bool| {
        if remove_out {
            let _ = std::fs::remove_file(out);
        }
        set_hidden(&aside, false);
        std::fs::rename(&aside, out).map_err(|e| EncodeError::Failed(e.to_string()))
    };
    match run(&redo) {
        Ok(()) if len(out) < first_bytes => {
            let _ = std::fs::remove_file(&aside);
            Ok(())
        }
        Ok(()) => keep_first(true),
        Err(EncodeError::Cancelled) => {
            let _ = std::fs::remove_file(&aside);
            Err(EncodeError::Cancelled)
        }
        Err(EncodeError::Failed(_)) => keep_first(false),
    }
}

/// Runs every item, emitting events as they happen, and returns the batch summary.
pub fn run_queue(
    tools: &Tools,
    items: Vec<QueueItem>,
    cfg: &QueueConfig,
    control: &CancelToken,
    on_event: impl Fn(ItemEvent) + Send + Sync,
) -> QueueSummary {
    let queue = Mutex::new(VecDeque::from(items));
    let summary = Mutex::new(QueueSummary::default());

    let hardware = cfg
        .encoders
        .iter()
        .find(|(e, c)| e.is_hardware() && *c == cfg.codec)
        .map(|(e, _)| *e);
    let mut workers: Vec<EncoderKind> = Vec::new();
    if let Some(hw) = hardware {
        workers.extend(std::iter::repeat_n(hw, cfg.hw_slots));
    }
    workers.extend(std::iter::repeat_n(EncoderKind::Software, cfg.sw_slots));
    if workers.is_empty() {
        workers.push(EncoderKind::Software);
    }

    let (queue, summary, on_event) = (&queue, &summary, &on_event);
    std::thread::scope(|s| {
        for (index, encoder) in workers.into_iter().enumerate() {
            s.spawn(move || loop {
                if control.is_cancelled() {
                    break;
                }
                // Background mode: only the first worker takes new jobs.
                if index > 0 && control.low_priority() {
                    if queue.lock().unwrap().is_empty() {
                        break;
                    }
                    std::thread::sleep(BACKGROUND_POLL);
                    continue;
                }
                let Some(item) = queue.lock().unwrap().pop_front() else { break };

                if control.is_cancelled() {
                    on_event(ItemEvent::Cancelled { id: item.id });
                    continue;
                }

                let run = |it: &QueueItem| {
                    let mut result = encode(tools, it, cfg, encoder, control, on_event);
                    let retry = matches!(&result, Err(EncodeError::Failed(r)) if r != OUTPUT_EXISTS);
                    if encoder.is_hardware() && retry && !control.is_cancelled() {
                        result = encode(tools, it, cfg, EncoderKind::Software, control, on_event);
                    }
                    result
                };
                let mut result = run(&item);
                if result.is_ok() && !control.is_cancelled() {
                    result = redo_if_bigger(&item, &run, || on_event(ItemEvent::Redoing { id: item.id.clone() }));
                }

                let event = match result {
                    Ok(()) => {
                        let bytes = len(&item.job.output);
                        let mut sum = summary.lock().unwrap();
                        sum.done += 1;
                        sum.in_bytes += item.info.size_bytes;
                        sum.out_bytes += bytes;
                        ItemEvent::Done { id: item.id, bytes, output: item.job.output.to_string_lossy().into_owned() }
                    }
                    Err(EncodeError::Cancelled) => ItemEvent::Cancelled { id: item.id },
                    Err(EncodeError::Failed(reason)) => {
                        summary.lock().unwrap().failed.push((item.id.clone(), reason.clone()));
                        ItemEvent::Failed { id: item.id, reason }
                    }
                };
                on_event(event);
            });
        }
    });

    // Anything still queued never started.
    for item in queue.lock().unwrap().drain(..) {
        on_event(ItemEvent::Cancelled { id: item.id });
    }
    let mut summary = summary.lock().unwrap().clone();
    summary.cancelled = control.is_cancelled();
    summary
}

/// Sets or clears the Windows hidden attribute; does nothing elsewhere.
#[cfg(windows)]
fn set_hidden(p: &Path, hidden: bool) {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileAttributesW, SetFileAttributesW, FILE_ATTRIBUTE_HIDDEN, INVALID_FILE_ATTRIBUTES,
    };
    let wide: Vec<u16> = p.as_os_str().encode_wide().chain(Some(0)).collect();
    unsafe {
        let attrs = GetFileAttributesW(wide.as_ptr());
        if attrs == INVALID_FILE_ATTRIBUTES {
            return;
        }
        let attrs = if hidden { attrs | FILE_ATTRIBUTE_HIDDEN } else { attrs & !FILE_ATTRIBUTE_HIDDEN };
        SetFileAttributesW(wide.as_ptr(), attrs);
    }
}

#[cfg(not(windows))]
fn set_hidden(_: &Path, _: bool) {}

#[cfg(all(windows, test))]
fn is_hidden(p: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    std::fs::metadata(p).map(|m| m.file_attributes() & 0x2 != 0).unwrap_or(false)
}

/// Sizes in the platform's units: binary on Windows (as Explorer shows them), decimal elsewhere.
pub fn fmt_bytes(b: u64) -> String {
    fmt_bytes_in(b, cfg!(windows))
}

/// "19 MB", "2.1 GB". `binary`: 1 MB = 1024² bytes (Windows Explorer); else 1 MB = 10⁶ bytes.
pub fn fmt_bytes_in(b: u64, binary: bool) -> String {
    // Round to each unit's display precision before choosing it, so 999.6 MB reads
    // "1.0 GB" rather than "1000 MB", and 0.99995 MB reads "1 MB" rather than "1.0 MB".
    let (mb_size, per_gb) = if binary { (1_048_576.0, 1024.0) } else { (1e6, 1000.0) };
    let mb = b as f64 / mb_size;
    let gb_shown = (mb / (per_gb / 10.0)).round() / 10.0;
    if gb_shown >= 1.0 {
        format!("{gb_shown:.1} GB")
    } else if (mb * 10.0).round() / 10.0 >= 1.0 {
        format!("{} MB", mb.round())
    } else {
        format!("{mb:.1} MB")
    }
}

/// The done notification body, e.g. "3 videos · 2.1 GB → 58 MB · 1 failed".
/// When nothing finished and something failed: "Export failed · 2 videos failed".
pub fn summary_text(s: &QueueSummary) -> String {
    summary_text_in(s, cfg!(windows))
}

pub fn summary_text_in(s: &QueueSummary, binary: bool) -> String {
    let fmt_bytes = |b| fmt_bytes_in(b, binary);
    if s.done == 0 && !s.failed.is_empty() {
        let n = s.failed.len();
        return format!("Export failed · {n} {} failed", if n == 1 { "video" } else { "videos" });
    }
    let noun = if s.done == 1 { "video" } else { "videos" };
    let mut t = format!("{} {noun} · {} → {}", s.done, fmt_bytes(s.in_bytes), fmt_bytes(s.out_bytes));
    if !s.failed.is_empty() {
        t.push_str(&format!(" · {} failed", s.failed.len()));
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary(done: usize, in_bytes: u64, out_bytes: u64, failed: usize) -> QueueSummary {
        QueueSummary {
            done,
            failed: (0..failed).map(|i| (format!("f{i}"), "Invalid data".to_string())).collect(),
            in_bytes,
            out_bytes,
            cancelled: false,
        }
    }

    #[test]
    fn summary_text_formats_sizes() {
        let summary_text = |s: &QueueSummary| summary_text_in(s, false);
        assert_eq!(summary_text(&summary(3, 2_100_000_000, 58_000_000, 0)), "3 videos · 2.1 GB → 58 MB");
        assert_eq!(summary_text(&summary(1, 690_000_000, 19_000_000, 0)), "1 video · 690 MB → 19 MB");
        assert_eq!(
            summary_text(&summary(2, 1_400_000_000, 40_000_000, 1)),
            "2 videos · 1.4 GB → 40 MB · 1 failed"
        );
        assert_eq!(summary_text(&summary(1, 12_400_000, 900_000, 0)), "1 video · 12 MB → 0.9 MB");
        // Unit seams: rounding decides the unit.
        assert_eq!(summary_text(&summary(1, 999_600_000, 999_950, 0)), "1 video · 1.0 GB → 1 MB");
    }

    #[test]
    fn summary_text_when_every_video_failed() {
        let summary_text = |s: &QueueSummary| summary_text_in(s, false);
        assert_eq!(summary_text(&summary(0, 0, 0, 2)), "Export failed · 2 videos failed");
        assert_eq!(summary_text(&summary(0, 0, 0, 1)), "Export failed · 1 video failed");
    }

    #[test]
    fn item_events_serialize_camel_case_with_kind() {
        let e = ItemEvent::Progress { id: "a".into(), fraction: 0.5, eta_s: Some(3.0) };
        assert_eq!(
            serde_json::to_string(&e).unwrap(),
            r#"{"kind":"progress","id":"a","fraction":0.5,"etaS":3.0}"#
        );
        let d = ItemEvent::Done { id: "a".into(), bytes: 7, output: "/o/a_720p.mp4".into() };
        assert_eq!(
            serde_json::to_string(&d).unwrap(),
            r#"{"kind":"done","id":"a","bytes":7,"output":"/o/a_720p.mp4"}"#
        );
        let s = serde_json::to_value(summary(1, 2, 3, 0)).unwrap();
        assert_eq!(s["inBytes"], 2);
        assert_eq!(s["outBytes"], 3);
    }

    #[test]
    fn binary_units_match_windows_explorer() {
        // Explorer: 1 GB = 1024^3 bytes, 1 MB = 1024^2 bytes, still labelled GB and MB.
        assert_eq!(fmt_bytes_in(6_831_000_000, true), "6.4 GB");
        assert_eq!(fmt_bytes_in(7_194_000_000, true), "6.7 GB");
        assert_eq!(fmt_bytes_in(20_000_000, true), "19 MB");
        assert_eq!(fmt_bytes_in(900_000, true), "0.9 MB");
        // Unit seam: 1023.96 MiB rounds to 1024 MB, so it reads as GB.
        assert_eq!(fmt_bytes_in(1_073_700_000, true), "1.0 GB");
        assert_eq!(fmt_bytes_in(20_000_000, false), "20 MB");
        assert_eq!(
            summary_text_in(&summary(1, 7_194_000_000, 6_390_000_000, 0), true),
            "1 video · 6.7 GB → 6.0 GB"
        );
    }

    #[test]
    fn redoing_event_serializes() {
        let e = ItemEvent::Redoing { id: "a".into() };
        assert_eq!(serde_json::to_string(&e).unwrap(), r#"{"kind":"redoing","id":"a"}"#);
    }

    #[cfg(windows)]
    #[test]
    fn hidden_attribute_round_trips() {
        let p = std::env::temp_dir().join(format!("squeeze-hidden-{}", std::process::id()));
        std::fs::write(&p, b"x").unwrap();
        set_hidden(&p, true);
        assert!(is_hidden(&p));
        set_hidden(&p, false);
        assert!(!is_hidden(&p));
        let _ = std::fs::remove_file(&p);
    }
}

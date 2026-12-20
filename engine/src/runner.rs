//! Running ffmpeg and ffprobe: probing, encoder detection, encodes with progress,
//! cancellation and process priority.

use crate::ffargs::{Caps, EncoderKind};
use crate::probe::{parse_ffprobe, VideoInfo};
use crate::progress::Progress;
use crate::sizing::Codec;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone)]
pub struct Tools {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
}

fn exe(name: &str) -> String {
    if cfg!(windows) { format!("{name}.exe") } else { name.to_string() }
}

impl Tools {
    /// Bundled binaries in `dir` first, then `SQUEEZE_FFMPEG_DIR`, then PATH and the
    /// usual Homebrew locations (GUI apps on macOS start with a minimal PATH).
    pub fn discover(dir: Option<&Path>) -> Option<Tools> {
        let mut dirs: Vec<PathBuf> = Vec::new();
        if let Some(d) = dir {
            dirs.push(d.to_path_buf());
        }
        if let Some(d) = std::env::var_os("SQUEEZE_FFMPEG_DIR") {
            dirs.push(d.into());
        }
        if let Some(p) = std::env::var_os("PATH") {
            dirs.extend(std::env::split_paths(&p));
        }
        dirs.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
        dirs.into_iter().find_map(|d| {
            let (f, p) = (d.join(exe("ffmpeg")), d.join(exe("ffprobe")));
            (f.is_file() && p.is_file()).then_some(Tools { ffmpeg: f, ffprobe: p })
        })
    }
}

fn command(program: &Path) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}

/// The last meaningful ffmpeg/ffprobe error line, without file-path prefixes.
fn short_error(stderr: &str) -> String {
    let line = stderr
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("Conversion failed") && !l.starts_with("Exiting"))
        .last()
        .unwrap_or("Unknown error");
    // "path/to/file.mp4: Invalid data..." and "[tag @ 0x..] msg" -> just the message.
    let line = line.rsplit_once(": ").map(|(_, m)| m).unwrap_or(line);
    let line = match line.find("] ") {
        Some(i) if line.starts_with('[') => &line[i + 2..],
        _ => line,
    };
    line.to_string()
}

pub fn probe(tools: &Tools, path: &Path) -> Result<VideoInfo, String> {
    let out = command(&tools.ffprobe)
        .args(["-v", "error", "-print_format", "json", "-show_format", "-show_streams"])
        .arg(path)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("Couldn't run ffprobe: {e}"))?;
    if !out.status.success() {
        return Err(format!("Can't read this file: {}", short_error(&String::from_utf8_lossy(&out.stderr))));
    }
    parse_ffprobe(&String::from_utf8_lossy(&out.stdout))
}

pub fn detect_caps(tools: &Tools) -> Caps {
    let out = command(&tools.ffmpeg).args(["-hide_banner", "-filters"]).stdin(Stdio::null()).output();
    let text = out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    Caps { zscale: text.lines().any(|l| l.split_whitespace().nth(1) == Some("zscale")) }
}

fn candidate_encoders() -> Vec<EncoderKind> {
    let mut v = Vec::new();
    if cfg!(target_os = "macos") {
        v.push(EncoderKind::VideoToolbox);
    }
    if cfg!(windows) {
        v.extend([EncoderKind::Nvenc, EncoderKind::Qsv, EncoderKind::Amf]);
    }
    v.push(EncoderKind::Software);
    v
}

/// Runs a 1-second test encode on every candidate encoder; returns the ones that work.
pub fn detect_encoders(tools: &Tools) -> Vec<(EncoderKind, Codec)> {
    let combos: Vec<(EncoderKind, Codec)> = candidate_encoders()
        .into_iter()
        .flat_map(|e| [(e, Codec::H264), (e, Codec::Hevc)])
        .collect();
    let handles: Vec<_> = combos
        .into_iter()
        .map(|(e, c)| {
            let ffmpeg = tools.ffmpeg.clone();
            std::thread::spawn(move || {
                let ok = command(&ffmpeg)
                    .args(["-v", "error", "-nostdin", "-f", "lavfi", "-i", "testsrc2=s=1280x720:r=30:d=1",
                           "-pix_fmt", "yuv420p", "-c:v", e.codec_name(c), "-f", "null", "-"])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .map(|s| s.success())
                    .unwrap_or(false);
                ok.then_some((e, c))
            })
        })
        .collect();
    handles.into_iter().filter_map(|h| h.join().ok().flatten()).collect()
}

/// A small JPEG from 10% into the video, for the file row.
pub fn thumbnail(tools: &Tools, path: &Path, duration_s: f64) -> Result<Vec<u8>, String> {
    let at = format!("{:.2}", (duration_s * 0.1).min(5.0));
    let out = command(&tools.ffmpeg)
        .args(["-v", "error", "-nostdin", "-ss", &at, "-i"])
        .arg(path)
        .args(["-frames:v", "1", "-vf", "scale=-2:120", "-f", "image2", "-c:v", "mjpeg", "-q:v", "5", "pipe:1"])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() || out.stdout.len() < 2 {
        return Err(short_error(&String::from_utf8_lossy(&out.stderr)));
    }
    Ok(out.stdout)
}

/// Shared control for a running encode: cancel it, or move it into background priority.
#[derive(Clone, Default, Debug)]
pub struct CancelToken {
    cancelled: Arc<AtomicBool>,
    low_priority: Arc<AtomicBool>,
}

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
    pub fn set_low_priority(&self, low: bool) {
        self.low_priority.store(low, Ordering::SeqCst);
    }
    pub fn low_priority(&self) -> bool {
        self.low_priority.load(Ordering::SeqCst)
    }
}

#[derive(Debug, PartialEq)]
pub enum EncodeError {
    Cancelled,
    Failed(String),
}

/// Lowers or restores a process's scheduling priority.
pub fn set_process_priority(pid: u32, low: bool) {
    #[cfg(target_os = "macos")]
    unsafe {
        // Darwin background policy throttles CPU, disk and GPU, and can be undone.
        const PRIO_DARWIN_PROCESS: libc::c_int = 4;
        const PRIO_DARWIN_BG: libc::c_int = 0x1000;
        libc::setpriority(PRIO_DARWIN_PROCESS, pid as libc::id_t, if low { PRIO_DARWIN_BG } else { 0 });
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, pid as libc::id_t, if low { 10 } else { 0 });
    }
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::{
            OpenProcess, SetPriorityClass, BELOW_NORMAL_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS,
            PROCESS_SET_INFORMATION,
        };
        let h = OpenProcess(PROCESS_SET_INFORMATION, 0, pid);
        if !h.is_null() {
            SetPriorityClass(h, if low { BELOW_NORMAL_PRIORITY_CLASS } else { NORMAL_PRIORITY_CLASS });
            CloseHandle(h);
        }
    }
}

fn kill_and_remove(child: &mut Child, output: Option<&Path>) {
    let _ = child.kill();
    let _ = child.wait();
    if let Some(o) = output {
        let _ = std::fs::remove_file(o);
    }
}

/// Runs ffmpeg with `args` (which must include `-progress pipe:1`; the last arg is the
/// output file). Calls `on_progress` after every progress block. On cancel or failure the
/// output file is deleted, unless it already existed before the run.
pub fn run_ffmpeg(
    tools: &Tools,
    args: &[String],
    total_s: f64,
    control: &CancelToken,
    mut on_progress: impl FnMut(&Progress),
) -> Result<(), EncodeError> {
    // Only a file this run creates may be deleted: a file already at the output path
    // belongs to the user and must survive a failure or cancel.
    let output = args
        .last()
        .map(PathBuf::from)
        .filter(|p| p.extension().is_some() && std::fs::symlink_metadata(p).is_err());
    let mut child = command(&tools.ffmpeg)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| EncodeError::Failed(format!("Couldn't start ffmpeg: {e}")))?;

    let pid = child.id();
    let mut low = control.low_priority();
    if low {
        set_process_priority(pid, true);
    }

    let stderr_text = Arc::new(Mutex::new(String::new()));
    let mut stderr = child.stderr.take().unwrap();
    let sink = stderr_text.clone();
    let err_thread = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stderr.read_to_string(&mut s);
        *sink.lock().unwrap() = s;
    });

    // A watchdog so cancel works even when ffmpeg is silent (e.g. stuck opening a device).
    let watchdog_done = Arc::new(AtomicBool::new(false));
    {
        let (done, ctl) = (watchdog_done.clone(), control.clone());
        std::thread::spawn(move || {
            while !done.load(Ordering::SeqCst) {
                if ctl.is_cancelled() {
                    #[cfg(unix)]
                    unsafe {
                        libc::kill(pid as libc::pid_t, libc::SIGKILL);
                    }
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        });
    }

    let mut progress = Progress::new(total_s);
    let reader = BufReader::new(child.stdout.take().unwrap());
    for line in reader.lines() {
        let Ok(line) = line else { break };
        progress.feed_line(&line);
        if line.starts_with("progress=") {
            on_progress(&progress);
        }
        if control.is_cancelled() {
            break;
        }
        if control.low_priority() != low {
            low = !low;
            set_process_priority(pid, low);
        }
    }

    if control.is_cancelled() {
        watchdog_done.store(true, Ordering::SeqCst);
        kill_and_remove(&mut child, output.as_deref());
        let _ = err_thread.join();
        return Err(EncodeError::Cancelled);
    }

    let status = child.wait();
    watchdog_done.store(true, Ordering::SeqCst);
    let _ = err_thread.join();
    match status {
        Ok(s) if s.success() => Ok(()),
        _ if control.is_cancelled() => {
            if let Some(o) = &output {
                let _ = std::fs::remove_file(o);
            }
            Err(EncodeError::Cancelled)
        }
        _ => {
            if let Some(o) = &output {
                let _ = std::fs::remove_file(o);
            }
            Err(EncodeError::Failed(short_error(&stderr_text.lock().unwrap())))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::short_error;

    #[test]
    fn short_error_strips_paths_and_tags() {
        assert_eq!(short_error("/a/b c.mp4: Invalid data found when processing input\n"),
                   "Invalid data found when processing input");
        assert_eq!(short_error("[vost#0:0 @ 0x1] Unknown encoder 'x'\nConversion failed!\n"),
                   "Unknown encoder 'x'");
    }
}

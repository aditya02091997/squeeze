//! Integration tests against the real ffmpeg/ffprobe on PATH (or SQUEEZE_FFMPEG_DIR).

use engine::ffargs::{build_args, Caps, EncodeJob, EncoderKind, RateControl};
use engine::runner::{self, CancelToken, EncodeError, Tools};
use engine::sizing::Codec;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

fn tools() -> Tools {
    Tools::discover(None).expect("ffmpeg and ffprobe must be installed for integration tests")
}

fn tmpdir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("squeeze-it-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A 6-second 640x360 clip with audio and a creation date.
fn make_clip(dir: &PathBuf, secs: u32) -> PathBuf {
    let out = dir.join("clip.mov");
    let ok = Command::new(&tools().ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=640x360:r=30",
               "-f", "lavfi", "-i", "sine", "-t", &secs.to_string(), "-shortest",
               "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac",
               "-metadata", "creation_time=2025-06-01T12:00:00Z"])
        .arg(&out)
        .status().unwrap().success();
    assert!(ok);
    out
}

#[test]
fn probes_a_real_file() {
    let d = tmpdir("probe");
    let clip = make_clip(&d, 6);
    let info = runner::probe(&tools(), &clip).unwrap();
    assert_eq!((info.width, info.height), (640, 360));
    assert!((info.duration_s - 6.0).abs() < 0.2);
    assert!(info.has_audio);
}

#[test]
fn unreadable_file_gives_a_short_error() {
    let d = tmpdir("bad");
    let f = d.join("fake.mp4");
    std::fs::write(&f, b"not a video").unwrap();
    let err = runner::probe(&tools(), &f).unwrap_err();
    assert!(!err.is_empty() && !err.contains('\n'), "{err}");
}

#[cfg(target_os = "macos")]
#[test]
fn detects_videotoolbox_on_mac() {
    let found = runner::detect_encoders(&tools());
    assert!(found.contains(&(EncoderKind::VideoToolbox, Codec::H264)));
    assert!(found.contains(&(EncoderKind::Software, Codec::H264)));
}

#[test]
fn encodes_with_progress_and_keeps_metadata() {
    let t = tools();
    let d = tmpdir("enc");
    let clip = make_clip(&d, 6);
    let info = runner::probe(&t, &clip).unwrap();
    let out = d.join("out.mp4");
    let job = EncodeJob {
        input: &clip, output: &out, info: &info, codec: Codec::H264, encoder: EncoderKind::Software,
        rate: RateControl::Quality, width: 320, height: 180, audio_kbps: Some(128),
        threads: None, range: None, caps: Caps::default(),
    };
    let calls = AtomicUsize::new(0);
    runner::run_ffmpeg(&t, &build_args(&job), info.duration_s, &CancelToken::new(), |p| {
        calls.fetch_add(1, Ordering::SeqCst);
        assert!(p.fraction() <= 1.0);
    }).unwrap();
    assert!(calls.load(Ordering::SeqCst) >= 1);
    let o = runner::probe(&t, &out).unwrap();
    assert_eq!((o.width, o.height), (320, 180));
    assert!(o.has_audio);
    assert!(o.creation_time.unwrap_or_default().starts_with("2025-06-01"));
}

#[test]
fn cancel_stops_encode_and_deletes_partial_output() {
    let t = tools();
    let d = tmpdir("cancel");
    let clip = make_clip(&d, 30);
    let info = runner::probe(&t, &clip).unwrap();
    let out = d.join("out.mp4");
    let job = EncodeJob {
        input: &clip, output: &out, info: &info, codec: Codec::Hevc, encoder: EncoderKind::Software,
        rate: RateControl::Quality, width: 640, height: 360, audio_kbps: Some(128),
        threads: Some(1), range: None, caps: Caps::default(),
    };
    let cancel = CancelToken::new();
    let c2 = cancel.clone();
    let r = runner::run_ffmpeg(&t, &build_args(&job), info.duration_s, &cancel, move |_| c2.cancel());
    assert!(matches!(r, Err(EncodeError::Cancelled)));
    assert!(!out.exists(), "partial output must be removed");
}

#[test]
fn failed_encode_reports_reason_and_removes_output() {
    let t = tools();
    let d = tmpdir("fail");
    let out = d.join("out.mp4");
    let args: Vec<String> = ["-v", "error", "-nostdin", "-progress", "pipe:1", "-f", "lavfi", "-i",
        "testsrc2=d=1", "-c:v", "no_such_encoder"].iter().map(|s| s.to_string())
        .chain([out.to_string_lossy().into_owned()]).collect();
    match runner::run_ffmpeg(&t, &args, 1.0, &CancelToken::new(), |_| {}) {
        Err(EncodeError::Failed(msg)) => assert!(!msg.is_empty() && !msg.contains('\n'), "{msg}"),
        other => panic!("expected failure, got {other:?}"),
    }
    assert!(!out.exists());
}

#[test]
fn failure_never_deletes_preexisting_output() {
    let t = tools();
    let d = tmpdir("preexist");
    let clip = make_clip(&d, 2);
    let info = runner::probe(&t, &clip).unwrap();
    let out = d.join("out.mp4");
    std::fs::write(&out, b"user file, keep me").unwrap();
    let job = EncodeJob {
        input: &clip, output: &out, info: &info, codec: Codec::H264, encoder: EncoderKind::Software,
        rate: RateControl::Quality, width: 320, height: 180, audio_kbps: Some(128),
        threads: None, range: None, caps: Caps::default(),
    };
    // build_args uses -n, so ffmpeg refuses to overwrite and fails.
    let r = runner::run_ffmpeg(&t, &build_args(&job), info.duration_s, &CancelToken::new(), |_| {});
    assert!(matches!(r, Err(EncodeError::Failed(_))), "{r:?}");
    assert_eq!(std::fs::read(&out).unwrap(), b"user file, keep me");

    // A cancel must not delete it either.
    let cancel = CancelToken::new();
    cancel.cancel();
    let r = runner::run_ffmpeg(&t, &build_args(&job), info.duration_s, &cancel, |_| {});
    assert!(r.is_err());
    assert_eq!(std::fs::read(&out).unwrap(), b"user file, keep me");
}

#[test]
fn thumbnail_is_a_jpeg() {
    let d = tmpdir("thumb");
    let clip = make_clip(&d, 6);
    let jpg = runner::thumbnail(&tools(), &clip, 6.0).unwrap();
    assert_eq!(&jpg[..2], &[0xFF, 0xD8]);
}

#[test]
fn refined_estimate_is_within_15_percent_of_full_encode() {
    use engine::estimate::refined_bytes;
    let t = tools();
    let d = tmpdir("refine");
    // 40 s of varied motion so the 5 samples have something to average.
    let clip = d.join("var.mp4");
    assert!(Command::new(&t.ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=1280x720:r=30,noise=alls=10:allf=t",
               "-f", "lavfi", "-i", "sine", "-t", "40", "-shortest", "-c:v", "libx264", "-preset", "ultrafast",
               "-crf", "15", "-c:a", "aac"])
        .arg(&clip).status().unwrap().success());
    let info = runner::probe(&t, &clip).unwrap();
    let est = refined_bytes(&t, &clip, &info, 854, 480, Codec::H264, EncoderKind::Software,
                            Caps::default(), 128, &CancelToken::new()).unwrap();
    let out = d.join("full.mp4");
    let job = EncodeJob {
        input: &clip, output: &out, info: &info, codec: Codec::H264, encoder: EncoderKind::Software,
        rate: RateControl::Quality, width: 854, height: 480, audio_kbps: Some(128),
        threads: None, range: None, caps: Caps::default(),
    };
    runner::run_ffmpeg(&t, &build_args(&job), info.duration_s, &CancelToken::new(), |_| {}).unwrap();
    let actual = std::fs::metadata(&out).unwrap().len() as f64;
    let err = (est as f64 - actual) / actual;
    assert!(err.abs() < 0.15, "estimate {est} vs actual {actual} ({:.1}%)", err * 100.0);
}

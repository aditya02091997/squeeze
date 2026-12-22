//! Export queue integration tests against the real ffmpeg/ffprobe, using tiny lavfi clips.

use engine::ffargs::{Caps, EncoderKind, RateControl};
use engine::plan::PlannedJob;
use engine::probe::VideoInfo;
use engine::queue::{run_queue, ItemEvent, QueueConfig, QueueItem};
use engine::runner::{self, CancelToken, Tools};
use engine::sizing::Codec;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

fn tools() -> Tools {
    Tools::discover(None).expect("ffmpeg and ffprobe must be installed for integration tests")
}

fn tmpdir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("squeeze-q-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("out")).unwrap();
    d
}

/// A small 320x240 clip with a sine audio track.
fn make_clip(dir: &Path, name: &str, secs: u32, extra: &[&str]) -> PathBuf {
    let out = dir.join(name);
    let ok = Command::new(&tools().ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=320x240:r=30",
               "-f", "lavfi", "-i", "sine", "-t", &secs.to_string(), "-shortest"])
        .args(extra)
        .args(["-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac"])
        .arg(&out)
        .status().unwrap().success();
    assert!(ok);
    out
}

fn item(id: &str, input: &Path, out_dir: &Path) -> QueueItem {
    let info = runner::probe(&tools(), input).unwrap();
    item_with(id, input, info, out_dir)
}

fn item_with(id: &str, input: &Path, info: VideoInfo, out_dir: &Path) -> QueueItem {
    let stem = input.file_stem().unwrap().to_string_lossy().into_owned();
    QueueItem {
        id: id.to_string(),
        input: input.to_path_buf(),
        job: PlannedJob {
            output: out_dir.join(format!("{stem}_240p.mp4")),
            width: info.width,
            height: info.height,
            rate: RateControl::Quality,
            audio_kbps: if info.has_audio { 128 } else { 0 },
        },
        info,
    }
}

fn sw_config() -> QueueConfig {
    QueueConfig {
        codec: Codec::H264,
        encoders: vec![(EncoderKind::Software, Codec::H264)],
        caps: Caps::default(),
        hw_slots: 0,
        sw_slots: 1,
    }
}

fn outputs(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).collect()
}

#[test]
fn runs_all_items_and_reports_sizes() {
    let d = tmpdir("all");
    let out = d.join("out");
    let a = make_clip(&d, "a.mov", 2, &[]);
    let b = make_clip(&d, "b.mov", 3, &[]);
    let items = vec![item("a", &a, &out), item("b", &b, &out)];
    let in_bytes: u64 = items.iter().map(|i| i.info.size_bytes).sum();
    let mut cfg = sw_config();
    cfg.sw_slots = 2;

    let events = Mutex::new(Vec::new());
    let s = run_queue(&tools(), items, &cfg, &CancelToken::new(), |e| events.lock().unwrap().push(e));

    assert_eq!(s.done, 2);
    assert!(s.failed.is_empty());
    assert!(!s.cancelled);
    assert_eq!(s.in_bytes, in_bytes);
    let on_disk: u64 = outputs(&out).iter().map(|p| std::fs::metadata(p).unwrap().len()).sum();
    assert_eq!(s.out_bytes, on_disk);
    assert!(s.out_bytes > 0);

    let events = events.into_inner().unwrap();
    for id in ["a", "b"] {
        let done = events.iter().find_map(|e| match e {
            ItemEvent::Done { id: i, bytes, output } if i == id => {
                assert_eq!(std::fs::metadata(output).unwrap().len(), *bytes, "Done.output is the real file");
                Some(*bytes)
            }
            _ => None,
        });
        let path = out.join(format!("{id}_240p.mp4"));
        assert_eq!(done, Some(std::fs::metadata(&path).unwrap().len()), "{id}");
    }
    assert!(events.iter().any(|e| matches!(e, ItemEvent::Progress { .. })));
}

#[test]
fn one_bad_file_does_not_stop_others() {
    let d = tmpdir("bad");
    let out = d.join("out");
    let bad = d.join("x.mp4");
    std::fs::write(&bad, b"this is not a video").unwrap();
    let fake = VideoInfo {
        width: 320, height: 240, rotation: 0, fps: 30.0, duration_s: 3.0, size_bytes: 19,
        has_audio: true, hdr: false, video_codec: "h264".into(), creation_time: None,
    };
    let good = make_clip(&d, "good.mov", 2, &[]);
    let good_item = item("good", &good, &out);
    let good_in = good_item.info.size_bytes;
    let items = vec![item_with("bad", &bad, fake, &out), good_item];

    let events = Mutex::new(Vec::new());
    let s = run_queue(&tools(), items, &sw_config(), &CancelToken::new(), |e| events.lock().unwrap().push(e));

    assert_eq!(s.done, 1);
    assert_eq!(s.failed.len(), 1);
    let (id, reason) = &s.failed[0];
    assert_eq!(id, "bad");
    assert!(!reason.is_empty() && !reason.contains('\n'), "{reason}");
    assert_eq!(s.in_bytes, good_in);
    assert!(out.join("good_240p.mp4").is_file());
    assert!(!out.join("x_240p.mp4").exists());
    let events = events.into_inner().unwrap();
    assert!(events.iter().any(|e| matches!(e, ItemEvent::Failed { id, .. } if id == "bad")));
    assert!(events.iter().any(|e| matches!(e, ItemEvent::Done { id, .. } if id == "good")));
}

#[test]
fn hardware_failure_retries_on_software() {
    let d = tmpdir("hwfail");
    let out = d.join("out");
    let a = make_clip(&d, "a.mov", 2, &[]);
    // NVENC does not exist on macOS (and on machines without an NVIDIA GPU), so it fails.
    let cfg = QueueConfig {
        codec: Codec::H264,
        encoders: vec![(EncoderKind::Nvenc, Codec::H264), (EncoderKind::Software, Codec::H264)],
        caps: Caps::default(),
        hw_slots: 1,
        sw_slots: 0,
    };

    let events = Mutex::new(Vec::new());
    let s = run_queue(&tools(), vec![item("a", &a, &out)], &cfg, &CancelToken::new(), |e| {
        events.lock().unwrap().push(e)
    });

    assert_eq!(s.done, 1, "{:?}", s.failed);
    assert!(s.failed.is_empty());
    let events = events.into_inner().unwrap();
    assert!(events.iter().any(|e| matches!(e, ItemEvent::Done { id, .. } if id == "a")));
    assert!(!events.iter().any(|e| matches!(e, ItemEvent::Failed { .. })));
    assert!(out.join("a_240p.mp4").is_file());
}

#[test]
fn cancel_leaves_no_outputs() {
    let d = tmpdir("cancel");
    let out = d.join("out");
    let a = make_clip(&d, "a.mov", 20, &[]);
    let items = vec![item("a", &a, &out), item_with("b", &a, runner::probe(&tools(), &a).unwrap(), &d.join("out2")),
                     item_with("c", &a, runner::probe(&tools(), &a).unwrap(), &d.join("out3"))];
    std::fs::create_dir_all(d.join("out2")).unwrap();
    std::fs::create_dir_all(d.join("out3")).unwrap();

    let control = CancelToken::new();
    let ctl = control.clone();
    let events = Mutex::new(Vec::new());
    let s = run_queue(&tools(), items, &sw_config(), &control, |e| {
        if matches!(e, ItemEvent::Progress { .. }) {
            ctl.cancel();
        }
        events.lock().unwrap().push(e);
    });

    assert!(s.cancelled);
    assert_eq!(s.done, 0);
    for o in ["out", "out2", "out3"] {
        assert!(outputs(&d.join(o)).is_empty(), "{o}: {:?}", outputs(&d.join(o)));
    }
    let events = events.into_inner().unwrap();
    for id in ["a", "b", "c"] {
        assert!(events.iter().any(|e| matches!(e, ItemEvent::Cancelled { id: i } if i == id)), "{id}");
    }
    // Queued items never started: no progress for b or c.
    assert!(!events.iter().any(|e| matches!(e, ItemEvent::Progress { id, .. } if id != "a")));
}

#[test]
fn output_keeps_fps_and_creation_time() {
    let d = tmpdir("meta");
    let out = d.join("out");
    let a = make_clip(&d, "a.mov", 2, &["-r", "30000/1001", "-metadata", "creation_time=2025-06-01T12:00:00Z"]);
    let s = run_queue(&tools(), vec![item("a", &a, &out)], &sw_config(), &CancelToken::new(), |_| {});
    assert_eq!(s.done, 1, "{:?}", s.failed);

    let info = runner::probe(&tools(), &out.join("a_240p.mp4")).unwrap();
    assert!((info.fps - 30000.0 / 1001.0).abs() < 0.01, "fps {}", info.fps);
    let ct = info.creation_time.expect("creation_time kept");
    assert!(ct.starts_with("2025-06-01T12:00:00"), "{ct}");
}

#[test]
fn existing_output_is_never_touched() {
    let d = tmpdir("exists");
    let out = d.join("out");
    let a = make_clip(&d, "a.mov", 2, &[]);
    let it = item("a", &a, &out);
    std::fs::write(&it.job.output, b"user file, keep me").unwrap();
    // Hardware first, so a fallback to software would also be caught.
    let cfg = QueueConfig {
        codec: Codec::H264,
        encoders: vec![(EncoderKind::Nvenc, Codec::H264), (EncoderKind::Software, Codec::H264)],
        caps: Caps::default(),
        hw_slots: 1,
        sw_slots: 0,
    };
    let path = it.job.output.clone();
    let s = run_queue(&tools(), vec![it], &cfg, &CancelToken::new(), |_| {});
    assert_eq!(s.done, 0);
    assert_eq!(s.failed.len(), 1);
    assert_eq!(s.failed[0].1, "Output file already exists");
    assert_eq!(std::fs::read(&path).unwrap(), b"user file, keep me");
}

#[test]
fn quality_export_bigger_than_source_is_redone_at_source_size() {
    let d = tmpdir("inflate");
    let out = d.join("out");
    let a = make_clip(&d, "a.mov", 3, &[]);
    let mut info = runner::probe(&tools(), &a).unwrap();
    // Pretend the source is far more efficiently coded than a fixed-quality
    // H.264 encode can match: 100 KB for 3 s.
    info.size_bytes = 100_000;
    let it = item_with("a", &a, info, &out);
    let events = Mutex::new(Vec::new());
    let s = run_queue(&tools(), vec![it], &sw_config(), &CancelToken::new(), |e| events.lock().unwrap().push(e));
    assert_eq!(s.done, 1);
    let bytes = events.lock().unwrap().iter().find_map(|e| match e {
        ItemEvent::Done { bytes, .. } => Some(*bytes),
        _ => None,
    }).unwrap();
    assert!(bytes <= 100_000, "output {bytes} bytes is bigger than the 100_000-byte source");
    assert_eq!(s.out_bytes, bytes);
    // The redo is announced, before its progress and before Done.
    let ev = events.lock().unwrap();
    let redo_at = ev.iter().position(|e| matches!(e, ItemEvent::Redoing { id } if id == "a"))
        .expect("a Redoing event");
    let done_at = ev.iter().position(|e| matches!(e, ItemEvent::Done { .. })).unwrap();
    assert!(redo_at < done_at);
    assert!(ev[redo_at..done_at].iter().any(|e| matches!(e, ItemEvent::Progress { .. })));
    // Only the final output is left behind.
    assert_eq!(outputs(&out), vec![out.join("a_240p.mp4")]);
}

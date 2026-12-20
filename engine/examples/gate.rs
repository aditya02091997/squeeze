//! Phase-1 gate: estimate accuracy, target compliance and speed on testdata/.
//! Run: cargo run --release -p engine --example gate [-- --software]

use engine::estimate::{instant_for_res, refined_bytes, target_bytes};
use engine::ffargs::{build_args, EncodeJob, EncoderKind, RateControl};
use engine::runner::{self, CancelToken, Tools};
use engine::sizing::{available_resolutions, output_dims, plan_target, Codec, Res, Source, AUDIO_KBPS};
use std::path::PathBuf;
use std::time::Instant;

#[derive(Clone, Copy)]
enum Cfg {
    Res(Res, Codec),
    Target(f64, Codec),
}

fn main() {
    let software = std::env::args().any(|a| a == "--software");
    let tools = Tools::discover(None).expect("ffmpeg not found");
    let caps = runner::detect_caps(&tools);
    let encs = runner::detect_encoders(&tools);
    let pick = |c: Codec| -> EncoderKind {
        if software { return EncoderKind::Software; }
        encs.iter().find(|(e, cc)| *cc == c && e.is_hardware()).map(|x| x.0).unwrap_or(EncoderKind::Software)
    };
    println!("encoders: {encs:?}  caps: {caps:?}");

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../testdata");
    let mut clips: Vec<PathBuf> = Vec::new();
    for d in [root.clone(), root.join("real")] {
        if let Ok(rd) = std::fs::read_dir(&d) {
            for e in rd.flatten() {
                let p = e.path();
                if engine::probe::is_supported_path(&p) { clips.push(p); }
            }
        }
    }
    clips.sort();
    if let Some(f) = std::env::args().skip(1).find(|a| !a.starts_with("--")) {
        clips.retain(|c| c.to_string_lossy().contains(&f));
    }

    let cfgs = [
        Cfg::Res(Res::P1080, Codec::H264),
        Cfg::Res(Res::P720, Codec::H264),
        Cfg::Res(Res::P1080, Codec::Hevc),
        Cfg::Target(10.0, Codec::H264),
        Cfg::Target(25.0, Codec::Hevc),
    ];
    let out_dir = std::env::temp_dir().join("squeeze-gate");
    let _ = std::fs::create_dir_all(&out_dir);

    let (mut n_res, mut inst_ok, mut ref_ok, mut n_tgt, mut tgt_ok) = (0, 0, 0, 0, 0);
    println!("{:<22} {:<14} {:>9} {:>9} {:>9} {:>7} {:>7} {:>6} {:>6}",
             "clip", "config", "instant", "refined", "actual", "inst%", "ref%", "refs", "speed");
    for clip in &clips {
        let name = clip.file_name().unwrap().to_string_lossy().to_string();
        let info = match runner::probe(&tools, clip) { Ok(i) => i, Err(e) => { println!("{name}: {e}"); continue } };
        let avail = available_resolutions(info.width, info.height);
        for cfg in cfgs {
            let (codec, label) = match cfg {
                Cfg::Res(r, c) => (c, format!("{} {:?}", r.label(), c)),
                Cfg::Target(mb, c) => (c, format!("{mb}MB {:?}", c)),
            };
            let enc = pick(codec);
            let (w, h, rate, audio, instant, tmb) = match cfg {
                Cfg::Res(r, _) => {
                    if !avail.contains(&r) { continue; }
                    let (w, h) = output_dims(info.width, info.height, r);
                    let a = if info.has_audio { AUDIO_KBPS } else { 0 };
                    (w, h, RateControl::Quality, AUDIO_KBPS,
                     instant_for_res(info.width, info.height, info.fps, info.duration_s, r, codec, enc, a), None)
                }
                Cfg::Target(mb, _) => {
                    let src = Source { width: info.width, height: info.height, fps: info.fps, duration_s: info.duration_s };
                    let p = plan_target(&src, mb, codec);
                    (p.width, p.height, RateControl::Bitrate { video_kbps: p.video_kbps }, p.audio_kbps,
                     target_bytes(mb), Some(mb))
                }
            };
            let t0 = Instant::now();
            let refined = if tmb.is_none() {
                refined_bytes(&tools, clip, &info, w, h, codec, enc, caps, audio, &CancelToken::new()).ok()
            } else { None };
            let ref_s = t0.elapsed().as_secs_f64();

            let out = out_dir.join(format!("{name}-{}.mp4", label.replace(' ', "_")));
            let _ = std::fs::remove_file(&out);
            let job = EncodeJob { input: clip, output: &out, info: &info, codec, encoder: enc, rate,
                width: w, height: h, audio_kbps: Some(audio), threads: None, range: None, caps };
            let t1 = Instant::now();
            if let Err(e) = runner::run_ffmpeg(&tools, &build_args(&job), info.duration_s, &CancelToken::new(), |_| {}) {
                println!("{name:<22} {label:<14} FAILED {e:?}");
                continue;
            }
            let speed = info.duration_s / t1.elapsed().as_secs_f64();
            let actual = std::fs::metadata(&out).unwrap().len();
            let _ = std::fs::remove_file(&out);
            let pct = |e: u64| (e as f64 - actual as f64) / actual as f64 * 100.0;
            let mb = |b: u64| b as f64 / 1e6;
            match tmb {
                None => {
                    n_res += 1;
                    if pct(instant).abs() <= 15.0 { inst_ok += 1; }
                    if refined.map(|r| pct(r).abs() <= 15.0).unwrap_or(false) { ref_ok += 1; }
                }
                Some(_) => { n_tgt += 1; if actual <= instant { tgt_ok += 1; } }
            }
            println!("{:<22} {:<14} {:>8.1}M {:>8} {:>8.1}M {:>6.0}% {:>7} {:>5.1}s {:>5.1}x",
                     &name[..name.len().min(22)], label, mb(instant),
                     refined.map(|r| format!("{:.1}M", mb(r))).unwrap_or("-".into()),
                     mb(actual), pct(instant),
                     refined.map(|r| format!("{:.0}%", pct(r))).unwrap_or("-".into()), ref_s, speed);
        }
    }
    println!("\nresolution mode: instant within 15%: {inst_ok}/{n_res}, refined within 15%: {ref_ok}/{n_res}");
    println!("target mode: under target: {tgt_ok}/{n_tgt}");
}

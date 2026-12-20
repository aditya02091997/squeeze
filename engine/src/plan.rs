//! Option lists for the Configure screen, per-file job planning and the disk check.

use crate::estimate::{instant_for_res, target_bytes};
use crate::ffargs::{EncoderKind, RateControl};
use crate::naming::{output_name, unique_path_avoiding};
use crate::probe::VideoInfo;
use crate::sizing::{
    AUDIO_KBPS, Choice, Codec, Res, Source, available_resolutions, output_dims, plan_target,
};
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResOption {
    pub res: Res,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetOption {
    pub mb: f64,
    pub total_bytes: u64,
    pub blurry: bool,
    pub min_watchable_mb: Option<u32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlannedJob {
    pub output: PathBuf,
    pub width: u32,
    pub height: u32,
    pub rate: RateControl,
    /// 0 means the source has no audio track.
    pub audio_kbps: u32,
}

fn source(f: &VideoInfo) -> Source {
    Source { width: f.width, height: f.height, fps: f.fps, duration_s: f.duration_s }
}

fn audio_for(f: &VideoInfo) -> u32 {
    if f.has_audio { AUDIO_KBPS } else { 0 }
}

/// The chosen resolution if the file can reach it, else Original.
fn effective_res(f: &VideoInfo, res: Res) -> Res {
    if available_resolutions(f.width, f.height).contains(&res) { res } else { Res::Original }
}

pub fn resolution_options(files: &[VideoInfo], codec: Codec, enc: EncoderKind) -> Vec<ResOption> {
    let mut all = vec![Res::Original];
    all.extend(Res::PRESETS);
    all.into_iter()
        .filter(|r| files.iter().any(|f| available_resolutions(f.width, f.height).contains(r)))
        .map(|res| {
            let total_bytes = files
                .iter()
                .map(|f| {
                    instant_for_res(
                        f.width, f.height, f.fps, f.duration_s,
                        effective_res(f, res), codec, enc, audio_for(f),
                    )
                })
                .sum();
            ResOption { res, total_bytes }
        })
        .collect()
}

/// The size a file is actually planned at for a target: the target, or the
/// source's own size (decimal MB) when that is smaller, so a target-size export
/// never makes a file bigger. An unknown (0) source size leaves the target as is.
pub fn effective_target_mb(f: &VideoInfo, target_mb: f64) -> f64 {
    let src_mb = f.size_bytes as f64 / 1_000_000.0;
    if f.size_bytes > 0 && src_mb < target_mb { src_mb } else { target_mb }
}

pub fn target_option(files: &[VideoInfo], mb: f64, codec: Codec) -> TargetOption {
    // A file already under the target can't be made "watchable" by raising the
    // target, so only files capped by the target itself count toward the warning.
    let plans: Vec<_> = files
        .iter()
        .filter(|f| effective_target_mb(f, mb) == mb)
        .map(|f| plan_target(&source(f), mb, codec))
        .collect();
    TargetOption {
        mb,
        total_bytes: files.iter().map(|f| target_bytes(effective_target_mb(f, mb))).sum(),
        blurry: plans.iter().any(|p| p.below_floor),
        min_watchable_mb: plans.iter().filter(|p| p.below_floor).filter_map(|p| p.min_watchable_mb).max(),
    }
}

pub fn plan_job(
    info: &VideoInfo,
    src: &Path,
    choice: Choice,
    codec: Codec,
    out_dir: &Path,
    taken: &[PathBuf],
) -> PlannedJob {
    match choice {
        Choice::Resolution(res) => {
            let res = effective_res(info, res);
            let (width, height) = output_dims(info.width, info.height, res);
            let name = output_name(src, &Choice::Resolution(res), codec);
            PlannedJob {
                output: unique_path_avoiding(&out_dir.join(name), taken),
                width,
                height,
                rate: RateControl::Quality,
                audio_kbps: audio_for(info),
            }
        }
        Choice::TargetMb(mb) => {
            let p = plan_target(&source(info), effective_target_mb(info, mb), codec);
            let name = output_name(src, &choice, codec);
            PlannedJob {
                output: unique_path_avoiding(&out_dir.join(name), taken),
                width: p.width,
                height: p.height,
                rate: RateControl::Bitrate { video_kbps: p.video_kbps },
                audio_kbps: p.audio_kbps,
            }
        }
    }
}

/// Free space available to unprivileged writes on the volume holding `dir`.
#[cfg(unix)]
pub fn free_bytes(dir: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(dir.as_os_str().as_bytes()).ok()?;
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c.as_ptr(), &mut st) } != 0 {
        return None;
    }
    Some(st.f_bavail as u64 * st.f_frsize as u64)
}

#[cfg(windows)]
pub fn free_bytes(dir: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let wide: Vec<u16> = dir.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let mut avail = 0u64;
    let ok = unsafe {
        GetDiskFreeSpaceExW(wide.as_ptr(), &mut avail, std::ptr::null_mut(), std::ptr::null_mut())
    };
    (ok != 0).then_some(avail)
}

#[cfg(not(any(unix, windows)))]
pub fn free_bytes(_dir: &Path) -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    // Sources are large (10 GB) unless a test says otherwise, so targets never exceed them.
    fn vi(w: u32, h: u32, dur: f64, audio: bool) -> VideoInfo {
        vs(w, h, dur, audio, 10_000_000_000)
    }

    fn vs(w: u32, h: u32, dur: f64, audio: bool, size_bytes: u64) -> VideoInfo {
        VideoInfo {
            width: w, height: h, rotation: 0, fps: 30.0, duration_s: dur, size_bytes,
            has_audio: audio, hdr: false, video_codec: "h264".into(), creation_time: None,
        }
    }

    #[test]
    fn target_above_source_size_never_inflates() {
        // 3 MB, 10 s source with a 100 MB target: plan as if the target were 3 MB.
        // 3 MB * 8000 / 10 s = 2400 kbps total (>= 1000, so 128 kbps audio);
        // video = 2400 * 0.98 - 128 = 2224 kbps.
        let small = vs(1920, 1080, 10.0, true, 3_000_000);
        let job = plan_job(&small, Path::new("/in/clip.mov"), Choice::TargetMb(100.0),
            Codec::H264, Path::new("/o"), &[]);
        match job.rate {
            RateControl::Bitrate { video_kbps } => assert!((video_kbps - 2224.0).abs() < 1e-6, "got {video_kbps}"),
            _ => panic!("expected bitrate"),
        }
        assert_eq!(job.audio_kbps, 128);
        // The name still reflects the user's chosen target.
        assert_eq!(job.output, Path::new("/o/clip_100MB.mp4"));

        // Totals: the small file counts at its own size, the big one at the target.
        let files = [small, vi(1920, 1080, 60.0, true)];
        assert_eq!(target_option(&files, 20.0, Codec::H264).total_bytes, 3_000_000 + 20_000_000);
        // A source exactly at the target is unchanged by the cap.
        let exact = [vs(1920, 1080, 60.0, true, 20_000_000)];
        assert_eq!(target_option(&exact, 20.0, Codec::H264).total_bytes, 20_000_000);
        // A tiny long source under the target isn't flagged blurry: a bigger
        // target couldn't help it (1 MB over 1 h would be below the floor).
        let tiny = [vs(1920, 1080, 3600.0, true, 1_000_000)];
        let t = target_option(&tiny, 10.0, Codec::H264);
        assert_eq!((t.blurry, t.min_watchable_mb, t.total_bytes), (false, None, 1_000_000));
    }

    #[test]
    fn resolution_options_union_and_cap() {
        let files = [vi(3840, 2160, 60.0, true), vi(1280, 720, 60.0, true)];
        let opts = resolution_options(&files, Codec::H264, EncoderKind::Software);
        let res: Vec<Res> = opts.iter().map(|o| o.res).collect();
        assert_eq!(
            res,
            vec![Res::Original, Res::P2160, Res::P1440, Res::P1080, Res::P720, Res::P480]
        );
        let o1080 = opts.iter().find(|o| o.res == Res::P1080).unwrap();
        // Software H.264 bpp 0.032, 30 fps, 60 s, audio 128 kbps, +2% overhead.
        // 4K file at 1080p: 0.032*1920*1080*30*60/8 = 14_929_920; audio 960_000;
        //   (14_929_920 + 960_000) * 1.02 = 16_207_718.4
        // 720p file stays Original: 0.032*1280*720*30*60/8 = 6_635_520; + 960_000;
        //   7_595_520 * 1.02 = 7_747_430.4
        // Total 23_955_148 (+-1 for float truncation).
        let expect: u64 = 23_955_148;
        assert!(o1080.total_bytes.abs_diff(expect) <= 1, "got {}", o1080.total_bytes);
    }

    #[test]
    fn plan_job_caps_resolution_per_file() {
        let dir = Path::new("/nonexistent_out");
        let big = plan_job(&vi(3840, 2160, 10.0, true), Path::new("/in/big.mov"),
            Choice::Resolution(Res::P1080), Codec::H264, dir, &[]);
        assert_eq!((big.width, big.height), (1920, 1080));
        assert_eq!(big.output, dir.join("big_1080p.mp4"));
        let small = plan_job(&vi(1280, 720, 10.0, true), Path::new("/in/small.mov"),
            Choice::Resolution(Res::P1080), Codec::H264, dir, &[]);
        assert_eq!((small.width, small.height), (1280, 720));
        assert_eq!(small.output, dir.join("small_original.mp4"));
        assert_eq!(small.rate, RateControl::Quality);
        assert_eq!(small.audio_kbps, 128);
    }

    #[test]
    fn batch_names_never_collide() {
        let dir = Path::new("/nonexistent_out");
        let info = vi(1920, 1080, 10.0, true);
        let c = Choice::Resolution(Res::P720);
        let a = plan_job(&info, Path::new("/x/a.mp4"), c, Codec::H264, dir, &[]);
        let b = plan_job(&info, Path::new("/y/a.mp4"), c, Codec::H264, dir, &[a.output.clone()]);
        assert_eq!(a.output, dir.join("a_720p.mp4"));
        assert_eq!(b.output, dir.join("a_720p (2).mp4"));
    }

    #[test]
    fn target_option_totals_per_file() {
        let files = [vi(1920, 1080, 60.0, true), vi(1920, 1080, 60.0, true)];
        let t = target_option(&files, 20.0, Codec::H264);
        assert_eq!(t.total_bytes, 40_000_000);
        assert!(!t.blurry);
        assert_eq!(t.min_watchable_mb, None);
    }

    #[test]
    fn target_option_flags_blurry_with_min_size() {
        let files = [vi(1920, 1080, 60.0, true), vi(1920, 1080, 3600.0, true)];
        let t = target_option(&files, 10.0, Codec::H264);
        assert!(t.blurry);
        // 1080p30 H.264 at 10 MB over 1 h is below the floor even at 480p.
        // 480p dims = 854x480 (426.67 rounded to even 854) = 409_920 px.
        // min video kbps = 0.04*409_920*30/1000 = 491.904; +96 audio = 587.904;
        // /0.98 = 599.902; * 3600 s / 8000 = 269.96 -> ceil 270 MB.
        assert_eq!(t.min_watchable_mb, Some(270));
        // Two blurry files: the larger requirement wins (1800 s -> 134.98 -> 135 MB).
        let both = [vi(1920, 1080, 1800.0, true), vi(1920, 1080, 3600.0, true)];
        assert_eq!(target_option(&both, 10.0, Codec::H264).min_watchable_mb, Some(270));
        let both = [vi(1920, 1080, 3600.0, true), vi(1920, 1080, 1800.0, true)];
        assert_eq!(target_option(&both, 10.0, Codec::H264).min_watchable_mb, Some(270));
        let short = [vi(1920, 1080, 1800.0, true)];
        assert_eq!(target_option(&short, 10.0, Codec::H264).min_watchable_mb, Some(135));
        let job = plan_job(&files[1], Path::new("/in/long.mp4"), Choice::TargetMb(10.0),
            Codec::H264, Path::new("/nonexistent_out"), &[]);
        assert_eq!(job.output, Path::new("/nonexistent_out/long_10MB.mp4"));
        assert!(matches!(job.rate, RateControl::Bitrate { .. }));
    }

    #[test]
    fn options_for_silent_short_clip() {
        let files = [vi(1920, 1080, 1.5, false)];
        for o in resolution_options(&files, Codec::Hevc, EncoderKind::Software) {
            assert!(o.total_bytes > 0, "{:?}", o);
        }
        let t = target_option(&files, 10.0, Codec::H264);
        assert!(t.total_bytes > 0);
        let j = plan_job(&files[0], Path::new("/in/s.mp4"), Choice::Resolution(Res::P720),
            Codec::H264, Path::new("/o"), &[]);
        assert_eq!(j.audio_kbps, 0);
        let t = plan_job(&files[0], Path::new("/in/s.mp4"), Choice::TargetMb(10.0),
            Codec::H264, Path::new("/o"), &[]);
        match t.rate {
            RateControl::Bitrate { video_kbps } => assert!(video_kbps.is_finite() && video_kbps > 0.0),
            _ => panic!("expected bitrate"),
        }
    }

    #[test]
    fn free_bytes_of_temp_dir_is_some() {
        assert!(free_bytes(&std::env::temp_dir()).unwrap() > 0);
    }
}

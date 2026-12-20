//! Size math from the PRD's "Size estimation" section.

use serde::{Deserialize, Serialize};

/// Kilobits per MB. Decimal MB (as Finder and Explorer's size column show them), so a
/// "20 MB" export never reads as over 20 MB. The PRD's 8192 would overshoot by ~5%.
pub const KBIT_PER_MB: f64 = 8000.0;
const CONTAINER_OVERHEAD: f64 = 0.02;
/// Below this total bitrate the audio drops from 128 to 96 kbps.
const TIGHT_TOTAL_KBPS: f64 = 1000.0;
pub const AUDIO_KBPS: u32 = 128;
pub const AUDIO_KBPS_TIGHT: u32 = 96;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Codec {
    H264,
    Hevc,
}

impl Codec {
    /// Minimum bits per pixel before the result looks too blurry (to be tuned).
    pub fn quality_floor_bpp(self) -> f64 {
        match self {
            Codec::H264 => 0.04,
            Codec::Hevc => 0.025,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Res {
    Original,
    P2160,
    P1440,
    P1080,
    P720,
    P480,
}

impl Res {
    pub const PRESETS: [Res; 5] = [Res::P2160, Res::P1440, Res::P1080, Res::P720, Res::P480];

    pub fn short_edge(self) -> Option<u32> {
        match self {
            Res::Original => None,
            Res::P2160 => Some(2160),
            Res::P1440 => Some(1440),
            Res::P1080 => Some(1080),
            Res::P720 => Some(720),
            Res::P480 => Some(480),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Res::Original => "Original",
            Res::P2160 => "2160p",
            Res::P1440 => "1440p",
            Res::P1080 => "1080p",
            Res::P720 => "720p",
            Res::P480 => "480p",
        }
    }
}

/// What the user picked: a resolution preset or a per-file size target in MB.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", content = "value", rename_all = "camelCase")]
pub enum Choice {
    Resolution(Res),
    TargetMb(f64),
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Source {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub duration_s: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TargetPlan {
    pub res: Res,
    pub width: u32,
    pub height: u32,
    pub video_kbps: f64,
    pub audio_kbps: u32,
    pub below_floor: bool,
    /// When below the floor: the smallest whole-MB size that stays watchable.
    pub min_watchable_mb: Option<u32>,
}

fn total_kbps(target_mb: f64, duration_s: f64) -> f64 {
    target_mb * KBIT_PER_MB / duration_s
}

pub fn audio_kbps_for_target(target_mb: f64, duration_s: f64) -> u32 {
    if total_kbps(target_mb, duration_s) < TIGHT_TOTAL_KBPS {
        AUDIO_KBPS_TIGHT
    } else {
        AUDIO_KBPS
    }
}

pub fn video_kbps_for_target(target_mb: f64, duration_s: f64, audio_kbps: u32) -> f64 {
    total_kbps(target_mb, duration_s) * (1.0 - CONTAINER_OVERHEAD) - audio_kbps as f64
}

fn even(x: f64) -> u32 {
    ((x / 2.0).round() as u32 * 2).max(2)
}

/// Output size for a preset: the short edge is set, aspect ratio kept, never upscaled.
pub fn output_dims(w: u32, h: u32, res: Res) -> (u32, u32) {
    let short = w.min(h);
    let target = match res.short_edge() {
        Some(t) if t < short => t,
        _ => return (w & !1, h & !1),
    };
    let long = w.max(h) as f64 * target as f64 / short as f64;
    let (long, target) = (even(long), target);
    if w >= h { (long, target) } else { (target, long) }
}

/// Original first, then every preset whose short edge is at or below the source's.
pub fn available_resolutions(w: u32, h: u32) -> Vec<Res> {
    let short = w.min(h);
    let mut out = vec![Res::Original];
    out.extend(Res::PRESETS.iter().copied().filter(|r| r.short_edge().unwrap() <= short));
    out
}

/// Candidates for target-size mode, largest first. Original stands in for the
/// source size only when it isn't already one of the presets.
fn target_candidates(w: u32, h: u32) -> Vec<Res> {
    let short = w.min(h);
    let presets: Vec<Res> =
        Res::PRESETS.iter().copied().filter(|r| r.short_edge().unwrap() <= short).collect();
    let mut out = Vec::new();
    if !presets.iter().any(|r| r.short_edge() == Some(short)) {
        out.push(Res::Original);
    }
    out.extend(presets);
    out
}

fn bpp(video_kbps: f64, w: u32, h: u32, fps: f64) -> f64 {
    video_kbps * 1000.0 / (w as f64 * h as f64 * fps)
}

pub fn plan_target(src: &Source, target_mb: f64, codec: Codec) -> TargetPlan {
    let audio = audio_kbps_for_target(target_mb, src.duration_s);
    let video = video_kbps_for_target(target_mb, src.duration_s, audio);
    let floor = codec.quality_floor_bpp();
    let candidates = target_candidates(src.width, src.height);

    for &res in &candidates {
        let (w, h) = output_dims(src.width, src.height, res);
        if bpp(video, w, h, src.fps) >= floor {
            return TargetPlan {
                res, width: w, height: h, video_kbps: video, audio_kbps: audio,
                below_floor: false, min_watchable_mb: None,
            };
        }
    }

    let res = *candidates.last().unwrap();
    let (w, h) = output_dims(src.width, src.height, res);
    let min_video = floor * w as f64 * h as f64 * src.fps / 1000.0;
    let min_total = (min_video + AUDIO_KBPS_TIGHT as f64) / (1.0 - CONTAINER_OVERHEAD);
    let min_mb = (min_total * src.duration_s / KBIT_PER_MB).ceil() as u32;
    TargetPlan {
        res, width: w, height: h, video_kbps: video.max(1.0), audio_kbps: audio,
        below_floor: true, min_watchable_mb: Some(min_mb),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn src(w: u32, h: u32) -> Source {
        Source { width: w, height: h, fps: 30.0, duration_s: 60.0 }
    }

    #[test]
    fn video_bitrate_subtracts_audio_and_two_percent_overhead() {
        // 20 MB over 60 s = 2666.67 kbps total; 98% = 2613.33; minus 128 audio.
        let kbps = video_kbps_for_target(20.0, 60.0, 128);
        assert!((kbps - 2485.33).abs() < 0.1, "got {kbps}");
    }

    #[test]
    fn audio_drops_to_96_when_budget_is_tight() {
        assert_eq!(audio_kbps_for_target(100.0, 60.0), 128); // ~13.6 Mbps
        assert_eq!(audio_kbps_for_target(5.0, 60.0), 96); // ~667 kbps
    }

    #[test]
    fn preset_scales_short_edge_of_landscape_and_portrait() {
        assert_eq!(output_dims(3840, 2160, Res::P1080), (1920, 1080));
        assert_eq!(output_dims(2160, 3840, Res::P720), (720, 1280));
    }

    #[test]
    fn preset_dims_are_even() {
        // 1440x1080 (4:3) at 480p short edge = 640x480; odd case: 1000x562 -> 480 short
        // long = 1000*480/562 = 854.09 -> 854
        assert_eq!(output_dims(1000, 562, Res::P480), (854, 480));
        let (w, h) = output_dims(1001, 563, Res::Original);
        assert_eq!((w % 2, h % 2), (0, 0));
    }

    #[test]
    fn only_presets_at_or_below_source_are_offered() {
        let r = available_resolutions(1920, 1080);
        assert_eq!(r, vec![Res::Original, Res::P1080, Res::P720, Res::P480]);
        let portrait = available_resolutions(1080, 1920);
        assert_eq!(portrait, vec![Res::Original, Res::P1080, Res::P720, Res::P480]);
    }

    #[test]
    fn target_mode_picks_highest_resolution_above_floor() {
        // 4K 30 fps 60 s, 100 MB H.264: video ~12.9 Mbps.
        // bpp 2160p = 12.9e6/(3840*2160*30) = 0.052 >= 0.04 -> 2160p
        let p = plan_target(&src(3840, 2160), 100.0, Codec::H264);
        assert_eq!(p.res, Res::P2160);
        assert!(!p.below_floor);
        // 25 MB: video ~3.14 Mbps. 1440p bpp = 0.028 < 0.04; 1080p bpp = 0.050 -> 1080p
        let p = plan_target(&src(3840, 2160), 25.0, Codec::H264);
        assert_eq!(p.res, Res::P1080);
        // 20 MB: video ~2.49 Mbps. 1080p bpp = 0.03995, just under -> 720p
        assert_eq!(plan_target(&src(3840, 2160), 20.0, Codec::H264).res, Res::P720);
    }

    #[test]
    fn hevc_floor_allows_higher_resolution_than_h264() {
        // 30 MB: video ~3.79 Mbps. H.264 1440p 0.034 < 0.04 -> 1080p; HEVC 0.034 >= 0.025 -> 1440p
        assert_eq!(plan_target(&src(3840, 2160), 30.0, Codec::H264).res, Res::P1080);
        assert_eq!(plan_target(&src(3840, 2160), 30.0, Codec::Hevc).res, Res::P1440);
    }

    #[test]
    fn too_small_target_warns_and_suggests_minimum_size() {
        // 2 MB for 60 s at 480p is far below the floor.
        let p = plan_target(&src(1920, 1080), 2.0, Codec::H264);
        assert_eq!(p.res, Res::P480);
        assert!(p.below_floor);
        // Min size: 480p bpp 0.04 -> 854*480*30*0.04 = 491.9 kbps video + 96 audio,
        // /0.98, *60/8000 -> ~4.5 MB; suggested size is rounded up to whole MB.
        assert_eq!(p.min_watchable_mb, Some(5));
    }

    #[test]
    fn target_never_upscales_small_sources() {
        // 640x360 source at a generous target stays at Original.
        let p = plan_target(&src(640, 360), 100.0, Codec::H264);
        assert_eq!(p.res, Res::Original);
    }
}

//! Output size estimates: instant (lookup table) and refined (sample encodes).

use crate::ffargs::EncoderKind;
use crate::sizing::{output_dims, Codec, Res, KBIT_PER_MB};

const OVERHEAD: f64 = 0.02;
const SAMPLE_COUNT: usize = 5;
const SAMPLE_LEN_S: f64 = 2.0;

/// Typical bits per pixel at 1080p for each encoder family and codec at the fixed
/// quality levels in `ffargs`. Calibrated on the test set (`scripts/calibrate`).
fn base_bpp(codec: Codec, enc: EncoderKind) -> f64 {
    match (enc.is_hardware(), codec) {
        (false, Codec::H264) => 0.090,
        (false, Codec::Hevc) => 0.050,
        (true, Codec::H264) => 0.120,
        (true, Codec::Hevc) => 0.070,
    }
}

/// Larger frames need fewer bits per pixel for the same look.
const PIXEL_EXPONENT: f64 = -0.25;
const REF_PIXELS: f64 = 1920.0 * 1080.0;

fn audio_bytes(audio_kbps: u32, duration_s: f64) -> f64 {
    audio_kbps as f64 * 1000.0 / 8.0 * duration_s
}

pub fn instant_bytes(w: u32, h: u32, fps: f64, duration_s: f64, codec: Codec, enc: EncoderKind, audio_kbps: u32) -> u64 {
    let px = w as f64 * h as f64;
    let bpp = base_bpp(codec, enc) * (px / REF_PIXELS).powf(PIXEL_EXPONENT);
    let video = bpp * px * fps * duration_s / 8.0;
    ((video + audio_bytes(audio_kbps, duration_s)) * (1.0 + OVERHEAD)) as u64
}

#[allow(clippy::too_many_arguments)]
pub fn instant_for_res(w: u32, h: u32, fps: f64, duration_s: f64, res: Res, codec: Codec, enc: EncoderKind, audio_kbps: u32) -> u64 {
    let (ow, oh) = output_dims(w, h, res);
    instant_bytes(ow, oh, fps, duration_s, codec, enc, audio_kbps)
}

pub fn target_bytes(target_mb: f64) -> u64 {
    (target_mb * KBIT_PER_MB * 1000.0 / 8.0) as u64
}

/// `(start_s, len_s)` for refined-estimate sample encodes.
pub fn sample_ranges(duration_s: f64) -> Vec<(f64, f64)> {
    if duration_s <= SAMPLE_COUNT as f64 * SAMPLE_LEN_S * 2.0 {
        return vec![(0.0, duration_s)];
    }
    (0..SAMPLE_COUNT)
        .map(|i| {
            let centre = duration_s * (i as f64 + 0.5) / SAMPLE_COUNT as f64;
            (centre - SAMPLE_LEN_S / 2.0, SAMPLE_LEN_S)
        })
        .collect()
}

/// Full-length size from video-only samples, plus audio and container overhead.
pub fn extrapolate_bytes(sample_bytes: u64, sample_s: f64, duration_s: f64, audio_kbps: u32) -> u64 {
    let video = sample_bytes as f64 / sample_s * duration_s;
    ((video + audio_bytes(audio_kbps, duration_s)) * (1.0 + OVERHEAD)).round() as u64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ffargs::EncoderKind;
    use crate::sizing::{Codec, Res};

    #[test]
    fn five_two_second_samples_spread_evenly() {
        let r = sample_ranges(100.0);
        assert_eq!(r.len(), 5);
        // Centres at 10, 30, 50, 70, 90 s.
        let starts: Vec<f64> = r.iter().map(|x| x.0).collect();
        assert_eq!(starts, vec![9.0, 29.0, 49.0, 69.0, 89.0]);
        assert!(r.iter().all(|x| x.1 == 2.0));
    }

    #[test]
    fn short_videos_are_sampled_whole() {
        assert_eq!(sample_ranges(8.0), vec![(0.0, 8.0)]);
    }

    #[test]
    fn extrapolates_video_and_adds_audio_and_overhead() {
        // 10 s of samples = 1_000_000 bytes -> 100 kB/s video; 60 s = 6 MB video.
        // audio 128 kbps * 60 s = 960_000 bytes. Sum 6.96 MB, +2% = 7_099_200.
        let b = extrapolate_bytes(1_000_000, 10.0, 60.0, 128);
        assert_eq!(b, 7_099_200);
    }

    #[test]
    fn instant_estimate_scales_with_pixels_and_duration() {
        let a = instant_bytes(1920, 1080, 30.0, 60.0, Codec::H264, EncoderKind::Software, 128);
        let b = instant_bytes(1920, 1080, 30.0, 120.0, Codec::H264, EncoderKind::Software, 128);
        let c = instant_bytes(1280, 720, 30.0, 60.0, Codec::H264, EncoderKind::Software, 128);
        assert!((b as f64 / a as f64 - 2.0).abs() < 0.01);
        assert!(c < a);
    }

    #[test]
    fn hevc_estimates_smaller_than_h264_and_hardware_larger_than_software() {
        let sw264 = instant_bytes(1920, 1080, 30.0, 60.0, Codec::H264, EncoderKind::Software, 128);
        let sw265 = instant_bytes(1920, 1080, 30.0, 60.0, Codec::Hevc, EncoderKind::Software, 128);
        let hw264 = instant_bytes(1920, 1080, 30.0, 60.0, Codec::H264, EncoderKind::VideoToolbox, 128);
        assert!(sw265 < sw264);
        assert!(hw264 > sw264);
    }

    #[test]
    fn target_mode_estimate_is_the_target() {
        assert_eq!(target_bytes(20.0), 20_000_000);
    }

    #[test]
    fn original_resolution_uses_source_pixels() {
        let o = instant_for_res(1920, 1080, 30.0, 60.0, Res::Original, Codec::H264, EncoderKind::Software, 128);
        let p = instant_for_res(1920, 1080, 30.0, 60.0, Res::P1080, Codec::H264, EncoderKind::Software, 128);
        assert_eq!(o, p);
    }
}

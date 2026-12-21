//! Building ffmpeg command lines for exports and sample encodes.

use crate::probe::VideoInfo;
use crate::sizing::Codec;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EncoderKind {
    VideoToolbox,
    Nvenc,
    Qsv,
    Amf,
    Software,
}

impl EncoderKind {
    pub fn is_hardware(self) -> bool {
        self != EncoderKind::Software
    }

    pub fn codec_name(self, codec: Codec) -> &'static str {
        use Codec::*;
        use EncoderKind::*;
        match (self, codec) {
            (VideoToolbox, H264) => "h264_videotoolbox",
            (VideoToolbox, Hevc) => "hevc_videotoolbox",
            (Nvenc, H264) => "h264_nvenc",
            (Nvenc, Hevc) => "hevc_nvenc",
            (Qsv, H264) => "h264_qsv",
            (Qsv, Hevc) => "hevc_qsv",
            (Amf, H264) => "h264_amf",
            (Amf, Hevc) => "hevc_amf",
            (Software, H264) => "libx264",
            (Software, Hevc) => "libx265",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RateControl {
    /// Fixed quality (resolution mode): size depends on content.
    Quality,
    /// Single-pass VBR at this video bitrate, max rate capped at 1.5x (target-size mode).
    Bitrate { video_kbps: f64 },
}

/// Optional ffmpeg features found at startup.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Caps {
    pub zscale: bool,
}

pub struct EncodeJob<'a> {
    pub input: &'a Path,
    pub output: &'a Path,
    pub info: &'a VideoInfo,
    pub codec: Codec,
    pub encoder: EncoderKind,
    pub rate: RateControl,
    /// Output size in display orientation.
    pub width: u32,
    pub height: u32,
    /// `None` drops audio (sample encodes).
    pub audio_kbps: Option<u32>,
    pub threads: Option<u32>,
    /// `(start_s, duration_s)` for sample encodes; written with `-y` and no faststart.
    pub range: Option<(f64, f64)>,
    pub caps: Caps,
}

/// Fixed quality levels for resolution mode (to be tuned on the test set).
fn quality_args(enc: EncoderKind, codec: Codec) -> Vec<String> {
    let hevc = codec == Codec::Hevc;
    let v: Vec<&str> = match enc {
        EncoderKind::Software => vec!["-crf", if hevc { "28" } else { "23" }],
        EncoderKind::VideoToolbox => vec!["-q:v", if hevc { "55" } else { "58" }],
        EncoderKind::Nvenc => vec!["-rc", "vbr", "-cq", if hevc { "28" } else { "23" }, "-b:v", "0"],
        EncoderKind::Qsv => vec!["-global_quality", if hevc { "26" } else { "23" }],
        EncoderKind::Amf => vec!["-rc", "qvbr", "-qvbr_quality_level", if hevc { "26" } else { "23" }],
    };
    v.into_iter().map(String::from).collect()
}

fn bitrate_args(enc: EncoderKind, kbps: f64) -> Vec<String> {
    let k = kbps.round().max(1.0) as u64;
    let mut v = vec![];
    if enc == EncoderKind::Nvenc {
        v.extend(["-rc".to_string(), "vbr".to_string()]);
    }
    v.extend([
        "-b:v".to_string(), format!("{k}k"),
        "-maxrate".to_string(), format!("{}k", (kbps * 1.5).round() as u64),
        "-bufsize".to_string(), format!("{}k", k * 2),
    ]);
    v
}

fn fmt_secs(s: f64) -> String {
    let t = format!("{s:.3}");
    t.trim_end_matches('0').trim_end_matches('.').to_string()
}

const TONEMAP_CPU: &str = "zscale=t=linear:npl=100,format=gbrpf32le,zscale=p=bt709,tonemap=hable:desat=0,zscale=t=bt709:m=bt709:r=tv";

pub fn build_args(j: &EncodeJob) -> Vec<String> {
    let info = j.info;
    let rotated = info.rotation % 180 == 90;
    // With -noautorotate, filters see the coded frame; the rotation tag passes through.
    let (cw, ch) = if rotated { (j.height, j.width) } else { (j.width, j.height) };
    let (sw, sh) = if rotated { (info.height, info.width) } else { (info.width, info.height) };
    let scale = (cw, ch) != (sw & !1, sh & !1);
    let tone_map = info.hdr && j.codec == Codec::H264;
    let keep_hdr = info.hdr && j.codec == Codec::Hevc;

    // GPU frames end to end where a GPU scaler exists and can handle the colour work.
    let gpu_frames = match j.encoder {
        EncoderKind::VideoToolbox => true,
        EncoderKind::Nvenc | EncoderKind::Qsv => !tone_map,
        _ => false,
    };

    let mut a: Vec<String> = ["-hide_banner", "-nostdin", "-loglevel", "error", "-nostats", "-progress", "pipe:1"]
        .iter().map(|s| s.to_string()).collect();
    let mut push = |xs: &[&str]| a.extend(xs.iter().map(|s| s.to_string()));

    match j.encoder {
        EncoderKind::VideoToolbox => push(&["-hwaccel", "videotoolbox"]),
        EncoderKind::Nvenc => push(&["-hwaccel", "cuda"]),
        EncoderKind::Qsv => push(&["-hwaccel", "qsv"]),
        EncoderKind::Amf => push(&["-hwaccel", "d3d11va"]),
        EncoderKind::Software => {}
    }
    if gpu_frames {
        match j.encoder {
            EncoderKind::VideoToolbox => push(&["-hwaccel_output_format", "videotoolbox_vld"]),
            EncoderKind::Nvenc => push(&["-hwaccel_output_format", "cuda"]),
            EncoderKind::Qsv => push(&["-hwaccel_output_format", "qsv"]),
            _ => {}
        }
    }
    push(&["-noautorotate"]);
    let mut a = a;
    if let Some((start, _)) = j.range {
        a.extend(["-ss".into(), fmt_secs(start)]);
    }
    a.extend(["-i".into(), j.input.to_string_lossy().into_owned()]);
    if let Some((_, dur)) = j.range {
        a.extend(["-t".into(), fmt_secs(dur)]);
    }

    // Video filter chain.
    let vf = if gpu_frames {
        let mut f = Vec::new();
        match j.encoder {
            EncoderKind::VideoToolbox => {
                let mut s = format!("scale_vt=w={cw}:h={ch}");
                if tone_map {
                    s.push_str(":color_matrix=bt709:color_primaries=bt709:color_transfer=bt709");
                }
                if scale || tone_map {
                    f.push(s);
                }
            }
            EncoderKind::Nvenc if scale => f.push(format!("scale_cuda={cw}:{ch}")),
            EncoderKind::Qsv if scale => f.push(format!("scale_qsv=w={cw}:h={ch}")),
            _ => {}
        }
        f.join(",")
    } else {
        let mut f = Vec::new();
        if tone_map && j.caps.zscale {
            f.push(TONEMAP_CPU.to_string());
        }
        if scale {
            f.push(format!("scale={cw}:{ch}:flags=bicubic"));
        }
        f.push(if keep_hdr { "format=yuv420p10le" } else { "format=yuv420p" }.to_string());
        f.join(",")
    };
    if !vf.is_empty() {
        a.extend(["-vf".into(), vf]);
    }

    a.extend(["-map".into(), "0:v:0".into()]);
    match j.audio_kbps {
        Some(k) => a.extend(["-map".into(), "0:a:0?".into(), "-c:a".into(), "aac".into(), "-b:a".into(), format!("{k}k")]),
        None => a.push("-an".into()),
    }

    a.extend(["-c:v".into(), j.encoder.codec_name(j.codec).into()]);
    match j.rate {
        RateControl::Quality => a.extend(quality_args(j.encoder, j.codec)),
        RateControl::Bitrate { video_kbps } => a.extend(bitrate_args(j.encoder, video_kbps)),
    }
    if j.encoder == EncoderKind::Software {
        a.extend(["-preset".into(), "fast".into()]);
    }
    if j.codec == Codec::Hevc {
        a.extend(["-tag:v".into(), "hvc1".into()]);
        if keep_hdr {
            a.extend(["-profile:v".into(), "main10".into()]);
        }
    }
    if let Some(t) = j.threads {
        a.extend(["-threads".into(), t.to_string()]);
    }

    a.extend(["-map_metadata".into(), "0".into()]);
    if j.range.is_none() {
        a.extend(["-movflags".into(), "+faststart".into(), "-n".into()]);
    } else {
        a.push("-y".into());
    }
    // Output is MP4 only, whatever the file name says.
    a.extend(["-f".into(), "mp4".into()]);
    a.push(j.output.to_string_lossy().into_owned());
    a
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::probe::VideoInfo;
    use crate::sizing::Codec;
    use std::path::Path;

    fn info(w: u32, h: u32, rotation: u32, hdr: bool) -> VideoInfo {
        VideoInfo {
            width: w, height: h, rotation, fps: 30.0, duration_s: 60.0, size_bytes: 1,
            has_audio: true, hdr, video_codec: "hevc".into(), creation_time: None,
        }
    }

    fn job<'a>(i: &'a VideoInfo, codec: Codec, enc: EncoderKind) -> EncodeJob<'a> {
        EncodeJob {
            input: Path::new("/in/a.mov"),
            output: Path::new("/out/a_1080p.mp4"),
            info: i,
            codec,
            encoder: enc,
            rate: RateControl::Quality,
            width: 1920,
            height: 1080,
            audio_kbps: Some(128),
            threads: None,
            range: None,
            caps: Caps { zscale: false },
        }
    }

    fn val<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
        args.iter().position(|a| a == flag).map(|i| args[i + 1].as_str())
    }

    #[test]
    fn software_h264_quality_scales_on_cpu() {
        let i = info(3840, 2160, 0, false);
        let a = build_args(&job(&i, Codec::H264, EncoderKind::Software));
        assert_eq!(val(&a, "-c:v"), Some("libx264"));
        assert_eq!(val(&a, "-crf"), Some("23"));
        assert_eq!(val(&a, "-vf"), Some("scale=1920:1080:flags=bicubic,format=yuv420p"));
        assert!(!a.iter().any(|x| x == "-hwaccel"));
    }

    #[test]
    fn videotoolbox_hevc_bitrate_stays_on_gpu() {
        let i = info(3840, 2160, 0, false);
        let mut j = job(&i, Codec::Hevc, EncoderKind::VideoToolbox);
        j.rate = RateControl::Bitrate { video_kbps: 2548.0 };
        let a = build_args(&j);
        assert_eq!(val(&a, "-hwaccel"), Some("videotoolbox"));
        assert_eq!(val(&a, "-hwaccel_output_format"), Some("videotoolbox_vld"));
        assert_eq!(val(&a, "-vf"), Some("scale_vt=w=1920:h=1080"));
        assert_eq!(val(&a, "-c:v"), Some("hevc_videotoolbox"));
        assert_eq!(val(&a, "-b:v"), Some("2548k"));
        assert_eq!(val(&a, "-maxrate"), Some("3822k"));
        assert_eq!(val(&a, "-bufsize"), Some("5096k"));
        assert_eq!(val(&a, "-tag:v"), Some("hvc1"));
    }

    #[test]
    fn hdr_to_h264_on_videotoolbox_converts_to_bt709() {
        let i = info(3840, 2160, 0, true);
        let a = build_args(&job(&i, Codec::H264, EncoderKind::VideoToolbox));
        assert_eq!(
            val(&a, "-vf"),
            Some("scale_vt=w=1920:h=1080:color_matrix=bt709:color_primaries=bt709:color_transfer=bt709")
        );
    }

    #[test]
    fn hdr_kept_as_10_bit_for_hevc() {
        let i = info(3840, 2160, 0, true);
        let a = build_args(&job(&i, Codec::Hevc, EncoderKind::VideoToolbox));
        assert_eq!(val(&a, "-vf"), Some("scale_vt=w=1920:h=1080"));
        assert_eq!(val(&a, "-profile:v"), Some("main10"));
    }

    #[test]
    fn software_hdr_tone_maps_only_when_zscale_exists() {
        let i = info(3840, 2160, 0, true);
        let mut j = job(&i, Codec::H264, EncoderKind::Software);
        assert!(!val(&build_args(&j), "-vf").unwrap().contains("tonemap"));
        j.caps.zscale = true;
        assert!(val(&build_args(&j), "-vf").unwrap().contains("tonemap=hable"));
    }

    #[test]
    fn rotated_source_scales_coded_frame_and_keeps_rotation_metadata() {
        // Coded 3840x2160 shown as portrait 2160x3840; output 1080x1920 display.
        let i = info(2160, 3840, 90, false);
        let mut j = job(&i, Codec::H264, EncoderKind::Software);
        j.width = 1080;
        j.height = 1920;
        let a = build_args(&j);
        assert!(a.iter().any(|x| x == "-noautorotate"));
        assert_eq!(val(&a, "-vf"), Some("scale=1920:1080:flags=bicubic,format=yuv420p"));
    }

    #[test]
    fn export_keeps_audio_metadata_and_faststart_and_never_overwrites() {
        let i = info(1920, 1080, 0, false);
        let a = build_args(&job(&i, Codec::H264, EncoderKind::Software));
        assert_eq!(val(&a, "-map_metadata"), Some("0"));
        assert_eq!(val(&a, "-movflags"), Some("+faststart"));
        assert_eq!(val(&a, "-c:a"), Some("aac"));
        assert_eq!(val(&a, "-b:a"), Some("128k"));
        assert!(a.windows(2).any(|w| w[0] == "-map" && w[1] == "0:a:0?"));
        assert!(a.iter().any(|x| x == "-n"));
        assert_eq!(a.last().map(String::as_str), Some("/out/a_1080p.mp4"));
        assert_eq!(val(&a, "-progress"), Some("pipe:1"));
    }

    #[test]
    fn output_container_is_always_forced_to_mp4() {
        let i = info(1920, 1080, 0, false);
        let mut j = job(&i, Codec::H264, EncoderKind::Software);
        j.output = Path::new("/out/clip.mov");
        let a = build_args(&j);
        let n = a.len();
        assert_eq!(&a[n - 3..], ["-f", "mp4", "/out/clip.mov"]);
        j.range = Some((1.0, 2.0));
        j.audio_kbps = None;
        let a = build_args(&j);
        let n = a.len();
        assert_eq!(&a[n - 3..], ["-f", "mp4", "/out/clip.mov"]);
    }

    #[test]
    fn sample_encode_seeks_before_input_and_drops_audio() {
        let i = info(1920, 1080, 0, false);
        let mut j = job(&i, Codec::H264, EncoderKind::Software);
        j.range = Some((12.5, 2.0));
        j.audio_kbps = None;
        let a = build_args(&j);
        let ss = a.iter().position(|x| x == "-ss").unwrap();
        let input = a.iter().position(|x| x == "-i").unwrap();
        assert!(ss < input);
        assert_eq!(val(&a, "-ss"), Some("12.5"));
        assert_eq!(val(&a, "-t"), Some("2"));
        assert!(a.iter().any(|x| x == "-an"));
        assert!(a.iter().any(|x| x == "-y"), "samples go to temp files and may overwrite");
    }

    #[test]
    fn background_caps_software_threads() {
        let i = info(1920, 1080, 0, false);
        let mut j = job(&i, Codec::H264, EncoderKind::Software);
        j.threads = Some(4);
        assert_eq!(val(&build_args(&j), "-threads"), Some("4"));
    }

    #[test]
    fn windows_encoders_use_their_own_names_and_quality_flags() {
        let i = info(1920, 1080, 0, false);
        let a = build_args(&job(&i, Codec::Hevc, EncoderKind::Nvenc));
        assert_eq!(val(&a, "-c:v"), Some("hevc_nvenc"));
        assert_eq!(val(&a, "-hwaccel"), Some("cuda"));
        assert!(val(&a, "-cq").is_some());
        let a = build_args(&job(&i, Codec::H264, EncoderKind::Qsv));
        assert_eq!(val(&a, "-c:v"), Some("h264_qsv"));
        assert!(val(&a, "-global_quality").is_some());
        let a = build_args(&job(&i, Codec::H264, EncoderKind::Amf));
        assert_eq!(val(&a, "-c:v"), Some("h264_amf"));
    }

    #[test]
    fn same_size_output_skips_scaling() {
        let i = info(1920, 1080, 0, false);
        let a = build_args(&job(&i, Codec::H264, EncoderKind::Software));
        assert_eq!(val(&a, "-vf"), Some("format=yuv420p"));
    }
}

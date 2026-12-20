//! Turning `ffprobe -print_format json -show_format -show_streams` output into `VideoInfo`.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;

pub const SUPPORTED_EXTENSIONS: [&str; 6] = ["mp4", "mov", "m4v", "mkv", "webm", "avi"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VideoInfo {
    /// Display dimensions, after applying rotation.
    pub width: u32,
    pub height: u32,
    /// Clockwise display rotation in degrees: 0, 90, 180 or 270.
    pub rotation: u32,
    pub fps: f64,
    pub duration_s: f64,
    pub size_bytes: u64,
    pub has_audio: bool,
    pub hdr: bool,
    pub video_codec: String,
    pub creation_time: Option<String>,
}

pub fn is_supported_path(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .map(|e| SUPPORTED_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

fn parse_rate(s: Option<&str>) -> Option<f64> {
    let s = s?;
    let (n, d) = s.split_once('/').unwrap_or((s, "1"));
    let (n, d): (f64, f64) = (n.parse().ok()?, d.parse().ok()?);
    (d > 0.0 && n > 0.0).then(|| n / d)
}

fn num(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str()?.parse().ok())
}

pub fn parse_ffprobe(json: &str) -> Result<VideoInfo, String> {
    let root: Value = serde_json::from_str(json).map_err(|e| format!("Unreadable probe output: {e}"))?;
    let streams = root["streams"].as_array().cloned().unwrap_or_default();
    let video = streams
        .iter()
        .find(|s| s["codec_type"] == "video" && s["disposition"]["attached_pic"] != 1)
        .ok_or("No video stream found")?;
    let format = &root["format"];

    let coded_w = video["width"].as_u64().ok_or("Video has no width")? as u32;
    let coded_h = video["height"].as_u64().ok_or("Video has no height")? as u32;

    let raw_rotation = video["side_data_list"]
        .as_array()
        .and_then(|l| l.iter().find_map(|d| num(&d["rotation"])))
        .or_else(|| num(&video["tags"]["rotate"]).map(|r| -r))
        .unwrap_or(0.0);
    // Display matrix rotation is counter-clockwise; store clockwise degrees.
    let rotation = ((-raw_rotation).round() as i64).rem_euclid(360) as u32;
    let (width, height) = if rotation % 180 == 90 { (coded_h, coded_w) } else { (coded_w, coded_h) };

    let fps = parse_rate(video["avg_frame_rate"].as_str())
        .or_else(|| parse_rate(video["r_frame_rate"].as_str()))
        .unwrap_or(30.0);

    let duration_s = num(&format["duration"])
        .or_else(|| num(&video["duration"]))
        .filter(|d| *d > 0.0)
        .ok_or("Video has no duration")?;

    let transfer = video["color_transfer"].as_str().unwrap_or("");
    let creation_time = format["tags"]["creation_time"]
        .as_str()
        .or_else(|| video["tags"]["creation_time"].as_str())
        .map(String::from);

    Ok(VideoInfo {
        width,
        height,
        rotation,
        fps,
        duration_s,
        size_bytes: num(&format["size"]).unwrap_or(0.0) as u64,
        has_audio: streams.iter().any(|s| s["codec_type"] == "audio"),
        hdr: matches!(transfer, "smpte2084" | "arib-std-b67"),
        video_codec: video["codec_name"].as_str().unwrap_or("").to_string(),
        creation_time,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const IPHONE_PORTRAIT_HDR: &str = r#"{
      "streams": [
        { "index": 0, "codec_type": "video", "codec_name": "hevc",
          "width": 3840, "height": 2160,
          "r_frame_rate": "60/1", "avg_frame_rate": "30000/1001",
          "color_transfer": "arib-std-b67",
          "side_data_list": [ { "side_data_type": "Display Matrix", "rotation": -90 } ] },
        { "index": 1, "codec_type": "audio", "codec_name": "aac", "channels": 2 }
      ],
      "format": { "duration": "74.120000", "size": "723517440",
                  "tags": { "creation_time": "2025-11-02T10:20:30.000000Z" } }
    }"#;

    const SDR_NO_AUDIO: &str = r#"{
      "streams": [
        { "index": 0, "codec_type": "video", "codec_name": "h264",
          "width": 1920, "height": 1080,
          "r_frame_rate": "25/1", "avg_frame_rate": "25/1" }
      ],
      "format": { "duration": "10.0", "size": "5000000" }
    }"#;

    #[test]
    fn rotated_video_reports_display_dimensions() {
        let v = parse_ffprobe(IPHONE_PORTRAIT_HDR).unwrap();
        assert_eq!((v.width, v.height), (2160, 3840));
        assert_eq!(v.rotation, 90);
    }

    #[test]
    fn reads_duration_size_fps_and_creation_time() {
        let v = parse_ffprobe(IPHONE_PORTRAIT_HDR).unwrap();
        assert!((v.duration_s - 74.12).abs() < 1e-6);
        assert_eq!(v.size_bytes, 723_517_440);
        assert!((v.fps - 29.97).abs() < 0.01, "avg_frame_rate wins: {}", v.fps);
        assert_eq!(v.creation_time.as_deref(), Some("2025-11-02T10:20:30.000000Z"));
    }

    #[test]
    fn detects_hdr_and_audio() {
        let v = parse_ffprobe(IPHONE_PORTRAIT_HDR).unwrap();
        assert!(v.hdr);
        assert!(v.has_audio);
        let s = parse_ffprobe(SDR_NO_AUDIO).unwrap();
        assert!(!s.hdr);
        assert!(!s.has_audio);
        assert_eq!(s.rotation, 0);
        assert_eq!((s.width, s.height), (1920, 1080));
    }

    #[test]
    fn file_without_video_stream_is_an_error() {
        let json = r#"{ "streams": [ { "codec_type": "audio" } ], "format": { "duration": "3" } }"#;
        assert!(parse_ffprobe(json).is_err());
    }

    #[test]
    fn falls_back_to_r_frame_rate_when_avg_is_zero() {
        let json = r#"{ "streams": [ { "codec_type": "video", "width": 640, "height": 480,
            "r_frame_rate": "24/1", "avg_frame_rate": "0/0" } ],
            "format": { "duration": "1", "size": "10" } }"#;
        assert_eq!(parse_ffprobe(json).unwrap().fps, 24.0);
    }

    #[test]
    fn supported_extensions_are_case_insensitive() {
        for ok in ["a.mp4", "b.MOV", "c.m4v", "d.mkv", "e.WebM", "f.avi"] {
            assert!(is_supported_path(std::path::Path::new(ok)), "{ok}");
        }
        for bad in ["a.txt", "b.mp3", "noext", "c.mp4.part"] {
            assert!(!is_supported_path(std::path::Path::new(bad)), "{bad}");
        }
    }
}

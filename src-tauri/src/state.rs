use engine::ffargs::{Caps, EncoderKind};
use engine::probe::VideoInfo;
use engine::runner::{CancelToken, Tools};
use engine::sizing::{Codec, Res};
use serde::{Deserialize, Serialize, Serializer};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicU64;
use std::sync::{Mutex, OnceLock};

/// Encoders and filter capabilities found by `init`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Detected {
    pub encoders: Vec<(EncoderKind, Codec)>,
    pub caps: Caps,
}

/// One video in the current list.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileItem {
    pub id: String,
    pub path: PathBuf,
    pub name: String,
    pub size_bytes: u64,
    #[serde(serialize_with = "info_camel")]
    pub info: VideoInfo,
    /// `data:image/jpeg;base64,...`, or empty if no frame could be grabbed.
    pub thumb: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct InfoDto<'a> {
    width: u32,
    height: u32,
    rotation: u32,
    fps: f64,
    duration_s: f64,
    size_bytes: u64,
    has_audio: bool,
    hdr: bool,
    video_codec: &'a str,
    creation_time: Option<&'a str>,
}

fn info_camel<S: Serializer>(i: &VideoInfo, s: S) -> Result<S::Ok, S::Error> {
    InfoDto {
        width: i.width,
        height: i.height,
        rotation: i.rotation,
        fps: i.fps,
        duration_s: i.duration_s,
        size_bytes: i.size_bytes,
        has_audio: i.has_audio,
        hdr: i.hdr,
        video_codec: &i.video_codec,
        creation_time: i.creation_time.as_deref(),
    }
    .serialize(s)
}

#[derive(Default)]
pub struct AppState {
    /// `None` when ffmpeg/ffprobe could not be found.
    pub tools: Option<Tools>,
    pub detected: OnceLock<Detected>,
    pub files: Mutex<Vec<FileItem>>,
    pub next_id: AtomicU64,
    pub export: Mutex<Option<CancelToken>>,
    pub refine: Mutex<Option<CancelToken>>,
    pub refine_cache: Mutex<HashMap<(PathBuf, Res, Codec), u64>>,
}

impl AppState {
    pub fn new(tools: Option<Tools>) -> Self {
        AppState { tools, ..Default::default() }
    }
}

// ---- encoder cache ($APPDATA/encoders.json) ----

#[derive(Serialize, Deserialize)]
struct CacheFile {
    key: String,
    detected: Detected,
}

pub fn encoder_cache_key(ffmpeg: &Path, os: &str, os_version: &str) -> String {
    format!("{}|{os}|{os_version}", ffmpeg.display())
}

/// The cached detection result, if the file parses and was written for `key`.
pub fn read_encoder_cache(text: &str, key: &str) -> Option<Detected> {
    let c: CacheFile = serde_json::from_str(text).ok()?;
    (c.key == key).then_some(c.detected)
}

pub fn write_encoder_cache(key: &str, detected: &Detected) -> String {
    serde_json::to_string_pretty(&CacheFile { key: key.to_string(), detected: detected.clone() })
        .unwrap_or_default()
}

pub fn os_version() -> String {
    if cfg!(target_os = "macos") {
        std::process::Command::new("sw_vers")
            .arg("-productVersion")
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default()
    } else {
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encoder_cache_round_trips_and_rejects_other_keys() {
        let key = encoder_cache_key(Path::new("/opt/homebrew/bin/ffmpeg"), "macos", "15.2");
        assert_eq!(key, "/opt/homebrew/bin/ffmpeg|macos|15.2");
        let d = Detected {
            encoders: vec![(EncoderKind::VideoToolbox, Codec::H264), (EncoderKind::Software, Codec::Hevc)],
            caps: Caps { zscale: true },
        };
        let text = write_encoder_cache(&key, &d);
        assert_eq!(read_encoder_cache(&text, &key), Some(d));
        let other = encoder_cache_key(Path::new("/opt/homebrew/bin/ffmpeg"), "macos", "15.3");
        assert_eq!(read_encoder_cache(&text, &other), None);
        assert_eq!(read_encoder_cache("not json", &key), None);
    }

    #[test]
    fn file_item_info_is_camel_case() {
        let item = FileItem {
            id: "1".into(),
            path: "/a.mp4".into(),
            name: "a.mp4".into(),
            size_bytes: 5,
            info: VideoInfo {
                width: 1920, height: 1080, rotation: 0, fps: 30.0, duration_s: 2.0, size_bytes: 5,
                has_audio: true, hdr: false, video_codec: "h264".into(), creation_time: None,
            },
            thumb: String::new(),
        };
        let v = serde_json::to_value(&item).unwrap();
        assert_eq!(v["sizeBytes"], 5);
        assert_eq!(v["info"]["durationS"], 2.0);
        assert_eq!(v["info"]["hasAudio"], true);
        assert_eq!(v["info"]["videoCodec"], "h264");
    }
}

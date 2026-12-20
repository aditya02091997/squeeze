//! Output file names (PRD R7) and clash avoidance.

use crate::sizing::Codec;
pub use crate::sizing::Choice;
use std::path::{Path, PathBuf};

fn format_mb(mb: f64) -> String {
    if (mb - mb.round()).abs() < 1e-9 { format!("{}", mb.round() as i64) } else { format!("{mb}") }
}

pub fn output_name(src: &Path, choice: &Choice, codec: Codec) -> String {
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("video");
    let tag = match choice {
        Choice::Resolution(r) => r.label().to_ascii_lowercase(),
        Choice::TargetMb(mb) => format!("{}MB", format_mb(*mb)),
    };
    let codec_tag = if codec == Codec::Hevc { "_hevc" } else { "" };
    format!("{stem}_{tag}{codec_tag}.mp4")
}

/// The first of `name.mp4`, `name (2).mp4`, ... that exists neither on disk nor in `taken`.
pub fn unique_path_avoiding(want: &Path, taken: &[PathBuf]) -> PathBuf {
    let free = |p: &Path| !p.exists() && !taken.iter().any(|t| t == p);
    if free(want) {
        return want.to_path_buf();
    }
    let dir = want.parent().unwrap_or(Path::new(""));
    let stem = want.file_stem().and_then(|s| s.to_str()).unwrap_or("video");
    let ext = want.extension().and_then(|s| s.to_str()).unwrap_or("mp4");
    (2..)
        .map(|n| dir.join(format!("{stem} ({n}).{ext}")))
        .find(|p| free(p))
        .unwrap()
}

pub fn unique_path(want: &Path) -> PathBuf {
    unique_path_avoiding(want, &[])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sizing::{Codec, Res};
    use std::path::{Path, PathBuf};

    #[test]
    fn resolution_and_target_suffixes() {
        let src = Path::new("/v/Interview take 3.MOV");
        assert_eq!(output_name(src, &Choice::Resolution(Res::P720), Codec::H264), "Interview take 3_720p.mp4");
        assert_eq!(output_name(src, &Choice::TargetMb(20.0), Codec::H264), "Interview take 3_20MB.mp4");
        assert_eq!(output_name(src, &Choice::TargetMb(7.5), Codec::H264), "Interview take 3_7.5MB.mp4");
        assert_eq!(output_name(src, &Choice::Resolution(Res::Original), Codec::H264), "Interview take 3_original.mp4");
    }

    #[test]
    fn hevc_outputs_carry_a_suffix() {
        let src = Path::new("clip.mp4");
        assert_eq!(output_name(src, &Choice::Resolution(Res::P1080), Codec::Hevc), "clip_1080p_hevc.mp4");
    }

    #[test]
    fn clashing_names_get_a_counter() {
        let dir = std::env::temp_dir().join(format!("squeeze-naming-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let want: PathBuf = dir.join("a_720p.mp4");
        assert_eq!(unique_path(&want), want);
        std::fs::write(&want, b"x").unwrap();
        assert_eq!(unique_path(&want), dir.join("a_720p (2).mp4"));
        std::fs::write(dir.join("a_720p (2).mp4"), b"x").unwrap();
        assert_eq!(unique_path(&want), dir.join("a_720p (3).mp4"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn unique_path_also_avoids_reserved_names() {
        // Two batch items with the same stem must not get the same output.
        let dir = std::env::temp_dir();
        let want = dir.join("squeeze-reserved-test_720p.mp4");
        let taken = vec![want.clone()];
        assert_eq!(unique_path_avoiding(&want, &taken), dir.join("squeeze-reserved-test_720p (2).mp4"));
    }
}

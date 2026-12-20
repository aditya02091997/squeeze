//! Intake: turns dropped/picked paths into a flat list of supported videos,
//! plus the rejections to show inline.

use std::collections::HashSet;
use std::path::PathBuf;

use crate::probe;

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Rejected {
    pub name: String,
    pub reason: String,
}

fn file_name(p: &std::path::Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| p.to_string_lossy().into_owned())
}

fn is_hidden(p: &std::path::Path) -> bool {
    p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))
}

/// Expands dropped paths: files are kept if supported, folders contribute their
/// direct children (non-recursive, sorted by name). Hidden entries and duplicates
/// are skipped silently. Unsupported or missing paths given directly are rejected;
/// unsupported files inside a folder are skipped silently.
pub fn expand_paths(paths: &[PathBuf]) -> (Vec<PathBuf>, Vec<Rejected>) {
    let mut ok = Vec::new();
    let mut rejected = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();

    for path in paths {
        if is_hidden(path) {
            continue;
        }
        if path.is_dir() {
            let mut children: Vec<PathBuf> = std::fs::read_dir(path)
                .map(|rd| rd.filter_map(|e| e.ok()).map(|e| e.path()).collect())
                .unwrap_or_default();
            children.sort_by_key(|c| file_name(c));
            for c in children {
                if c.is_file() && !is_hidden(&c) && probe::is_supported_path(&c) && seen.insert(c.clone()) {
                    ok.push(c);
                }
            }
        } else if path.is_file() {
            if !probe::is_supported_path(path) {
                rejected.push(Rejected { name: file_name(path), reason: "Not a supported video".into() });
            } else if seen.insert(path.clone()) {
                ok.push(path.clone());
            }
        } else {
            rejected.push(Rejected { name: file_name(path), reason: "File not found".into() });
        }
    }
    (ok, rejected)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct Tmp(PathBuf);
    impl Tmp {
        fn new(tag: &str) -> Self {
            let p = std::env::temp_dir().join(format!("squeeze_intake_{tag}_{}", std::process::id()));
            let _ = fs::remove_dir_all(&p);
            fs::create_dir_all(&p).unwrap();
            Tmp(p)
        }
        fn file(&self, rel: &str) -> PathBuf {
            let p = self.0.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, b"x").unwrap();
            p
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn folder_adds_direct_children_only() {
        let t = Tmp::new("direct");
        let a = t.file("a.mp4");
        t.file("sub/nested.mp4");
        let (ok, rej) = expand_paths(&[t.0.clone()]);
        assert_eq!(ok, vec![a]);
        assert!(rej.is_empty());
    }

    #[test]
    fn unsupported_files_rejected_with_message() {
        let t = Tmp::new("unsup");
        let f = t.file("notes.txt");
        let (ok, rej) = expand_paths(&[f]);
        assert!(ok.is_empty());
        assert_eq!(
            rej,
            vec![Rejected { name: "notes.txt".into(), reason: "Not a supported video".into() }]
        );
        let (ok, rej) = expand_paths(&[t.0.join("missing.mp4")]);
        assert!(ok.is_empty());
        assert_eq!(rej[0].name, "missing.mp4");
        assert_eq!(rej[0].reason, "File not found");
    }

    #[test]
    fn hidden_and_duplicate_paths_skipped() {
        let t = Tmp::new("hidden");
        let a = t.file("a.mov");
        t.file(".DS_Store");
        t.file(".hidden.mp4");
        let (ok, rej) = expand_paths(&[a.clone(), a.clone(), t.0.clone()]);
        assert_eq!(ok, vec![a]);
        assert!(rej.is_empty());
    }

    #[test]
    fn folder_children_sorted_by_name() {
        let t = Tmp::new("sorted");
        let c = t.file("c.mp4");
        let a = t.file("a.mkv");
        let b = t.file("b.webm");
        let (ok, _) = expand_paths(&[t.0.clone()]);
        assert_eq!(ok, vec![a, b, c]);
    }
}

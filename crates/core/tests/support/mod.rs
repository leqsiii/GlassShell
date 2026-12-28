//! Helpers for the tests that read the sources of the workspace.

use std::path::{Path, PathBuf};

pub fn repo() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    root.canonicalize()
        .unwrap_or_else(|e| panic!("{}: {e}", root.display()))
}

pub fn read(path: &Path) -> String {
    std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
        .replace("\r\n", "\n")
}

pub fn rust_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let entries = std::fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.extend(rust_files(&path));
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
    out
}

/// The part of a source file above its `#[cfg(test)] mod`.
pub fn without_tests(src: &str) -> &str {
    src.match_indices("#[cfg(test)]")
        .find(|(at, open)| {
            let item = src[at + open.len()..].trim_start();
            ["mod ", "pub(crate) mod ", "pub mod "]
                .iter()
                .any(|p| item.starts_with(p))
        })
        .map_or(src, |(at, _)| &src[..at])
}

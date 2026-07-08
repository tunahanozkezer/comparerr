//! Direct comparison of two arbitrary files (no git required).

use crate::model::{DiffLine, FileDiff, FileStatus, Hunk, LineKind};
use anyhow::{Context, Result};
use similar::{ChangeTag, TextDiff};
use std::fs;
use std::path::Path;

const CONTEXT_LINES: usize = 3;

/// Diff two files on disk. Returns the structured diff plus a plain unified
/// diff string used when stdout is not a terminal.
pub fn diff_files(old_path: &Path, new_path: &Path) -> Result<(FileDiff, String)> {
    let old_bytes = fs::read(old_path)
        .with_context(|| format!("cannot read {}", old_path.display()))?;
    let new_bytes = fs::read(new_path)
        .with_context(|| format!("cannot read {}", new_path.display()))?;

    let old_name = old_path.display().to_string();
    let new_name = new_path.display().to_string();
    let mut file = FileDiff::new(old_name.clone(), new_name.clone());

    if is_binary(&old_bytes) || is_binary(&new_bytes) {
        file.is_binary = old_bytes != new_bytes;
        let raw = if file.is_binary {
            format!("Binary files {old_name} and {new_name} differ\n")
        } else {
            String::new()
        };
        return Ok((file, raw));
    }

    let old_text = String::from_utf8_lossy(&old_bytes).into_owned();
    let new_text = String::from_utf8_lossy(&new_bytes).into_owned();
    let diff = TextDiff::from_lines(&old_text, &new_text);

    for group in diff.grouped_ops(CONTEXT_LINES) {
        let mut lines = Vec::new();
        for op in &group {
            for change in diff.iter_changes(op) {
                let text = change
                    .value()
                    .trim_end_matches('\n')
                    .trim_end_matches('\r')
                    .to_string();
                let (kind, old_no, new_no) = match change.tag() {
                    ChangeTag::Equal => (
                        LineKind::Context,
                        change.old_index().map(|i| i as u32 + 1),
                        change.new_index().map(|i| i as u32 + 1),
                    ),
                    ChangeTag::Delete => (
                        LineKind::Removed,
                        change.old_index().map(|i| i as u32 + 1),
                        None,
                    ),
                    ChangeTag::Insert => (
                        LineKind::Added,
                        None,
                        change.new_index().map(|i| i as u32 + 1),
                    ),
                };
                lines.push(DiffLine { kind, old_no, new_no, text });
            }
        }

        let first = group.first().expect("grouped_ops yields non-empty groups");
        let last = group.last().expect("grouped_ops yields non-empty groups");
        let old_range = first.old_range().start..last.old_range().end;
        let new_range = first.new_range().start..last.new_range().end;
        file.hunks.push(Hunk {
            old_start: old_range.start as u32 + 1,
            old_count: old_range.len() as u32,
            new_start: new_range.start as u32 + 1,
            new_count: new_range.len() as u32,
            context: String::new(),
            lines,
        });
    }

    if file.hunks.is_empty() {
        file.status = FileStatus::Modified; // identical; caller reports it
    }

    let raw = diff
        .unified_diff()
        .context_radius(CONTEXT_LINES)
        .header(&old_name, &new_name)
        .to_string();
    Ok((file, raw))
}

fn is_binary(bytes: &[u8]) -> bool {
    bytes[..bytes.len().min(8192)].contains(&0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn tmp(name: &str, content: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join("comparerr-tests");
        fs::create_dir_all(&dir).unwrap();
        let p = dir.join(name);
        let mut f = fs::File::create(&p).unwrap();
        f.write_all(content.as_bytes()).unwrap();
        p
    }

    #[test]
    fn diffs_two_files() {
        let a = tmp("a.txt", "one\ntwo\nthree\n");
        let b = tmp("b.txt", "one\n2\nthree\nfour\n");
        let (fd, raw) = diff_files(&a, &b).unwrap();
        assert_eq!(fd.hunks.len(), 1);
        assert_eq!(fd.stats(), (2, 1));
        assert!(raw.contains("-two"));
        assert!(raw.contains("+2"));
        assert!(raw.contains("+four"));
    }

    #[test]
    fn identical_files_have_no_hunks() {
        let a = tmp("same1.txt", "x\n");
        let b = tmp("same2.txt", "x\n");
        let (fd, raw) = diff_files(&a, &b).unwrap();
        assert!(fd.hunks.is_empty());
        assert!(raw.is_empty());
    }
}

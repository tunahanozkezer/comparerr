//! Parser for `git diff` unified patch output.

use crate::model::{DiffLine, FileDiff, FileStatus, Hunk, LineKind};

/// Parse a full `git diff` patch into per-file diffs.
///
/// Returns an empty vec when the input is not patch-formatted (e.g. `--stat`
/// output), letting the caller fall back to raw passthrough.
pub fn parse_patch(input: &str) -> Vec<FileDiff> {
    let mut files: Vec<FileDiff> = Vec::new();
    // Remaining content lines expected in the currently open hunk.
    let mut old_left: u32 = 0;
    let mut new_left: u32 = 0;
    // Running line numbers within the current hunk.
    let mut cur_old: u32 = 0;
    let mut cur_new: u32 = 0;

    for raw in input.lines() {
        let line = raw.strip_suffix('\r').unwrap_or(raw);

        if old_left > 0 || new_left > 0 {
            let hunk = files
                .last_mut()
                .and_then(|f| f.hunks.last_mut())
                .expect("open hunk implies open file");
            if let Some(rest) = line.strip_prefix('+') {
                hunk.lines.push(DiffLine {
                    kind: LineKind::Added,
                    old_no: None,
                    new_no: Some(cur_new),
                    text: rest.to_string(),
                });
                cur_new += 1;
                new_left = new_left.saturating_sub(1);
            } else if let Some(rest) = line.strip_prefix('-') {
                hunk.lines.push(DiffLine {
                    kind: LineKind::Removed,
                    old_no: Some(cur_old),
                    new_no: None,
                    text: rest.to_string(),
                });
                cur_old += 1;
                old_left = old_left.saturating_sub(1);
            } else if line.starts_with('\\') {
                // "\ No newline at end of file" — annotation, not content.
            } else {
                // Context line: normally prefixed with a space, but tolerate
                // fully empty lines some tools emit for blank context.
                let rest = line.strip_prefix(' ').unwrap_or(line);
                hunk.lines.push(DiffLine {
                    kind: LineKind::Context,
                    old_no: Some(cur_old),
                    new_no: Some(cur_new),
                    text: rest.to_string(),
                });
                cur_old += 1;
                cur_new += 1;
                old_left = old_left.saturating_sub(1);
                new_left = new_left.saturating_sub(1);
            }
            continue;
        }

        if let Some(rest) = line.strip_prefix("diff --git ") {
            let (old, new) = split_git_paths(rest);
            files.push(FileDiff::new(old, new));
            continue;
        }

        let Some(file) = files.last_mut() else {
            continue;
        };

        if let Some(hunk) = parse_hunk_header(line) {
            old_left = hunk.old_count;
            new_left = hunk.new_count;
            cur_old = hunk.old_start;
            cur_new = hunk.new_start;
            file.hunks.push(hunk);
        } else if let Some(rest) = line.strip_prefix("--- ") {
            if rest == "/dev/null" {
                if file.status == FileStatus::Modified {
                    file.status = FileStatus::Added;
                }
            } else if let Some(p) = strip_marker_path(rest, "a/") {
                file.old_path = p;
            }
        } else if let Some(rest) = line.strip_prefix("+++ ") {
            if rest == "/dev/null" {
                if file.status == FileStatus::Modified {
                    file.status = FileStatus::Deleted;
                }
            } else if let Some(p) = strip_marker_path(rest, "b/") {
                file.new_path = p;
            }
        } else if let Some(rest) = line.strip_prefix("rename from ") {
            file.status = FileStatus::Renamed;
            file.old_path = unquote(rest);
        } else if let Some(rest) = line.strip_prefix("rename to ") {
            file.status = FileStatus::Renamed;
            file.new_path = unquote(rest);
        } else if let Some(rest) = line.strip_prefix("copy from ") {
            file.status = FileStatus::Copied;
            file.old_path = unquote(rest);
        } else if let Some(rest) = line.strip_prefix("copy to ") {
            file.status = FileStatus::Copied;
            file.new_path = unquote(rest);
        } else if line.starts_with("new file mode") {
            file.status = FileStatus::Added;
        } else if line.starts_with("deleted file mode") {
            file.status = FileStatus::Deleted;
        } else if line.starts_with("old mode ") || line.starts_with("new mode ") {
            file.meta.push(line.to_string());
        } else if line.starts_with("Binary files ") || line == "GIT binary patch" {
            file.is_binary = true;
        }
        // "index ...", "similarity index ...", "\ No newline..." etc. are skipped.
    }

    files
}

/// Parse `@@ -12,7 +12,8 @@ optional context` into a Hunk.
fn parse_hunk_header(line: &str) -> Option<Hunk> {
    let rest = line.strip_prefix("@@ -")?;
    let (old, rest) = rest.split_once(" +")?;
    let (new, tail) = rest.split_once(" @@")?;
    let (old_start, old_count) = parse_range(old)?;
    let (new_start, new_count) = parse_range(new)?;
    let context = tail.strip_prefix(' ').unwrap_or(tail).to_string();
    Some(Hunk {
        old_start,
        old_count,
        new_start,
        new_count,
        context,
        lines: Vec::new(),
    })
}

fn parse_range(s: &str) -> Option<(u32, u32)> {
    match s.split_once(',') {
        Some((a, b)) => Some((a.parse().ok()?, b.parse().ok()?)),
        None => Some((s.parse().ok()?, 1)),
    }
}

/// Split the `a/old b/new` tail of a `diff --git` line into the two paths.
/// Best effort — the `---`/`+++`/`rename` lines that follow refine the result.
fn split_git_paths(rest: &str) -> (String, String) {
    // Quoted form: diff --git "a/we ird" "b/we ird"
    if rest.starts_with('"') {
        if let Some(mid) = rest.find("\" \"") {
            let old = unquote(&rest[..mid + 1]);
            let new = unquote(&rest[mid + 2..]);
            return (
                old.strip_prefix("a/").unwrap_or(&old).to_string(),
                new.strip_prefix("b/").unwrap_or(&new).to_string(),
            );
        }
    }
    // Unquoted: split at the last " b/" so "a b/c b/a b/c" still works
    // for equal paths; refined later by the ---/+++ marker lines anyway.
    if let Some(idx) = rest.rfind(" b/") {
        let old = rest[..idx].strip_prefix("a/").unwrap_or(&rest[..idx]);
        let new = &rest[idx + 3..];
        return (old.to_string(), new.to_string());
    }
    (rest.to_string(), rest.to_string())
}

/// Path from a `--- a/path` / `+++ b/path` marker, minus prefix, quotes and
/// the trailing tab git appends for paths containing spaces.
fn strip_marker_path(rest: &str, prefix: &str) -> Option<String> {
    let rest = rest.trim_end_matches('\t');
    let unquoted = unquote(rest);
    Some(
        unquoted
            .strip_prefix(prefix)
            .unwrap_or(&unquoted)
            .to_string(),
    )
}

/// Undo git's C-style path quoting ("fo\to\303\251" style).
fn unquote(s: &str) -> String {
    let inner = match s.strip_prefix('"').and_then(|t| t.strip_suffix('"')) {
        Some(inner) => inner,
        None => return s.to_string(),
    };
    let mut out = Vec::<u8>::new();
    let mut bytes = inner.bytes().peekable();
    while let Some(b) = bytes.next() {
        if b != b'\\' {
            out.push(b);
            continue;
        }
        match bytes.next() {
            Some(b'n') => out.push(b'\n'),
            Some(b't') => out.push(b'\t'),
            Some(b'r') => out.push(b'\r'),
            Some(b'\\') => out.push(b'\\'),
            Some(b'"') => out.push(b'"'),
            Some(d @ b'0'..=b'7') => {
                // Up to three octal digits.
                let mut val = (d - b'0') as u32;
                for _ in 0..2 {
                    match bytes.peek() {
                        Some(&n @ b'0'..=b'7') => {
                            val = val * 8 + (n - b'0') as u32;
                            bytes.next();
                        }
                        _ => break,
                    }
                }
                out.push(val as u8);
            }
            Some(other) => {
                out.push(b'\\');
                out.push(other);
            }
            None => out.push(b'\\'),
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIMPLE: &str = "\
diff --git a/src/lib.rs b/src/lib.rs
index 1234567..89abcde 100644
--- a/src/lib.rs
+++ b/src/lib.rs
@@ -1,4 +1,5 @@ mod tests
 fn a() {}
-fn b() {}
+fn b2() {}
+fn c() {}
 fn d() {}
 fn e() {}
";

    #[test]
    fn parses_simple_patch() {
        let files = parse_patch(SIMPLE);
        assert_eq!(files.len(), 1);
        let f = &files[0];
        assert_eq!(f.new_path, "src/lib.rs");
        assert_eq!(f.status, FileStatus::Modified);
        assert_eq!(f.hunks.len(), 1);
        let h = &f.hunks[0];
        assert_eq!((h.old_start, h.old_count, h.new_start, h.new_count), (1, 4, 1, 5));
        assert_eq!(h.context, "mod tests");
        assert_eq!(h.lines.len(), 6);
        assert_eq!(f.stats(), (2, 1));
        // Line numbering
        assert_eq!(h.lines[1].old_no, Some(2));
        assert_eq!(h.lines[1].new_no, None);
        assert_eq!(h.lines[2].new_no, Some(2));
        assert_eq!(h.lines[5].old_no, Some(4));
        assert_eq!(h.lines[5].new_no, Some(5));
    }

    #[test]
    fn parses_new_deleted_binary_rename() {
        let patch = "\
diff --git a/new.txt b/new.txt
new file mode 100644
index 0000000..e69de29
--- /dev/null
+++ b/new.txt
@@ -0,0 +1,1 @@
+hello
\\ No newline at end of file
diff --git a/gone.txt b/gone.txt
deleted file mode 100644
index e69de29..0000000
--- a/gone.txt
+++ /dev/null
@@ -1,1 +0,0 @@
-bye
diff --git a/img.png b/img.png
index 1111111..2222222 100644
Binary files a/img.png and b/img.png differ
diff --git a/old name.txt b/new name.txt
similarity index 100%
rename from old name.txt
rename to new name.txt
";
        let files = parse_patch(patch);
        assert_eq!(files.len(), 4);
        assert_eq!(files[0].status, FileStatus::Added);
        assert_eq!(files[0].hunks[0].lines.len(), 1);
        assert_eq!(files[1].status, FileStatus::Deleted);
        assert_eq!(files[1].display_path(), "gone.txt");
        assert!(files[2].is_binary);
        assert_eq!(files[3].status, FileStatus::Renamed);
        assert_eq!(files[3].old_path, "old name.txt");
        assert_eq!(files[3].new_path, "new name.txt");
    }

    #[test]
    fn non_patch_output_yields_no_files() {
        assert!(parse_patch(" src/lib.rs | 3 ++-\n 1 file changed\n").is_empty());
    }

    #[test]
    fn unquotes_escaped_paths() {
        assert_eq!(unquote("\"a/we\\tird\""), "a/we\tird");
        assert_eq!(unquote("\"caf\\303\\251\""), "café");
        assert_eq!(unquote("plain"), "plain");
    }
}

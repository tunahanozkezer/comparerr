//! Converts a FileDiff into flat, renderable rows for either view mode,
//! including intra-line (word-level) change emphasis on paired lines.

use crate::model::{DiffLine, FileDiff, Hunk, LineKind};
use similar::{ChangeTag, TextDiff};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ViewMode {
    Inline,
    SideBySide,
}

impl ViewMode {
    pub fn label(self) -> &'static str {
        match self {
            ViewMode::Inline => "inline",
            ViewMode::SideBySide => "side-by-side",
        }
    }

    pub fn toggled(self) -> Self {
        match self {
            ViewMode::Inline => ViewMode::SideBySide,
            ViewMode::SideBySide => ViewMode::Inline,
        }
    }
}

/// A run of characters within a line; `emph` marks intra-line changes.
#[derive(Clone, Debug)]
pub struct Seg {
    pub text: String,
    pub emph: bool,
}

#[derive(Clone, Debug)]
pub struct Cell {
    pub kind: LineKind,
    pub old_no: Option<u32>,
    pub new_no: Option<u32>,
    pub segs: Vec<Seg>,
}

pub enum Row {
    /// File path (or "old → new") shown at the top of the pane.
    Title(String),
    /// Informational line: mode changes, binary notice, ...
    Meta(String),
    HunkHeader(String),
    /// One unified-view line.
    Line(Cell),
    /// One side-by-side row: old-file cell | new-file cell.
    Pair(Option<Cell>, Option<Cell>),
    Blank,
}

pub fn build_rows(file: &FileDiff, mode: ViewMode) -> Vec<Row> {
    let mut rows = vec![Row::Title(file.title())];
    for m in &file.meta {
        rows.push(Row::Meta(m.clone()));
    }
    if file.is_binary {
        rows.push(Row::Meta("Binary files differ".to_string()));
        return rows;
    }
    if file.hunks.is_empty() {
        rows.push(Row::Meta("(no textual changes)".to_string()));
        return rows;
    }
    for hunk in &file.hunks {
        rows.push(Row::Blank);
        rows.push(Row::HunkHeader(hunk.header()));
        build_hunk(hunk, mode, &mut rows);
    }
    rows
}

fn build_hunk(hunk: &Hunk, mode: ViewMode, rows: &mut Vec<Row>) {
    let mut removed: Vec<&DiffLine> = Vec::new();
    let mut added: Vec<&DiffLine> = Vec::new();

    for line in &hunk.lines {
        match line.kind {
            LineKind::Removed => removed.push(line),
            LineKind::Added => added.push(line),
            LineKind::Context => {
                flush(&mut removed, &mut added, mode, rows);
                let cell = plain_cell(line);
                match mode {
                    ViewMode::Inline => rows.push(Row::Line(cell)),
                    ViewMode::SideBySide => rows.push(Row::Pair(Some(cell.clone()), Some(cell))),
                }
            }
        }
    }
    flush(&mut removed, &mut added, mode, rows);
}

/// Emit a buffered change block, pairing the i-th removed line with the
/// i-th added line so we can highlight what changed within the line.
fn flush(removed: &mut Vec<&DiffLine>, added: &mut Vec<&DiffLine>, mode: ViewMode, rows: &mut Vec<Row>) {
    if removed.is_empty() && added.is_empty() {
        return;
    }
    let pairs = removed.len().min(added.len());
    let mut rem_cells: Vec<Cell> = Vec::with_capacity(removed.len());
    let mut add_cells: Vec<Cell> = Vec::with_capacity(added.len());

    for i in 0..pairs {
        let (old_segs, new_segs) = emphasize(&removed[i].text, &added[i].text);
        rem_cells.push(cell_with(removed[i], old_segs));
        add_cells.push(cell_with(added[i], new_segs));
    }
    rem_cells.extend(removed[pairs..].iter().map(|l| plain_cell(l)));
    add_cells.extend(added[pairs..].iter().map(|l| plain_cell(l)));

    match mode {
        ViewMode::Inline => {
            rows.extend(rem_cells.into_iter().map(Row::Line));
            rows.extend(add_cells.into_iter().map(Row::Line));
        }
        ViewMode::SideBySide => {
            let n = rem_cells.len().max(add_cells.len());
            let mut rem_iter = rem_cells.into_iter();
            let mut add_iter = add_cells.into_iter();
            for _ in 0..n {
                rows.push(Row::Pair(rem_iter.next(), add_iter.next()));
            }
        }
    }
    removed.clear();
    added.clear();
}

fn plain_cell(line: &DiffLine) -> Cell {
    Cell {
        kind: line.kind,
        old_no: line.old_no,
        new_no: line.new_no,
        segs: vec![Seg { text: expand_tabs(&line.text), emph: false }],
    }
}

fn cell_with(line: &DiffLine, segs: Vec<Seg>) -> Cell {
    Cell { kind: line.kind, old_no: line.old_no, new_no: line.new_no, segs }
}

const EMPH_MAX_LEN: usize = 1024;
const EMPH_MIN_RATIO: f32 = 0.4;

/// Character-level diff between a paired removed/added line. Skipped when the
/// lines are too dissimilar (a full-line highlight is just noise) or too long.
fn emphasize(old: &str, new: &str) -> (Vec<Seg>, Vec<Seg>) {
    let old = expand_tabs(old);
    let new = expand_tabs(new);
    let plain = |s: &str| vec![Seg { text: s.to_string(), emph: false }];

    if old.len() > EMPH_MAX_LEN || new.len() > EMPH_MAX_LEN {
        return (plain(&old), plain(&new));
    }
    let diff = TextDiff::from_chars(old.as_str(), new.as_str());
    if diff.ratio() < EMPH_MIN_RATIO {
        return (plain(&old), plain(&new));
    }

    let mut old_segs: Vec<Seg> = Vec::new();
    let mut new_segs: Vec<Seg> = Vec::new();
    for change in diff.iter_all_changes() {
        let v = change.value();
        match change.tag() {
            ChangeTag::Equal => {
                push_seg(&mut old_segs, v, false);
                push_seg(&mut new_segs, v, false);
            }
            ChangeTag::Delete => push_seg(&mut old_segs, v, true),
            ChangeTag::Insert => push_seg(&mut new_segs, v, true),
        }
    }
    (old_segs, new_segs)
}

fn push_seg(segs: &mut Vec<Seg>, text: &str, emph: bool) {
    if let Some(last) = segs.last_mut() {
        if last.emph == emph {
            last.text.push_str(text);
            return;
        }
    }
    segs.push(Seg { text: text.to_string(), emph });
}

/// Expand tabs to 4-column tab stops so gutters and panes stay aligned.
fn expand_tabs(s: &str) -> String {
    if !s.contains('\t') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len() + 8);
    let mut col = 0usize;
    for c in s.chars() {
        if c == '\t' {
            let n = 4 - col % 4;
            out.extend(std::iter::repeat_n(' ', n));
            col += n;
        } else {
            out.push(c);
            col += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse_patch;

    const PATCH: &str = "\
diff --git a/f.txt b/f.txt
index 1111111..2222222 100644
--- a/f.txt
+++ b/f.txt
@@ -1,3 +1,3 @@
 ctx
-hello world
+hello brave world
 ctx2
";

    #[test]
    fn side_by_side_pairs_changed_lines() {
        let files = parse_patch(PATCH);
        let rows = build_rows(&files[0], ViewMode::SideBySide);
        let pair = rows.iter().find_map(|r| match r {
            Row::Pair(Some(l), Some(r)) if l.kind == LineKind::Removed => Some((l, r)),
            _ => None,
        });
        let (l, r) = pair.expect("expected a paired removed/added row");
        assert_eq!(r.kind, LineKind::Added);
        // The inserted word should be emphasized on the added side only.
        assert!(r.segs.iter().any(|s| s.emph && s.text.contains("brave")));
        assert!(!l.segs.iter().any(|s| s.emph && s.text.contains("brave")));
    }

    #[test]
    fn inline_keeps_removed_before_added() {
        let files = parse_patch(PATCH);
        let rows = build_rows(&files[0], ViewMode::Inline);
        let kinds: Vec<_> = rows
            .iter()
            .filter_map(|r| match r {
                Row::Line(c) => Some(c.kind),
                _ => None,
            })
            .collect();
        assert_eq!(
            kinds,
            vec![LineKind::Context, LineKind::Removed, LineKind::Added, LineKind::Context]
        );
    }

    #[test]
    fn tabs_are_expanded() {
        assert_eq!(expand_tabs("a\tb"), "a   b");
        assert_eq!(expand_tabs("\t"), "    ");
    }
}

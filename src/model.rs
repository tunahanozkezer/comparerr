//! Core diff data model shared by the git-patch parser and the two-file differ.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LineKind {
    Context,
    Added,
    Removed,
}

#[derive(Clone, Debug)]
pub struct DiffLine {
    pub kind: LineKind,
    /// 1-based line number in the old file (None for added lines).
    pub old_no: Option<u32>,
    /// 1-based line number in the new file (None for removed lines).
    pub new_no: Option<u32>,
    pub text: String,
}

#[derive(Clone, Debug)]
pub struct Hunk {
    pub old_start: u32,
    pub old_count: u32,
    pub new_start: u32,
    pub new_count: u32,
    /// Trailing function/section context from the `@@ ... @@ ctx` header.
    pub context: String,
    pub lines: Vec<DiffLine>,
}

impl Hunk {
    pub fn header(&self) -> String {
        let mut s = format!(
            "@@ -{},{} +{},{} @@",
            self.old_start, self.old_count, self.new_start, self.new_count
        );
        if !self.context.is_empty() {
            s.push(' ');
            s.push_str(&self.context);
        }
        s
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FileStatus {
    Modified,
    Added,
    Deleted,
    Renamed,
    Copied,
}

#[derive(Clone, Debug)]
pub struct FileDiff {
    pub old_path: String,
    pub new_path: String,
    pub status: FileStatus,
    pub is_binary: bool,
    /// Extra header lines worth surfacing (mode changes, similarity, ...).
    pub meta: Vec<String>,
    pub hunks: Vec<Hunk>,
}

impl FileDiff {
    pub fn new(old_path: String, new_path: String) -> Self {
        Self {
            old_path,
            new_path,
            status: FileStatus::Modified,
            is_binary: false,
            meta: Vec::new(),
            hunks: Vec::new(),
        }
    }

    /// Path shown in the file list.
    pub fn display_path(&self) -> &str {
        match self.status {
            FileStatus::Deleted => &self.old_path,
            _ => &self.new_path,
        }
    }

    /// Title shown above the diff; spells out renames/copies.
    pub fn title(&self) -> String {
        match self.status {
            FileStatus::Renamed | FileStatus::Copied if self.old_path != self.new_path => {
                format!("{} → {}", self.old_path, self.new_path)
            }
            _ => self.display_path().to_string(),
        }
    }

    pub fn status_char(&self) -> char {
        match self.status {
            FileStatus::Modified => 'M',
            FileStatus::Added => 'A',
            FileStatus::Deleted => 'D',
            FileStatus::Renamed => 'R',
            FileStatus::Copied => 'C',
        }
    }

    /// (added, removed) line counts.
    pub fn stats(&self) -> (usize, usize) {
        let mut added = 0;
        let mut removed = 0;
        for h in &self.hunks {
            for l in &h.lines {
                match l.kind {
                    LineKind::Added => added += 1,
                    LineKind::Removed => removed += 1,
                    LineKind::Context => {}
                }
            }
        }
        (added, removed)
    }

    /// Highest line number appearing in this diff, used to size number gutters.
    pub fn max_line_no(&self) -> u32 {
        let mut max = 1;
        for h in &self.hunks {
            max = max
                .max(h.old_start + h.old_count)
                .max(h.new_start + h.new_count);
        }
        max
    }
}

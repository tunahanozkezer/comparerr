//! All ratatui rendering: header, file list, diff pane, footer.

use crate::app::App;
use crate::model::{FileStatus, LineKind};
use crate::rows::{Cell, Row, Seg};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, List, ListItem, ListState, Paragraph};
use ratatui::Frame;
use unicode_width::UnicodeWidthChar;

const GUTTER: Style = Style::new().fg(Color::DarkGray);
const HUNK: Style = Style::new().fg(Color::Cyan);
const META: Style = Style::new().fg(Color::DarkGray).add_modifier(Modifier::ITALIC);
const TITLE: Style = Style::new().add_modifier(Modifier::BOLD);
const ADDED: Style = Style::new().fg(Color::Green);
const ADDED_EMPH: Style = Style::new().fg(Color::Black).bg(Color::Green);
const REMOVED: Style = Style::new().fg(Color::Red);
const REMOVED_EMPH: Style = Style::new().fg(Color::White).bg(Color::Red);
const PLAIN: Style = Style::new();

pub fn draw(frame: &mut Frame, app: &mut App) {
    let [header, body, footer] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(3),
        Constraint::Length(1),
    ])
    .areas(frame.area());

    let list_width = file_list_width(app, body.width);
    let [left, right] =
        Layout::horizontal([Constraint::Length(list_width), Constraint::Min(10)]).areas(body);

    draw_header(frame, app, header);
    draw_file_list(frame, app, left);
    draw_diff(frame, app, right);
    draw_footer(frame, app, footer);
}

fn file_list_width(app: &App, total: u16) -> u16 {
    let longest = app
        .files
        .iter()
        .map(|f| f.display_path().chars().count())
        .max()
        .unwrap_or(10);
    // status char + path + " +NNN -NNN" + borders/padding
    let want = longest as u16 + 16;
    let cap = (total * 2 / 5).max(24);
    want.clamp(24, cap.max(24))
}

fn draw_header(frame: &mut Frame, app: &App, area: Rect) {
    let text = format!(
        " comparerr · {} view · file {}/{}",
        app.mode.label(),
        app.selected + 1,
        app.files.len()
    );
    frame.render_widget(
        Paragraph::new(text).style(Style::new().fg(Color::Cyan).add_modifier(Modifier::BOLD)),
        area,
    );
}

fn draw_footer(frame: &mut Frame, app: &mut App, area: Rect) {
    let rows_len = app.current_rows().len();
    let max = rows_len.saturating_sub(app.page_height);
    let pct = if max == 0 { 100 } else { (app.scroll() * 100 / max).min(100) };
    let keys = " ↑/↓ files · j/k scroll · space/b page · ←/→ pan · g/G top/end · v view · q quit";
    let pos = format!("{pct}% ");
    let pad = (area.width as usize)
        .saturating_sub(keys.chars().count())
        .saturating_sub(pos.chars().count());
    let line = Line::from(vec![
        Span::styled(keys, META),
        Span::raw(" ".repeat(pad)),
        Span::styled(pos, GUTTER),
    ]);
    frame.render_widget(Paragraph::new(line), area);
}

fn status_style(status: FileStatus) -> Style {
    match status {
        FileStatus::Modified => Style::new().fg(Color::Yellow),
        FileStatus::Added => Style::new().fg(Color::Green),
        FileStatus::Deleted => Style::new().fg(Color::Red),
        FileStatus::Renamed | FileStatus::Copied => Style::new().fg(Color::Blue),
    }
}

fn draw_file_list(frame: &mut Frame, app: &App, area: Rect) {
    let items: Vec<ListItem> = app
        .files
        .iter()
        .zip(&app.stats)
        .map(|(f, &(added, removed))| {
            let mut spans = vec![
                Span::styled(
                    format!("{} ", f.status_char()),
                    status_style(f.status).add_modifier(Modifier::BOLD),
                ),
                Span::raw(f.display_path().to_string()),
            ];
            if f.is_binary {
                spans.push(Span::styled(" (bin)", META));
            } else {
                spans.push(Span::styled(format!(" +{added}"), ADDED));
                spans.push(Span::styled(format!(" -{removed}"), REMOVED));
            }
            ListItem::new(Line::from(spans))
        })
        .collect();

    let list = List::new(items)
        .block(
            Block::bordered()
                .border_type(BorderType::Rounded)
                .title(format!(" Files ({}) ", app.files.len())),
        )
        .highlight_style(Style::new().bg(Color::DarkGray).add_modifier(Modifier::BOLD));

    let mut state = ListState::default().with_selected(Some(app.selected));
    frame.render_stateful_widget(list, area, &mut state);
}

fn draw_diff(frame: &mut Frame, app: &mut App, area: Rect) {
    let title = app.files[app.selected].title();
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .title(format!(" {title} "));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    app.page_height = inner.height as usize;
    app.clamp_scroll();

    let num_w = digits(app.files[app.selected].max_line_no()).max(3);
    let hscroll = app.hscroll();
    let scroll = app.scroll();
    let rows = app.current_rows();
    let width = inner.width as usize;

    let lines: Vec<Line> = rows
        .iter()
        .skip(scroll)
        .take(inner.height as usize)
        .map(|row| render_row(row, width, num_w, hscroll))
        .collect();

    frame.render_widget(Paragraph::new(lines), inner);
}

fn render_row(row: &Row, width: usize, num_w: usize, hscroll: usize) -> Line<'static> {
    match row {
        Row::Blank => Line::default(),
        Row::Title(t) => Line::from(Span::styled(t.clone(), TITLE)),
        Row::Meta(m) => Line::from(Span::styled(m.clone(), META)),
        Row::HunkHeader(h) => {
            let mut buf = LineBuf::new(width);
            buf.push(h, HUNK);
            Line::from(buf.spans)
        }
        Row::Line(cell) => {
            let mut buf = LineBuf::new(width);
            let (marker, base, emph) = kind_styles(cell.kind);
            buf.push(&fmt_no(cell.old_no, num_w), GUTTER);
            buf.push(" ", GUTTER);
            buf.push(&fmt_no(cell.new_no, num_w), GUTTER);
            buf.push(" ", GUTTER);
            buf.push(marker, base);
            buf.push(" ", base);
            push_segs(&mut buf, &cell.segs, hscroll, base, emph);
            Line::from(buf.spans)
        }
        Row::Pair(left, right) => {
            let half = width.saturating_sub(1) / 2;
            let mut spans = render_half(left.as_ref(), half, num_w, hscroll, true);
            spans.push(Span::styled("│", GUTTER));
            spans.extend(render_half(right.as_ref(), half, num_w, hscroll, false));
            Line::from(spans)
        }
    }
}

/// One side of a side-by-side row, padded to exactly `width` columns.
fn render_half(
    cell: Option<&Cell>,
    width: usize,
    num_w: usize,
    hscroll: usize,
    is_old: bool,
) -> Vec<Span<'static>> {
    let mut buf = LineBuf::new(width);
    if let Some(cell) = cell {
        let (marker, base, emph) = kind_styles(cell.kind);
        let no = if is_old { cell.old_no } else { cell.new_no };
        buf.push(&fmt_no(no, num_w), GUTTER);
        buf.push(marker, base);
        buf.push(" ", base);
        push_segs(&mut buf, &cell.segs, hscroll, base, emph);
    }
    buf.pad();
    buf.spans
}

fn kind_styles(kind: LineKind) -> (&'static str, Style, Style) {
    match kind {
        LineKind::Context => (" ", PLAIN, PLAIN),
        LineKind::Added => ("+", ADDED, ADDED_EMPH),
        LineKind::Removed => ("-", REMOVED, REMOVED_EMPH),
    }
}

fn fmt_no(no: Option<u32>, w: usize) -> String {
    match no {
        Some(n) => format!("{n:>w$}"),
        None => " ".repeat(w),
    }
}

fn digits(mut n: u32) -> usize {
    let mut d = 1;
    while n >= 10 {
        n /= 10;
        d += 1;
    }
    d
}

/// Append text segments, skipping the first `skip` display columns
/// (horizontal scroll) and honoring the buffer's remaining width.
fn push_segs(buf: &mut LineBuf, segs: &[Seg], mut skip: usize, base: Style, emph: Style) {
    for seg in segs {
        let style = if seg.emph { emph } else { base };
        if skip == 0 {
            buf.push(&seg.text, style);
            continue;
        }
        let mut chars = seg.text.chars().peekable();
        while skip > 0 {
            match chars.peek() {
                Some(&c) => {
                    let cw = UnicodeWidthChar::width(c).unwrap_or(0);
                    if cw > skip {
                        // A wide char straddles the pan boundary; keep it whole.
                        skip = 0;
                    } else {
                        skip -= cw;
                        chars.next();
                    }
                }
                None => break,
            }
        }
        if skip == 0 {
            let rest: String = chars.collect();
            if !rest.is_empty() {
                buf.push(&rest, style);
            }
        }
    }
}

/// Accumulates styled spans up to a fixed display width, truncating overflow.
struct LineBuf {
    spans: Vec<Span<'static>>,
    width: usize,
    used: usize,
}

impl LineBuf {
    fn new(width: usize) -> Self {
        Self { spans: Vec::new(), width, used: 0 }
    }

    fn push(&mut self, text: &str, style: Style) {
        if self.used >= self.width {
            return;
        }
        let mut out = String::new();
        for c in text.chars() {
            let cw = UnicodeWidthChar::width(c).unwrap_or(0);
            if self.used + cw > self.width {
                // Truncated: block any narrower chars from later segments too.
                self.used = self.width;
                break;
            }
            out.push(c);
            self.used += cw;
        }
        if !out.is_empty() {
            self.spans.push(Span::styled(out, style));
        }
    }

    fn pad(&mut self) {
        if self.used < self.width {
            self.spans.push(Span::raw(" ".repeat(self.width - self.used)));
            self.used = self.width;
        }
    }
}

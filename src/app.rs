//! Application state and the terminal event loop.

use crate::model::FileDiff;
use crate::rows::{build_rows, Row, ViewMode};
use crate::ui;
use anyhow::Result;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use std::rc::Rc;
use std::time::Duration;

const HSCROLL_STEP: usize = 8;

pub struct App {
    pub files: Vec<FileDiff>,
    pub stats: Vec<(usize, usize)>,
    pub selected: usize,
    pub mode: ViewMode,
    /// Per-file vertical/horizontal scroll, preserved while navigating files.
    scroll: Vec<usize>,
    hscroll: Vec<usize>,
    rows_cache: Vec<Option<Rc<Vec<Row>>>>,
    /// Diff-pane height from the last draw; drives paging and scroll clamping.
    pub page_height: usize,
    quit: bool,
}

impl App {
    pub fn new(files: Vec<FileDiff>, mode: ViewMode) -> Self {
        let n = files.len();
        let stats = files.iter().map(|f| f.stats()).collect();
        Self {
            files,
            stats,
            selected: 0,
            mode,
            scroll: vec![0; n],
            hscroll: vec![0; n],
            rows_cache: vec![None; n],
            page_height: 24,
            quit: false,
        }
    }

    pub fn rows(&mut self, index: usize) -> Rc<Vec<Row>> {
        if self.rows_cache[index].is_none() {
            self.rows_cache[index] = Some(Rc::new(build_rows(&self.files[index], self.mode)));
        }
        Rc::clone(self.rows_cache[index].as_ref().unwrap())
    }

    pub fn current_rows(&mut self) -> Rc<Vec<Row>> {
        self.rows(self.selected)
    }

    pub fn scroll(&self) -> usize {
        self.scroll[self.selected]
    }

    pub fn hscroll(&self) -> usize {
        self.hscroll[self.selected]
    }

    fn max_scroll(&mut self) -> usize {
        let len = self.current_rows().len();
        len.saturating_sub(self.page_height)
    }

    pub fn clamp_scroll(&mut self) {
        let max = self.max_scroll();
        let s = &mut self.scroll[self.selected];
        *s = (*s).min(max);
    }

    fn scroll_by(&mut self, delta: isize) {
        let max = self.max_scroll();
        let s = &mut self.scroll[self.selected];
        *s = s.saturating_add_signed(delta).min(max);
    }

    fn select(&mut self, delta: isize) {
        if self.files.is_empty() {
            return;
        }
        let last = self.files.len() - 1;
        self.selected = self.selected.saturating_add_signed(delta).min(last);
    }

    fn toggle_mode(&mut self) {
        self.mode = self.mode.toggled();
        self.rows_cache.iter_mut().for_each(|c| *c = None);
        self.clamp_scroll();
    }

    fn handle_key(&mut self, code: KeyCode, mods: KeyModifiers) {
        match code {
            KeyCode::Char('q') | KeyCode::Esc => self.quit = true,
            KeyCode::Char('c') if mods.contains(KeyModifiers::CONTROL) => self.quit = true,

            // File navigation (the arrow keys own the file list).
            KeyCode::Up | KeyCode::BackTab => self.select(-1),
            KeyCode::Down | KeyCode::Tab => self.select(1),

            // Diff scrolling.
            KeyCode::Char('k') => self.scroll_by(-1),
            KeyCode::Char('j') | KeyCode::Enter => self.scroll_by(1),
            KeyCode::PageUp | KeyCode::Char('b') => {
                self.scroll_by(-(self.page_height.max(1) as isize))
            }
            KeyCode::PageDown | KeyCode::Char(' ') => {
                self.scroll_by(self.page_height.max(1) as isize)
            }
            KeyCode::Home | KeyCode::Char('g') => self.scroll[self.selected] = 0,
            KeyCode::End | KeyCode::Char('G') => self.scroll[self.selected] = usize::MAX,

            // Horizontal scrolling for long lines.
            KeyCode::Left | KeyCode::Char('h') => {
                let h = &mut self.hscroll[self.selected];
                *h = h.saturating_sub(HSCROLL_STEP);
            }
            KeyCode::Right | KeyCode::Char('l') => {
                let h = &mut self.hscroll[self.selected];
                *h = h.saturating_add(HSCROLL_STEP);
            }
            KeyCode::Char('0') => self.hscroll[self.selected] = 0,

            // View mode.
            KeyCode::Char('v') => self.toggle_mode(),
            KeyCode::Char('s') => {
                if self.mode != ViewMode::SideBySide {
                    self.toggle_mode();
                }
            }
            KeyCode::Char('i') => {
                if self.mode != ViewMode::Inline {
                    self.toggle_mode();
                }
            }
            _ => {}
        }
        self.clamp_scroll();
    }
}

pub fn run(files: Vec<FileDiff>, mode: ViewMode) -> Result<()> {
    let mut terminal = ratatui::init();
    let mut app = App::new(files, mode);
    let result = (|| -> Result<()> {
        while !app.quit {
            terminal.draw(|frame| ui::draw(frame, &mut app))?;
            if event::poll(Duration::from_millis(250))? {
                match event::read()? {
                    Event::Key(key) if key.kind == KeyEventKind::Press => {
                        app.handle_key(key.code, key.modifiers);
                    }
                    Event::Resize(_, _) => {}
                    _ => {}
                }
            }
        }
        Ok(())
    })();
    ratatui::restore();
    result
}

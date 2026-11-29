//! Minimal built-in pager for human output on a TTY.
//!
//! Keys: `q` / `Ctrl-D` / `Ctrl-C` quit, arrows or `j`/`k` scroll,
//! `PageUp`/`PageDown`/`b`/`space` page, `g`/`G` jump, `/` searches
//! (case-insensitive unless the query contains uppercase), `n`/`N` repeat.
//! The terminal is restored on every normal exit, including `Drop`.

use std::io::{self, Write};

use crossterm::{
    cursor,
    event::{self, Event, KeyCode, KeyEventKind, KeyModifiers},
    execute, queue,
    terminal::{self, ClearType, EnterAlternateScreen, LeaveAlternateScreen},
};
use semd_render::layout::{display_width, strip_ansi, truncate_to_width};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Direction {
    Forward,
    Backward,
}

/// Visible window over the rendered lines. Pure state, unit-testable
/// without a terminal.
#[derive(Debug)]
struct Viewer {
    lines: Vec<String>,
    plain: Vec<String>,
    top: usize,
    height: usize,
}

impl Viewer {
    fn new(text: &str, height: usize) -> Self {
        let lines: Vec<String> = text.lines().map(str::to_owned).collect();
        let plain = lines.iter().map(|line| strip_ansi(line)).collect();
        Self {
            lines,
            plain,
            top: 0,
            height: height.max(1),
        }
    }

    fn len(&self) -> usize {
        self.lines.len()
    }

    fn max_top(&self) -> usize {
        self.len().saturating_sub(self.height)
    }

    fn scroll(&mut self, delta: isize) {
        let top = if delta.is_negative() {
            self.top.saturating_sub(delta.unsigned_abs())
        } else {
            self.top.saturating_add(delta as usize)
        };
        self.top = top.min(self.max_top());
    }

    fn home(&mut self) {
        self.top = 0;
    }

    fn end(&mut self) {
        self.top = self.max_top();
    }

    fn set_height(&mut self, height: usize) {
        self.height = height.max(1);
        self.top = self.top.min(self.max_top());
    }

    fn view(&self) -> &[String] {
        let end = (self.top + self.height).min(self.len());
        &self.lines[self.top..end]
    }

    /// Find `query` from the current viewport in `direction`, wrapping at
    /// the file ends, and move the viewport to the match.
    fn search(&mut self, query: &str, direction: Direction) -> bool {
        if query.is_empty() || self.lines.is_empty() {
            return false;
        }
        let sensitive = query.chars().any(char::is_uppercase);
        let needle = if sensitive {
            query.to_owned()
        } else {
            query.to_lowercase()
        };
        let matches = |line: &str| {
            if sensitive {
                line.contains(&needle)
            } else {
                line.to_lowercase().contains(&needle)
            }
        };
        let start = match direction {
            Direction::Forward => self.top.saturating_add(1),
            Direction::Backward => self.top,
        };
        let found = match direction {
            Direction::Forward => (start..self.len())
                .chain(0..start)
                .find(|&i| matches(&self.plain[i])),
            Direction::Backward => (0..start)
                .rev()
                .chain((start..self.len()).rev())
                .find(|&i| matches(&self.plain[i])),
        };
        match found {
            Some(line) => {
                self.top = line.min(self.max_top());
                true
            }
            None => false,
        }
    }
}

enum Mode {
    Normal,
    Search(String),
}

/// Show `text` in an alternate-screen pager sized to the terminal.
pub fn run(text: &str, width: usize, height: usize) -> io::Result<()> {
    let mut viewer = Viewer::new(text, height.saturating_sub(1));
    let mut mode = Mode::Normal;
    let mut last_search: Option<(String, Direction)> = None;
    let mut width = width.max(1);
    let _guard = Screen::enter()?;
    loop {
        let status = match &mode {
            Mode::Normal => {
                let hint = if last_search.is_some() {
                    "  n/N next/prev"
                } else {
                    ""
                };
                format!(
                    " {}/{}  q quit  j/k scroll  / search{hint}",
                    viewer.top + 1,
                    viewer.len().max(1)
                )
            }
            Mode::Search(query) => format!("/{query}"),
        };
        draw(&viewer, &status, width, matches!(mode, Mode::Search(_)))?;
        let event = event::read()?;
        if let Event::Resize(w, h) = event {
            width = (w as usize).max(1);
            viewer.set_height((h as usize).saturating_sub(1));
            continue;
        }
        let Event::Key(key) = event else {
            continue;
        };
        if key.kind != KeyEventKind::Press {
            continue;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL)
            && matches!(key.code, KeyCode::Char('c' | 'd'))
        {
            if key.code == KeyCode::Char('c') && matches!(mode, Mode::Search(_)) {
                mode = Mode::Normal;
                continue;
            }
            return Ok(());
        }
        match &mut mode {
            Mode::Search(query) => match key.code {
                KeyCode::Enter => {
                    let query = query.clone();
                    mode = Mode::Normal;
                    if !query.is_empty() {
                        let direction = Direction::Forward;
                        if viewer.search(&query, direction) {
                            last_search = Some((query, direction));
                        }
                    }
                }
                KeyCode::Esc => mode = Mode::Normal,
                KeyCode::Backspace => {
                    query.pop();
                }
                KeyCode::Char(c) => query.push(c),
                _ => {}
            },
            Mode::Normal => match key.code {
                KeyCode::Char('q') => return Ok(()),
                KeyCode::Up | KeyCode::Char('k') => viewer.scroll(-1),
                KeyCode::Down | KeyCode::Char('j') => viewer.scroll(1),
                KeyCode::PageUp | KeyCode::Char('b') => viewer.scroll(-(viewer.height as isize)),
                KeyCode::PageDown | KeyCode::Char(' ') | KeyCode::Char('f') => {
                    viewer.scroll(viewer.height as isize)
                }
                KeyCode::Home | KeyCode::Char('g') => viewer.home(),
                KeyCode::End | KeyCode::Char('G') => viewer.end(),
                KeyCode::Char('/') => mode = Mode::Search(String::new()),
                KeyCode::Char('n') => {
                    if let Some((query, direction)) = &last_search {
                        viewer.search(query, *direction);
                    }
                }
                KeyCode::Char('N') => {
                    if let Some((query, direction)) = &last_search {
                        let opposite = match direction {
                            Direction::Forward => Direction::Backward,
                            Direction::Backward => Direction::Forward,
                        };
                        viewer.search(query, opposite);
                    }
                }
                _ => {}
            },
        }
    }
}

fn draw(viewer: &Viewer, status: &str, width: usize, show_cursor: bool) -> io::Result<()> {
    let mut out = io::stdout();
    queue!(
        out,
        cursor::Hide,
        cursor::MoveTo(0, 0),
        terminal::Clear(ClearType::All)
    )?;
    for (row, line) in viewer.view().iter().enumerate() {
        queue!(
            out,
            cursor::MoveTo(0, row as u16),
            crossterm::style::Print(truncate_to_width(line, width))
        )?;
    }
    let status_row = viewer.height as u16;
    queue!(
        out,
        cursor::MoveTo(0, status_row),
        crossterm::style::Print(truncate_to_width(status, width))
    )?;
    if show_cursor {
        let column = display_width(status).min(width.saturating_sub(1));
        queue!(out, cursor::MoveTo(column as u16, status_row), cursor::Show)?;
    }
    out.flush()
}

/// RAII terminal state: raw mode + alternate screen, restored on drop.
struct Screen;

impl Screen {
    fn enter() -> io::Result<Self> {
        terminal::enable_raw_mode()?;
        if let Err(e) = execute!(io::stdout(), EnterAlternateScreen, cursor::Hide) {
            let _ = terminal::disable_raw_mode();
            return Err(e);
        }
        Ok(Self)
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        let mut out = io::stdout();
        let _ = execute!(out, cursor::Show, LeaveAlternateScreen);
        let _ = terminal::disable_raw_mode();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn viewer(rows: usize, height: usize) -> Viewer {
        let text = (1..=rows)
            .map(|i| format!("line {i}"))
            .collect::<Vec<_>>()
            .join("\n");
        Viewer::new(&text, height)
    }

    #[test]
    fn scrolling_clamps_to_the_file() {
        let mut v = viewer(10, 3);
        v.scroll(-5);
        assert_eq!(v.top, 0);
        v.scroll(100);
        assert_eq!(v.top, 7);
        assert_eq!(v.view(), ["line 8", "line 9", "line 10"]);
    }

    #[test]
    fn page_moves_by_a_height() {
        let mut v = viewer(10, 3);
        v.scroll(3);
        assert_eq!(v.top, 3);
        v.end();
        assert_eq!(v.top, 7);
        v.home();
        assert_eq!(v.top, 0);
    }

    #[test]
    fn search_forward_wraps_and_moves_the_viewport() {
        let mut v = viewer(10, 3);
        assert!(v.search("line 9", Direction::Forward));
        assert_eq!(v.top, 7, "match is clamped into view");
        assert!(v.search("line 2", Direction::Forward));
        assert_eq!(v.top, 1);
    }

    #[test]
    fn search_backward_wraps() {
        let mut v = viewer(10, 3);
        assert!(v.search("line 9", Direction::Backward));
        assert_eq!(v.top, 7);
        assert!(v.search("line 3", Direction::Backward));
        assert_eq!(v.top, 2);
    }

    #[test]
    fn search_is_smart_case() {
        let mut v = Viewer::new("fn Parse() {}\nfn parse() {}", 1);
        assert!(v.search("parse", Direction::Forward));
        assert_eq!(v.top, 1, "lowercase query is case-insensitive");
        v.home();
        assert!(v.search("Parse", Direction::Forward));
        assert_eq!(v.top, 0, "uppercase query is case-sensitive");
    }

    #[test]
    fn missing_query_keeps_the_viewport() {
        let mut v = viewer(10, 3);
        v.scroll(2);
        assert!(!v.search("nope", Direction::Forward));
        assert_eq!(v.top, 2);
    }

    #[test]
    fn ansi_sequences_are_ignored_for_search() {
        let mut v = Viewer::new("\x1b[32m+target\x1b[0m\nother", 2);
        assert!(v.search("+target", Direction::Forward));
        assert_eq!(v.top, 0);
    }

    #[test]
    fn resize_keeps_top_inside_bounds() {
        let mut v = viewer(10, 8);
        v.end();
        assert_eq!(v.top, 2);
        v.set_height(3);
        assert_eq!(v.top, 2, "shrinking the window leaves top in range");
        v.set_height(20);
        assert_eq!(v.top, 0, "growing the window clamps top");
    }
}

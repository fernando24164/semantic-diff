//! Minimal built-in pager for human output on a TTY.
//!
//! Keys: `q` / `Ctrl-D` / `Ctrl-C` quit, arrows or `j`/`k` scroll,
//! `PageUp`/`PageDown`/`b`/`space` page, `g`/`G` jump, `/` searches
//! (case-insensitive unless the query contains uppercase), `n`/`N` repeat,
//! `m` toggles the open folder explorer. The terminal is restored on every
//! normal exit, including `Drop`.

use std::collections::BTreeMap;
use std::io::{self, Write};

use crossterm::{
    cursor,
    event::{self, Event, KeyCode, KeyEventKind, KeyModifiers},
    execute, queue,
    terminal::{self, ClearType, EnterAlternateScreen, LeaveAlternateScreen},
};
use semd_core::{ChangeSet, FileStatus};
use semd_render::layout::{display_width, fit_to_width, strip_ansi, truncate_to_width};
use semd_render::theme::Styler;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Direction {
    Forward,
    Backward,
}

/// Open folder explorer: a tree of changed files coloured by status.
/// `m` opens/closes it.
#[derive(Debug)]
pub(crate) struct FolderExplorer {
    rows: Vec<String>,
    max_width: usize,
}

#[derive(Default)]
struct MapNode {
    dirs: BTreeMap<String, MapNode>,
    files: Vec<(String, FileStatus)>,
}

impl FolderExplorer {
    pub(crate) fn new(changeset: &ChangeSet, styler: Styler) -> Self {
        let mut root = MapNode::default();
        for file in &changeset.files {
            let path = file.new.as_ref().or(file.old.as_ref());
            let Some(path) = path else {
                continue;
            };
            let mut parts: Vec<&str> = path.path.0.split('/').filter(|p| !p.is_empty()).collect();
            let Some(name) = parts.pop() else {
                continue;
            };
            let mut node = &mut root;
            for dir in parts {
                node = node.dirs.entry(dir.to_owned()).or_default();
            }
            node.files.push((name.to_owned(), file.status));
        }
        let mut rows = Vec::new();
        flatten_rows(&root, 0, &styler, &mut rows);
        let max_width = rows.iter().map(|row| display_width(row)).max().unwrap_or(0);
        Self { rows, max_width }
    }

    fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    fn panel_width(&self, width: usize) -> usize {
        let desired = self.max_width + 2;
        let cap = (width / 3).clamp(18, 40);
        desired
            .min(cap)
            .min(width.saturating_sub(32).max(12))
            .max(1)
    }

    /// Rows following the document scroll proportionally.
    fn view<'a>(&'a self, viewer: &Viewer) -> &'a [String] {
        let height = viewer.height;
        if self.rows.len() <= height {
            return &self.rows;
        }
        let max_top = self.rows.len() - height;
        let scrollable = viewer.len().saturating_sub(height).max(1);
        let top = (viewer.top * max_top / scrollable).min(max_top);
        &self.rows[top..top + height]
    }
}

fn flatten_rows(node: &MapNode, depth: usize, styler: &Styler, out: &mut Vec<String>) {
    let indent = "  ".repeat(depth);
    for (name, child) in &node.dirs {
        out.push(format!("{indent}{}/", styler.muted(name)));
        flatten_rows(child, depth + 1, styler, out);
    }
    let mut files: Vec<&(String, FileStatus)> = node.files.iter().collect();
    files.sort_by(|a, b| a.0.cmp(&b.0));
    for (name, status) in files {
        let (marker, styled) = map_status(*status, name, styler);
        out.push(format!("{indent}{marker} {styled}"));
    }
}

fn map_status(status: FileStatus, name: &str, styler: &Styler) -> (char, String) {
    match status {
        FileStatus::Added => ('+', styler.add(name)),
        FileStatus::Deleted => ('-', styler.del(name)),
        FileStatus::Modified => ('~', styler.signature(name)),
        FileStatus::Renamed { .. } => ('r', styler.rename(name)),
        FileStatus::Moved { .. } => ('>', styler.mv(name)),
        FileStatus::RenamedAndMoved { .. } => ('>', styler.rename(name)),
    }
}

/// Active search: the query stays highlighted until `Esc` clears it.
#[derive(Debug)]
struct Search {
    query: String,
    direction: Direction,
    sensitive: bool,
}

/// Visible window over the rendered lines. Pure state, unit-testable
/// without a terminal.
#[derive(Debug)]
struct Viewer {
    lines: Vec<String>,
    plain: Vec<String>,
    top: usize,
    height: usize,
    search: Option<Search>,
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
            search: None,
        }
    }

    /// Replace the rendered text after a resize or explorer toggle, keeping
    /// the scroll position and active search.
    fn set_text(&mut self, text: &str) {
        self.lines = text.lines().map(str::to_owned).collect();
        self.plain = self.lines.iter().map(|line| strip_ansi(line)).collect();
        self.top = self.top.min(self.max_top());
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
    /// the file ends, move the viewport to the match, and keep it
    /// highlighted until `Esc`.
    fn search(&mut self, query: &str, direction: Direction) -> bool {
        if query.is_empty() || self.lines.is_empty() {
            return false;
        }
        let sensitive = query.bytes().any(|b| b.is_ascii_uppercase());
        if !self.jump(query, direction, sensitive) {
            return false;
        }
        self.search = Some(Search {
            query: query.to_owned(),
            direction,
            sensitive,
        });
        true
    }

    /// Repeat the active search; `reverse` is vim's `N`.
    fn repeat(&mut self, reverse: bool) -> bool {
        let Some(search) = &self.search else {
            return false;
        };
        let direction = if reverse {
            search.direction.opposite()
        } else {
            search.direction
        };
        let query = search.query.clone();
        let sensitive = search.sensitive;
        self.jump(&query, direction, sensitive)
    }

    fn clear_search(&mut self) {
        self.search = None;
    }

    fn jump(&mut self, query: &str, direction: Direction, sensitive: bool) -> bool {
        let start = match direction {
            Direction::Forward => self.top.saturating_add(1),
            Direction::Backward => self.top,
        };
        let found = match direction {
            Direction::Forward => (start..self.len())
                .chain(0..start)
                .find(|&i| !find_matches(&self.plain[i], query, sensitive).is_empty()),
            Direction::Backward => (0..start)
                .rev()
                .chain((start..self.len()).rev())
                .find(|&i| !find_matches(&self.plain[i], query, sensitive).is_empty()),
        };
        match found {
            Some(line) => {
                self.top = line.min(self.max_top());
                true
            }
            None => false,
        }
    }

    /// Raw line with every active-search match wrapped in reverse video.
    /// ANSI sequences are copied untouched, so diff colors and word
    /// highlights survive the search marker.
    fn highlighted(&self, line: &str) -> String {
        match &self.search {
            Some(search) if !search.query.is_empty() => {
                highlight_matches(line, &search.query, search.sensitive)
            }
            _ => line.to_owned(),
        }
    }
}

impl Direction {
    fn opposite(self) -> Self {
        match self {
            Direction::Forward => Direction::Backward,
            Direction::Backward => Direction::Forward,
        }
    }
}

/// Non-overlapping byte ranges of `needle` in `haystack`. Case folding is
/// ASCII-only so offsets stay valid for the raw (ANSI-bearing) line.
fn find_matches(haystack: &str, needle: &str, sensitive: bool) -> Vec<(usize, usize)> {
    let (hay, nee) = if sensitive {
        (haystack.to_owned(), needle.to_owned())
    } else {
        (haystack.to_ascii_lowercase(), needle.to_ascii_lowercase())
    };
    let mut ranges = Vec::new();
    if nee.is_empty() {
        return ranges;
    }
    let mut rest = 0usize;
    while rest <= hay.len() {
        let Some(pos) = hay[rest..].find(&nee) else {
            break;
        };
        let start = rest + pos;
        rest = start + nee.len();
        ranges.push((start, rest));
    }
    ranges
}

/// Wrap matched substrings in `\x1b[7m` / `\x1b[27m` while leaving every
/// existing ANSI sequence and non-match byte untouched.
fn highlight_matches(line: &str, needle: &str, sensitive: bool) -> String {
    let plain = strip_ansi(line);
    let ranges = find_matches(&plain, needle, sensitive);
    if ranges.is_empty() {
        return line.to_owned();
    }
    let mut out = String::with_capacity(line.len() + ranges.len() * 8);
    let mut visible = 0usize;
    let mut range = 0usize;
    let mut in_match = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            out.push(c);
            if chars.peek() == Some(&'[') {
                out.push(chars.next().unwrap_or('['));
                for n in chars.by_ref() {
                    out.push(n);
                    if ('@'..='~').contains(&n) {
                        break;
                    }
                }
            }
            continue;
        }
        if in_match && visible >= ranges[range].1 {
            out.push_str("\x1b[27m");
            in_match = false;
            range += 1;
        }
        if !in_match && range < ranges.len() && visible == ranges[range].0 {
            out.push_str("\x1b[7m");
            in_match = true;
        }
        out.push(c);
        visible += c.len_utf8();
    }
    if in_match {
        out.push_str("\x1b[27m");
    }
    out
}

enum Mode {
    Normal,
    Search(String),
}

/// Content width left after the explorer panel and its separator.
fn content_width(width: usize, show_explorer: bool, explorer: &FolderExplorer) -> usize {
    if show_explorer && !explorer.is_empty() {
        width.saturating_sub(explorer.panel_width(width) + 1).max(1)
    } else {
        width
    }
}

/// Show `text` in an alternate-screen pager sized to the terminal.
/// `rerender` is called with the content width after a resize or explorer
/// toggle so the diff reflows instead of being clipped.
pub fn run<F>(
    text: &str,
    width: usize,
    height: usize,
    explorer: &FolderExplorer,
    rerender: F,
) -> io::Result<()>
where
    F: Fn(usize, bool) -> String,
{
    let mut viewer = Viewer::new(text, height.saturating_sub(1));
    let mut mode = Mode::Normal;
    let mut show_explorer = false;
    let mut collapsed = false;
    let mut width = width.max(1);
    let _guard = Screen::enter()?;
    loop {
        let status = match &mode {
            Mode::Normal => {
                let hint = match &viewer.search {
                    Some(search) => format!("  /{}  n/N next/prev  Esc clear", search.query),
                    None => String::new(),
                };
                let explorer_hint = if explorer.is_empty() {
                    ""
                } else if show_explorer {
                    "  m close folder explorer"
                } else {
                    "  m open folder explorer"
                };
                let collapse_hint = if collapsed {
                    "  c expand diff"
                } else {
                    "  c collapse diff"
                };
                format!(
                    " {}/{}  q quit  j/k scroll  / search{hint}{explorer_hint}{collapse_hint}",
                    viewer.top + 1,
                    viewer.len().max(1)
                )
            }
            Mode::Search(query) => format!("/{query}"),
        };
        draw(
            &viewer,
            explorer,
            show_explorer,
            &status,
            width,
            matches!(mode, Mode::Search(_)),
        )?;
        let event = event::read()?;
        if let Event::Resize(w, h) = event {
            width = (w as usize).max(1);
            viewer.set_height((h as usize).saturating_sub(1));
            viewer.set_text(&rerender(
                content_width(width, show_explorer, explorer),
                collapsed,
            ));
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
                        viewer.search(&query, Direction::Forward);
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
                    viewer.repeat(false);
                }
                KeyCode::Char('N') => {
                    viewer.repeat(true);
                }
                KeyCode::Char('m') if !explorer.is_empty() => {
                    show_explorer = !show_explorer;
                    viewer.set_text(&rerender(
                        content_width(width, show_explorer, explorer),
                        collapsed,
                    ));
                }
                KeyCode::Char('c') => {
                    collapsed = !collapsed;
                    viewer.set_text(&rerender(
                        content_width(width, show_explorer, explorer),
                        collapsed,
                    ));
                }
                KeyCode::Esc => viewer.clear_search(),
                _ => {}
            },
        }
    }
}

fn draw(
    viewer: &Viewer,
    explorer: &FolderExplorer,
    show_explorer: bool,
    status: &str,
    width: usize,
    show_cursor: bool,
) -> io::Result<()> {
    let panel = show_explorer && !explorer.is_empty();
    let content = content_width(width, show_explorer, explorer);
    let panel_width = explorer.panel_width(width);
    let explorer_rows = if panel { explorer.view(viewer) } else { &[] };
    let mut out = io::stdout();
    queue!(
        out,
        cursor::Hide,
        cursor::MoveTo(0, 0),
        terminal::Clear(ClearType::All)
    )?;
    let visible = viewer.view();
    let rows = if panel { viewer.height } else { visible.len() };
    for row in 0..rows {
        let left = visible
            .get(row)
            .map(|line| viewer.highlighted(line))
            .unwrap_or_default();
        let left = fit_to_width(&left, content);
        let rendered = if panel {
            let map_line = explorer_rows
                .get(row)
                .map(|row| truncate_to_width(row, panel_width))
                .unwrap_or_default();
            format!("{left}│{map_line}")
        } else {
            left
        };
        queue!(
            out,
            cursor::MoveTo(0, row as u16),
            crossterm::style::Print(rendered)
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
    use semd_render::theme::Theme;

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
    fn search_marks_every_match_and_keeps_colors() {
        let mut v = Viewer::new("\x1b[32m+target\x1b[0m and target", 2);
        assert!(v.search("target", Direction::Forward));
        let line = v.highlighted(&v.lines[0]);
        assert!(line.contains("\x1b[32m"), "original color kept: {line:?}");
        assert_eq!(line.matches("\x1b[7m").count(), 2, "{line:?}");
        assert_eq!(line.matches("\x1b[27m").count(), 2, "{line:?}");
        assert!(line.contains("\x1b[7mtarget\x1b[27m"), "{line:?}");
    }

    #[test]
    fn highlight_is_smart_case() {
        assert!(highlight_matches("fn Parse()", "parse", false).contains("\x1b[7mParse\x1b[27m"));
        assert_eq!(
            highlight_matches("fn Parse()", "parse", true),
            "fn Parse()",
            "uppercase query stays case-sensitive"
        );
    }

    #[test]
    fn repeat_moves_forward_and_backward() {
        let mut v = viewer(6, 1);
        assert!(v.search("line", Direction::Forward));
        assert_eq!(v.top, 1);
        assert!(v.repeat(false));
        assert_eq!(v.top, 2);
        assert!(v.repeat(true));
        assert_eq!(v.top, 1);
        v.clear_search();
        assert!(v.search.is_none());
    }

    #[test]
    fn no_match_does_not_start_a_search() {
        let mut v = viewer(6, 1);
        assert!(!v.search("nope", Direction::Forward));
        assert!(v.search.is_none());
        assert_eq!(v.highlighted("plain line"), "plain line");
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

    fn change(path: &str, status: FileStatus) -> semd_core::FileChange {
        let reference = |path: &str| semd_core::FileRef {
            path: semd_core::RepoPath::new(path),
            blob: semd_core::BlobId([0; 20]),
            byte_len: 1,
            line_count: 1,
        };
        let (old, new) = match status {
            FileStatus::Added => (None, Some(path)),
            FileStatus::Deleted => (Some(path), None),
            _ => (Some(path), Some(path)),
        };
        semd_core::FileChange {
            old: old.map(reference),
            new: new.map(reference),
            status,
            language: None,
            analysis: semd_core::AnalysisState::Analyzed,
            hunks: Vec::new(),
            symbols: Vec::new(),
            block_moves: Vec::new(),
            warnings: Vec::new(),
        }
    }

    fn changeset(files: Vec<semd_core::FileChange>) -> ChangeSet {
        let summary = semd_core::Summary::from_files(&files);
        ChangeSet {
            schema_version: 1,
            base: semd_core::Revision {
                spec: "base".into(),
                commit: None,
                label: "base".into(),
            },
            head: semd_core::Revision {
                spec: "head".into(),
                commit: None,
                label: "head".into(),
            },
            files,
            summary,
            warnings: Vec::new(),
        }
    }

    #[test]
    fn explorer_groups_files_by_folder_with_status_markers() {
        let cs = changeset(vec![
            change("src/auth/login.rs", FileStatus::Added),
            change("src/auth/logout.rs", FileStatus::Deleted),
            change("src/main.rs", FileStatus::Modified),
            change("README.md", FileStatus::Modified),
        ]);
        let explorer = FolderExplorer::new(&cs, Styler::new(Theme::Mono, false));
        assert_eq!(
            explorer.rows,
            [
                "src/",
                "  auth/",
                "    + login.rs",
                "    - logout.rs",
                "  ~ main.rs",
                "~ README.md",
            ]
        );
        assert!(explorer.rows.iter().all(|row| !row.contains('\x1b')));
    }

    #[test]
    fn explorer_colors_rows_when_the_theme_allows_it() {
        let cs = changeset(vec![
            change("src/added.rs", FileStatus::Added),
            change("src/gone.rs", FileStatus::Deleted),
        ]);
        let explorer = FolderExplorer::new(&cs, Styler::new(Theme::Default, true));
        let added = explorer
            .rows
            .iter()
            .find(|row| row.contains("added.rs"))
            .expect("added row");
        let deleted = explorer
            .rows
            .iter()
            .find(|row| row.contains("gone.rs"))
            .expect("deleted row");
        assert!(added.contains("\x1b["), "{added:?}");
        assert!(deleted.contains("\x1b["), "{deleted:?}");
        assert_ne!(added, deleted);
    }

    #[test]
    fn explorer_panel_leaves_room_for_the_diff() {
        let cs = changeset(vec![change(
            "a/very/long/path/module.rs",
            FileStatus::Modified,
        )]);
        let explorer = FolderExplorer::new(&cs, Styler::new(Theme::Mono, false));
        for width in [60, 80, 100, 200] {
            let panel = explorer.panel_width(width);
            assert!(panel >= 12 && panel < width, "width {width}: {panel}");
            assert!(
                content_width(width, true, &explorer) >= 16,
                "width {width} leaves no diff"
            );
        }
    }

    #[test]
    fn explorer_view_follows_the_document() {
        let files = (0..100)
            .map(|i| change(&format!("src/file_{i:03}.rs"), FileStatus::Modified))
            .collect();
        let explorer = FolderExplorer::new(&changeset(files), Styler::new(Theme::Mono, false));
        let mut v = viewer(1000, 10);
        let start = explorer.view(&v).first().cloned();
        v.end();
        let end = explorer.view(&v).last().cloned();
        assert_eq!(explorer.view(&v).len(), 10);
        assert_ne!(start, end, "map scrolls with the diff");
        assert!(end.unwrap_or_default().contains("file_099.rs"));
    }
}

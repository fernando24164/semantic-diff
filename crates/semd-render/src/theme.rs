//! Themes and color roles (`ARCHITECTURE.md` §7.2).
//!
//! M1 plumbing: `mono` (no ANSI, ASCII output for snapshots/logs) and
//! `default` (ANSI roles). `github-dark` and `ansi` parse and currently
//! reuse the `default` 16-color-safe palette; their tuned palettes arrive
//! with M5.

/// Output palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Theme {
    Default,
    GithubDark,
    Ansi,
    Mono,
}

/// `--color` choice from the CLI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorChoice {
    Auto,
    Always,
    Never,
}

/// Decide whether ANSI escapes may be emitted.
pub fn resolve_color(choice: ColorChoice, stdout_is_tty: bool) -> bool {
    match choice {
        ColorChoice::Always => true,
        ColorChoice::Never => false,
        ColorChoice::Auto => {
            if std::env::var_os("NO_COLOR").is_some() {
                return false;
            }
            if std::env::var("TERM").map(|t| t == "dumb").unwrap_or(false) {
                return false;
            }
            if std::env::var("CLICOLOR_FORCE")
                .map(|v| v == "1")
                .unwrap_or(false)
            {
                return true;
            }
            stdout_is_tty
        }
    }
}

/// Applies a palette: plain text when colors are off or the theme is mono.
#[derive(Debug, Clone, Copy)]
pub struct Styler {
    enabled: bool,
}

impl Styler {
    pub fn new(theme: Theme, color_enabled: bool) -> Self {
        Self {
            enabled: color_enabled && theme != Theme::Mono,
        }
    }

    fn paint(&self, text: &str, code: &str) -> String {
        if self.enabled {
            format!("{code}{text}\x1b[0m")
        } else {
            text.to_owned()
        }
    }

    /// Added lines/symbols (green).
    pub fn add(&self, text: &str) -> String {
        self.paint(text, "\x1b[32m")
    }

    /// Removed lines/symbols (red).
    pub fn del(&self, text: &str) -> String {
        self.paint(text, "\x1b[31m")
    }

    /// Headers (bold).
    pub fn header(&self, text: &str) -> String {
        self.paint(text, "\x1b[1m")
    }

    /// Hunk `@@` markers (cyan).
    pub fn hunk(&self, text: &str) -> String {
        self.paint(text, "\x1b[36m")
    }

    /// Relocated symbols, block moves (bright cyan).
    pub fn mv(&self, text: &str) -> String {
        self.paint(text, "\x1b[96m")
    }

    /// Renamed symbols (bright magenta).
    pub fn rename(&self, text: &str) -> String {
        self.paint(text, "\x1b[95m")
    }

    /// Signature changes (bright yellow).
    pub fn signature(&self, text: &str) -> String {
        self.paint(text, "\x1b[93m")
    }

    /// Refactor hints (yellow).
    pub fn refactor(&self, text: &str) -> String {
        self.paint(text, "\x1b[33m")
    }

    /// Metadata, line numbers, similarity (dim).
    pub fn muted(&self, text: &str) -> String {
        self.paint(text, "\x1b[2m")
    }
}

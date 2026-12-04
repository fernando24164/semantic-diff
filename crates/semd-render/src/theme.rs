//! Themes and color roles (`ARCHITECTURE.md` §7.2).
//!
//! `default` and `github-dark` use truecolor roles, `ansi` falls back to
//! 16 colors, and `mono` emits no escapes (renderers switch to ASCII tags).

/// Output palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Theme {
    /// Truecolor default palette.
    Default,
    /// GitHub-dark truecolor palette.
    GithubDark,
    /// 16-color ANSI fallback.
    Ansi,
    /// No escapes; ASCII tags in human output.
    Mono,
}

/// `--color` choice from the CLI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorChoice {
    /// Color when stdout is a TTY and `NO_COLOR` is unset.
    Auto,
    /// Always emit ANSI escapes.
    Always,
    /// Never emit ANSI escapes.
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

#[derive(Debug, Clone, Copy)]
struct Palette {
    add: &'static str,
    delete: &'static str,
    rename: &'static str,
    mv: &'static str,
    refactor: &'static str,
    signature: &'static str,
    header: &'static str,
    muted: &'static str,
    context: &'static str,
    added_word: &'static str,
    removed_word: &'static str,
}

const DEFAULT_PALETTE: Palette = Palette {
    add: "\x1b[38;2;63;185;80m",
    delete: "\x1b[38;2;248;81;73m",
    rename: "\x1b[38;2;210;168;255m",
    mv: "\x1b[38;2;121;192;255m",
    refactor: "\x1b[38;2;210;153;34m",
    signature: "\x1b[38;2;255;166;87m",
    header: "\x1b[1m\x1b[38;2;230;237;243m",
    muted: "\x1b[38;2;139;148;158m",
    context: "\x1b[38;2;110;118;129m",
    added_word: "\x1b[48;2;31;74;40m",
    removed_word: "\x1b[48;2;90;30;30m",
};

const GITHUB_DARK_PALETTE: Palette = Palette {
    add: "\x1b[38;2;86;211;100m",
    delete: "\x1b[38;2;255;123;114m",
    rename: "\x1b[38;2;210;168;255m",
    mv: "\x1b[38;2;121;192;255m",
    refactor: "\x1b[38;2;227;179;65m",
    signature: "\x1b[38;2;255;166;87m",
    header: "\x1b[1m\x1b[38;2;240;246;252m",
    muted: "\x1b[38;2;157;167;179m",
    context: "\x1b[38;2;125;133;144m",
    added_word: "\x1b[48;2;35;75;44m",
    removed_word: "\x1b[48;2;110;38;38m",
};

const ANSI_PALETTE: Palette = Palette {
    add: "\x1b[32m",
    delete: "\x1b[31m",
    rename: "\x1b[95m",
    mv: "\x1b[96m",
    refactor: "\x1b[33m",
    signature: "\x1b[93m",
    header: "\x1b[1m",
    muted: "\x1b[2m",
    context: "\x1b[2m",
    added_word: "\x1b[42m",
    removed_word: "\x1b[41m",
};

/// Applies a palette: plain text when colors are off or the theme is mono.
#[derive(Debug, Clone, Copy)]
pub struct Styler {
    enabled: bool,
    palette: Palette,
}

impl Styler {
    /// Build a styler for `theme`; mono never emits escapes.
    pub fn new(theme: Theme, color_enabled: bool) -> Self {
        let palette = match theme {
            Theme::Default => DEFAULT_PALETTE,
            Theme::GithubDark => GITHUB_DARK_PALETTE,
            Theme::Ansi => ANSI_PALETTE,
            Theme::Mono => DEFAULT_PALETTE,
        };
        Self {
            enabled: color_enabled && theme != Theme::Mono,
            palette,
        }
    }

    /// True when renderers should use ASCII tags instead of glyphs.
    pub fn mono(&self) -> bool {
        !self.enabled
    }

    fn paint(&self, text: &str, code: &str) -> String {
        if self.enabled {
            format!("{code}{text}\x1b[0m")
        } else {
            text.to_owned()
        }
    }

    /// Word highlight: background only, so the line's foreground survives.
    fn paint_word(&self, text: &str, code: &str) -> String {
        if self.enabled {
            format!("{code}{text}\x1b[49m")
        } else {
            text.to_owned()
        }
    }

    /// Added lines/symbols.
    pub fn add(&self, text: &str) -> String {
        self.paint(text, self.palette.add)
    }

    /// Removed lines/symbols.
    pub fn del(&self, text: &str) -> String {
        self.paint(text, self.palette.delete)
    }

    /// Headers.
    pub fn header(&self, text: &str) -> String {
        self.paint(text, self.palette.header)
    }

    /// Hunk `@@` markers.
    pub fn hunk(&self, text: &str) -> String {
        self.paint(text, self.palette.mv)
    }

    /// Relocated symbols, block moves.
    pub fn mv(&self, text: &str) -> String {
        self.paint(text, self.palette.mv)
    }

    /// Renamed symbols.
    pub fn rename(&self, text: &str) -> String {
        self.paint(text, self.palette.rename)
    }

    /// Signature changes.
    pub fn signature(&self, text: &str) -> String {
        self.paint(text, self.palette.signature)
    }

    /// Refactor hints.
    pub fn refactor(&self, text: &str) -> String {
        self.paint(text, self.palette.refactor)
    }

    /// Metadata, line numbers, similarity.
    pub fn muted(&self, text: &str) -> String {
        self.paint(text, self.palette.muted)
    }

    /// Context lines.
    pub fn context(&self, text: &str) -> String {
        self.paint(text, self.palette.context)
    }

    /// Word-level additions inside a changed line.
    pub fn added_word(&self, text: &str) -> String {
        self.paint_word(text, self.palette.added_word)
    }

    /// Word-level removals inside a changed line.
    pub fn removed_word(&self, text: &str) -> String {
        self.paint_word(text, self.palette.removed_word)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mono_never_emits_escapes() {
        let s = Styler::new(Theme::Mono, true);
        assert!(s.mono());
        assert!(!s.add("x").contains('\x1b'));
    }

    #[test]
    fn truecolor_and_ansi_palettes_differ() {
        let tc = Styler::new(Theme::Default, true);
        let ansi = Styler::new(Theme::Ansi, true);
        assert_ne!(tc.add("x"), ansi.add("x"));
        assert!(tc.add("x").contains("38;2;"));
        assert!(ansi.add("x").contains("\x1b[32m"));
    }
}

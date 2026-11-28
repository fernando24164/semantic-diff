//! Width handling: clamping, TTY detection, tab/control sanitizing and
//! ANSI-aware measurement, truncation and padding (`ARCHITECTURE.md` §7.3).

use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// Clamp to `[60, 200]` per `ARCHITECTURE.md` §7.3.
pub fn clamp_width(width: usize) -> usize {
    width.clamp(60, 200)
}

/// Resolve the effective width: explicit `--width`, else the TTY width,
/// else 100.
pub fn resolve_width(explicit: Option<usize>, tty_width: Option<usize>) -> usize {
    match explicit {
        Some(w) => clamp_width(w),
        None => clamp_width(tty_width.unwrap_or(100)),
    }
}

/// Display text: tabs expand to four spaces and other control characters
/// are escaped so a source file cannot move the cursor. A trailing `\r`
/// from a CRLF line is a line ending, not content, so it is dropped.
pub fn sanitize_text(text: &str) -> String {
    use std::fmt::Write as _;
    let text = text.strip_suffix('\r').unwrap_or(text);
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\t' => out.push_str("    "),
            c if c.is_control() => {
                // Cannot fail: writing to a String.
                let _ = write!(out, "\\x{:02x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out
}

/// Remove ANSI escape sequences. Used for measuring styled strings.
pub fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            // CSI: ESC [ ... final byte in 0x40..=0x7e.
            if chars.peek() == Some(&'[') {
                chars.next();
                for n in chars.by_ref() {
                    if ('@'..='~').contains(&n) {
                        break;
                    }
                }
            }
            continue;
        }
        out.push(c);
    }
    out
}

/// Visible column width, ignoring ANSI escapes.
pub fn display_width(text: &str) -> usize {
    UnicodeWidthStr::width(strip_ansi(text).as_str())
}

/// Truncate `text` to at most `max` display columns, appending `…`.
/// ANSI escapes are preserved and a reset is appended when the cut would
/// leave a style open.
pub fn truncate_to_width(text: &str, max: usize) -> String {
    if display_width(text) <= max {
        return text.to_owned();
    }
    if max == 0 {
        return String::new();
    }
    let mut out = String::new();
    let mut width = 0;
    let mut chars = text.chars().peekable();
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
        let w = UnicodeWidthChar::width(c).unwrap_or(0);
        // Reserve one column for the ellipsis.
        if width + w + 1 > max {
            break;
        }
        width += w;
        out.push(c);
    }
    out.push('…');
    if out.contains('\x1b') {
        out.push_str("\x1b[0m");
    }
    out
}

/// Pad `text` with spaces to `width` display columns. ANSI escapes do not
/// count; text already at or beyond `width` is returned unchanged.
pub fn pad_to_width(text: &str, width: usize) -> String {
    let current = display_width(text);
    if current >= width {
        return text.to_owned();
    }
    format!("{text}{}", " ".repeat(width - current))
}

/// Truncate then pad to exactly `width` display columns.
pub fn fit_to_width(text: &str, width: usize) -> String {
    pad_to_width(&truncate_to_width(text, width), width)
}

/// Column widths for the side-by-side layout: two even halves and a
/// three-column `│` separator.
pub fn split_columns(width: usize) -> (usize, usize) {
    let content = width.saturating_sub(3);
    let left = content / 2;
    (left, content - left)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ansi_sequences_do_not_count_toward_width() {
        let styled = "\x1b[32m+added\x1b[0m";
        assert_eq!(display_width(styled), 6);
        assert_eq!(truncate_to_width(styled, 6), styled);
    }

    #[test]
    fn truncation_closes_an_open_style() {
        let styled = "\x1b[31m-removed line\x1b[0m";
        let cut = truncate_to_width(styled, 8);
        assert!(cut.ends_with("\x1b[0m"), "{cut:?}");
        assert_eq!(display_width(&cut), 8);
        assert!(cut.contains('…'));
    }

    #[test]
    fn tabs_expand_and_controls_escape() {
        assert_eq!(sanitize_text("a\tb"), "a    b");
        assert_eq!(sanitize_text("a\rb"), "a\\x0db");
        assert_eq!(sanitize_text("line\r"), "line");
    }

    #[test]
    fn pad_measures_visible_text_only() {
        let styled = "\x1b[32mok\x1b[0m";
        assert_eq!(display_width(&pad_to_width(styled, 5)), 5);
    }

    #[test]
    fn columns_split_without_ragged_edge() {
        for width in [60, 80, 200] {
            let (left, right) = split_columns(width);
            assert_eq!(left + right + 3, width);
        }
    }
}

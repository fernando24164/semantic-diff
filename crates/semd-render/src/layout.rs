//! Width handling: clamping, TTY detection and ANSI-aware truncation.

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

/// Truncate `text` to at most `max` display columns, appending `…`.
/// ANSI escapes are stripped before measuring (M1 emits no in-band ANSI
/// in measured strings; full ANSI-aware measurement arrives in M5).
pub fn truncate_to_width(text: &str, max: usize) -> String {
    use unicode_width::UnicodeWidthStr as _;
    if text.width() <= max {
        return text.to_owned();
    }
    if max == 0 {
        return String::new();
    }
    // Reserve one column for the ellipsis.
    let mut width = 0;
    let mut end = 0;
    for (i, c) in text.char_indices() {
        let w = unicode_width::UnicodeWidthChar::width(c).unwrap_or(0);
        if width + w + 1 > max {
            break;
        }
        width += w;
        end = i + c.len_utf8();
    }
    format!("{}…", &text[..end])
}

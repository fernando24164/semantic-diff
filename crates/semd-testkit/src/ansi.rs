//! ANSI stripping for snapshot comparisons (~20 lines, no dependency).

/// Remove CSI escape sequences (`\x1b[...<final>`) from `s`.
pub fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\x1b' {
            out.push(c);
            continue;
        }
        // Consume the introducer and parameters up to the final byte.
        match chars.next() {
            Some('[') => {
                for c in chars.by_ref() {
                    if ('@'..='~').contains(&c) {
                        break;
                    }
                }
            }
            Some(_) => {}
            None => break,
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_colors() {
        assert_eq!(strip_ansi("\x1b[32m+added\x1b[0m plain"), "+added plain");
    }

    #[test]
    fn leaves_plain_text_alone() {
        assert_eq!(strip_ansi("@@ -1,2 +1,2 @@"), "@@ -1,2 +1,2 @@");
    }
}

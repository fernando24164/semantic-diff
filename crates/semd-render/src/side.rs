//! Side-by-side two-column rendering for raw hunks and changed symbol
//! bodies (`ARCHITECTURE.md` §7.3). Only changed lines are shown for symbol
//! details; raw hunks keep their context.

use semd_core::{DiffLine, DiffLineKind, Hunk};
use similar::{ChangeTag, TextDiff};

use crate::{
    layout::{fit_to_width, sanitize_text, split_columns, truncate_to_width},
    theme::Styler,
};

/// Render one hunk as a full-width `@@` header plus two-column rows.
pub(crate) fn render_hunk(hunk: &Hunk, styler: &Styler, width: usize) -> Vec<String> {
    let mut out = vec![truncate_to_width(
        &styler.hunk(&format!(
            "@@ -{},{} +{},{} @@",
            hunk.old_start, hunk.old_lines, hunk.new_start, hunk.new_lines
        )),
        width,
    )];
    out.extend(render_lines(&hunk.lines, styler, width));
    out
}

/// Render changed lines only (no context) as two columns.
pub(crate) fn render_changed(lines: &[DiffLine], styler: &Styler, width: usize) -> Vec<String> {
    let changed: Vec<DiffLine> = lines
        .iter()
        .filter(|line| line.kind != DiffLineKind::Context)
        .cloned()
        .collect();
    render_lines(&changed, styler, width)
}

/// Pair removed and added lines in each change run, then lay both sides out
/// in equal columns. Word-level highlights mark what changed inside a pair.
fn render_lines(lines: &[DiffLine], styler: &Styler, width: usize) -> Vec<String> {
    let (left_width, right_width) = split_columns(width);
    let mut out = Vec::new();
    for (old, new) in pair_lines(lines) {
        let (left, right) = match (old, new) {
            (Some(old), Some(_)) if old.kind == DiffLineKind::Context => {
                let text = sanitize_text(&old.text);
                (
                    styler.context(&format!("  {text}")),
                    styler.context(&format!("  {text}")),
                )
            }
            (Some(old), Some(new)) => {
                let old_text = sanitize_text(&old.text);
                let new_text = sanitize_text(&new.text);
                let (a, b) = word_diff(&old_text, &new_text, styler);
                (styler.del(&format!("-{a}")), styler.add(&format!("+{b}")))
            }
            (Some(old), None) => {
                let text = sanitize_text(&old.text);
                (styler.del(&format!("-{text}")), String::new())
            }
            (None, Some(new)) => {
                let text = sanitize_text(&new.text);
                (String::new(), styler.add(&format!("+{text}")))
            }
            (None, None) => continue,
        };
        out.push(format!(
            "{} │ {}",
            fit_to_width(&left, left_width),
            fit_to_width(&right, right_width)
        ));
    }
    out
}

/// Consecutive context lines pair with themselves; a run of changes pairs
/// the n-th removal with the n-th addition.
fn pair_lines(lines: &[DiffLine]) -> Vec<(Option<&DiffLine>, Option<&DiffLine>)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if lines[i].kind == DiffLineKind::Context {
            out.push((Some(&lines[i]), Some(&lines[i])));
            i += 1;
            continue;
        }
        let start = i;
        while i < lines.len() && lines[i].kind != DiffLineKind::Context {
            i += 1;
        }
        let run = &lines[start..i];
        let removed: Vec<&DiffLine> = run
            .iter()
            .filter(|l| l.kind == DiffLineKind::Removed)
            .collect();
        let added: Vec<&DiffLine> = run
            .iter()
            .filter(|l| l.kind == DiffLineKind::Added)
            .collect();
        for k in 0..removed.len().max(added.len()) {
            out.push((removed.get(k).copied(), added.get(k).copied()));
        }
    }
    out
}

/// Word-level diff for a paired changed line. Equal words stay plain; the
/// old side marks deletions, the new side marks insertions.
fn word_diff(old: &str, new: &str, styler: &Styler) -> (String, String) {
    let diff = TextDiff::from_words(old, new);
    let mut a = String::new();
    let mut b = String::new();
    for change in diff.iter_all_changes() {
        match change.tag() {
            ChangeTag::Equal => {
                a.push_str(change.value());
                b.push_str(change.value());
            }
            ChangeTag::Delete => a.push_str(&styler.removed_word(change.value())),
            ChangeTag::Insert => b.push_str(&styler.added_word(change.value())),
        }
    }
    (a, b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use semd_core::DiffLineKind;

    fn line(kind: DiffLineKind, text: &str) -> DiffLine {
        DiffLine {
            kind,
            old_lineno: None,
            new_lineno: None,
            text: text.into(),
        }
    }

    #[test]
    fn pairs_removals_and_additions_by_position() {
        let lines = vec![
            line(DiffLineKind::Removed, "a"),
            line(DiffLineKind::Removed, "b"),
            line(DiffLineKind::Added, "c"),
        ];
        let pairs = pair_lines(&lines);
        assert_eq!(pairs.len(), 2);
        assert_eq!(pairs[0].0.unwrap().text, "a");
        assert_eq!(pairs[0].1.unwrap().text, "c");
        assert_eq!(pairs[1].0.unwrap().text, "b");
        assert!(pairs[1].1.is_none());
    }

    #[test]
    fn rows_fit_the_requested_width_without_ansi() {
        let styler = Styler::new(crate::Theme::Mono, false);
        let lines = vec![
            line(DiffLineKind::Removed, "old_call(alpha, beta);"),
            line(DiffLineKind::Added, "new_call(alpha, gamma);"),
        ];
        for width in [60, 80, 200] {
            for row in render_lines(&lines, &styler, width) {
                assert!(crate::layout::display_width(&row) <= width, "{row:?}");
            }
        }
    }
}

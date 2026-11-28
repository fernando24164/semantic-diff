//! `--stat` renderer: totals plus per-file insertions/deletions.
//!
//! Symbol/block-move breakdowns arrive with M4/M6.

use semd_core::{AnalysisState, ChangeSet, DiffLineKind, SkipReason};

use crate::{
    layout::{sanitize_text, truncate_to_width},
    theme::Styler,
    RenderError, RenderOptions,
};

/// Render the `--stat` summary.
pub fn render_stat(
    cs: &ChangeSet,
    opts: &RenderOptions,
    out: &mut dyn std::io::Write,
) -> Result<(), RenderError> {
    let styler = Styler::new(opts.theme, opts.color_enabled);
    let s = &cs.summary;
    let files_word = if s.files_changed == 1 {
        "file"
    } else {
        "files"
    };
    writeln!(
        out,
        "{}",
        styler.header(&format!(
            "{} {files_word} changed, {} insertions(+), {} deletions(-)",
            s.files_changed, s.lines_added, s.lines_removed
        ))
    )?;
    for file in &cs.files {
        let (added, removed) = file_counts(file);
        // Renames show the move arrow; otherwise the surviving side's path.
        let path = match (&file.old, &file.new) {
            (Some(old), Some(new)) if old.path != new.path => {
                format!("{} => {}", old.path, new.path)
            }
            _ => file
                .new
                .as_ref()
                .or(file.old.as_ref())
                .map(|r| r.path.0.clone())
                .or_else(|| {
                    file.warnings
                        .iter()
                        .find_map(|w| w.path.as_ref().map(|p| p.0.clone()))
                })
                .unwrap_or_else(|| "<unknown>".to_owned()),
        };
        let path = sanitize_text(&path);
        let note = match &file.analysis {
            AnalysisState::Skipped {
                reason: SkipReason::NonUtf8Path,
            } => " (skipped: non-UTF-8 path)",
            AnalysisState::Skipped {
                reason: SkipReason::LfsPointer,
            } => " (skipped: lfs pointer)",
            _ => "",
        };
        // Files without content changes (binary, submodules, mode changes)
        // report a bare zero instead of a meaningless histogram.
        let row = if added + removed == 0 {
            format!("{path} | 0{note}")
        } else {
            format!(
                "{path} | {added} +{added}, -{removed} {}{note}",
                mini_graph(added, removed)
            )
        };
        writeln!(out, "{}", truncate_to_width(&row, opts.width))?;
    }
    Ok(())
}

fn file_counts(file: &semd_core::FileChange) -> (u32, u32) {
    let mut added = 0;
    let mut removed = 0;
    for h in &file.hunks {
        for l in &h.lines {
            match l.kind {
                DiffLineKind::Added => added += 1,
                DiffLineKind::Removed => removed += 1,
                DiffLineKind::Context => {}
            }
        }
    }
    (added, removed)
}

/// Tiny `+++/---` histogram scaled to the change size. A file with only
/// deletions gets no `+` at all.
fn mini_graph(added: u32, removed: u32) -> String {
    let total = (added + removed).min(20) as usize;
    if total == 0 {
        return String::new();
    }
    let plus = if added == 0 {
        0
    } else {
        ((added as usize * total) / (added + removed) as usize).max(1)
    };
    format!("{}{}", "+".repeat(plus), "-".repeat(total - plus))
}

#[cfg(test)]
mod tests {
    use super::mini_graph;

    #[test]
    fn deletion_only_file_draws_no_plus() {
        assert_eq!(mini_graph(0, 1), "-");
        assert_eq!(mini_graph(0, 20), "--------------------");
    }

    #[test]
    fn addition_only_file_draws_no_minus() {
        assert_eq!(mini_graph(1, 0), "+");
        assert_eq!(mini_graph(20, 0), "++++++++++++++++++++");
    }

    #[test]
    fn mixed_change_keeps_at_least_one_plus() {
        assert_eq!(mini_graph(1, 4), "+----");
    }
}

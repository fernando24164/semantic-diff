//! Raw unified renderer: a colorized `git diff` with our file headers.
//!
//! M1 limitation: file modes are not tracked in the v1 JSON contract, so
//! mode-only changes render as a header with no hunks.

use semd_core::{AnalysisState, ChangeSet, FileChange, SkipReason};

use crate::{
    layout::{sanitize_text, truncate_to_width},
    side,
    theme::Styler,
    RenderError, RenderOptions,
};

/// Render `cs` as a unified diff (or two columns with `--side-by-side`).
pub fn render_raw(
    cs: &ChangeSet,
    opts: &RenderOptions,
    out: &mut dyn std::io::Write,
) -> Result<(), RenderError> {
    let styler = Styler::new(opts.theme, opts.color_enabled);
    for file in &cs.files {
        for line in raw_file_lines(file, &styler, opts) {
            writeln!(out, "{line}")?;
        }
    }
    Ok(())
}

fn raw_file_lines(file: &FileChange, styler: &Styler, opts: &RenderOptions) -> Vec<String> {
    let width = opts.width;
    let (a_side, b_side) = sides(file);
    let mut out = vec![truncate_to_width(
        &styler.header(&format!("diff --git {a_side} {b_side}")),
        width,
    )];
    // Rename/move headers, git-style.
    if let Some((old, new, sim)) = rename_of(file) {
        out.push(truncate_to_width(
            &format!("similarity index {}%", (sim * 100.0).round() as u32),
            width,
        ));
        out.push(truncate_to_width(&format!("rename from {old}"), width));
        out.push(truncate_to_width(&format!("rename to {new}"), width));
    }

    // Binary files: git-style notice, no hunks.
    if matches!(
        file.analysis,
        AnalysisState::Skipped {
            reason: SkipReason::Binary
        }
    ) {
        out.push(truncate_to_width(
            &format!("Binary files {a_side} and {b_side} differ"),
            width,
        ));
        return out;
    }
    // Submodules: entry without content.
    if matches!(
        file.analysis,
        AnalysisState::Skipped {
            reason: SkipReason::Submodule
        }
    ) {
        out.push(truncate_to_width(
            &format!("Submodule {b_side} differs (content not shown)"),
            width,
        ));
        return out;
    }
    // Failed reads: header plus the reason, never silent.
    if let AnalysisState::Failed { message } = &file.analysis {
        out.push(truncate_to_width(
            &format!("semd: cannot show content: {}", sanitize_text(message)),
            width,
        ));
        return out;
    }
    // Too-large files: header plus the recorded reason.
    if matches!(
        file.analysis,
        AnalysisState::Skipped {
            reason: SkipReason::TooLarge
        }
    ) {
        out.push(truncate_to_width(
            "semd: file skipped (too large); see --json warnings",
            width,
        ));
        return out;
    }
    // Skips with no content to show: state the reason instead of empty headers.
    if let AnalysisState::Skipped { reason } = &file.analysis {
        if matches!(reason, SkipReason::NonUtf8Path | SkipReason::LfsPointer) {
            let message = file
                .warnings
                .first()
                .map_or("content not shown", |warning| warning.message.as_str());
            out.push(truncate_to_width(
                &format!("semd: {}", sanitize_text(message)),
                width,
            ));
            return out;
        }
    }

    out.push(truncate_to_width(&format!("--- {a_side}"), width));
    out.push(truncate_to_width(&format!("+++ {b_side}"), width));
    if opts.summary_only {
        return out;
    }
    for hunk in &file.hunks {
        if opts.side_by_side {
            out.extend(side::render_hunk(hunk, styler, width));
        } else {
            out.extend(format_hunk(hunk, styler, width));
        }
    }
    out
}

/// Unified hunk lines (`@@` header plus ` `/`+`/`-` rows), shared with the
/// semantic renderer's loose-hunk section.
pub(crate) fn format_hunk(hunk: &semd_core::Hunk, styler: &Styler, width: usize) -> Vec<String> {
    let mut out = vec![truncate_to_width(
        &styler.hunk(&format!(
            "@@ -{},{} +{},{} @@",
            hunk.old_start, hunk.old_lines, hunk.new_start, hunk.new_lines
        )),
        width,
    )];
    for line in &hunk.lines {
        let text = truncate_to_width(&sanitize_text(&line.text), width.saturating_sub(1));
        match line.kind {
            semd_core::DiffLineKind::Context => out.push(format!(" {text}")),
            semd_core::DiffLineKind::Added => out.push(styler.add(&format!("+{text}"))),
            semd_core::DiffLineKind::Removed => out.push(styler.del(&format!("-{text}"))),
        }
    }
    out
}

/// `a/old` / `b/new` labels, `/dev/null` for absent sides. Warning paths
/// are only a last resort when both refs are missing (failed reads).
fn sides(file: &FileChange) -> (String, String) {
    match (&file.old, &file.new) {
        (Some(old), Some(new)) => (
            format!("a/{}", sanitize_text(&old.path.0)),
            format!("b/{}", sanitize_text(&new.path.0)),
        ),
        (Some(old), None) => (
            format!("a/{}", sanitize_text(&old.path.0)),
            "/dev/null".to_owned(),
        ),
        (None, Some(new)) => (
            "/dev/null".to_owned(),
            format!("b/{}", sanitize_text(&new.path.0)),
        ),
        (None, None) => {
            let p = sanitize_text(&fallback(file).unwrap_or_else(|| "<unknown>".to_owned()));
            (format!("a/{p}"), format!("b/{p}"))
        }
    }
}

fn fallback(file: &FileChange) -> Option<String> {
    file.warnings
        .iter()
        .find_map(|w| w.path.as_ref().map(|p| p.0.clone()))
}

/// Old path, new path and similarity for rename-like statuses.
fn rename_of(file: &FileChange) -> Option<(String, String, f32)> {
    let sim = match file.status {
        semd_core::FileStatus::Renamed { similarity } => similarity,
        semd_core::FileStatus::Moved { similarity } => similarity,
        semd_core::FileStatus::RenamedAndMoved { similarity } => similarity,
        _ => return None,
    };
    let old = sanitize_text(&file.old.as_ref()?.path.0);
    let new = sanitize_text(&file.new.as_ref()?.path.0);
    Some((old, new, sim))
}

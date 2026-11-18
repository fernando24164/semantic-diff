//! Raw unified renderer: a colorized `git diff` with our file headers.
//!
//! M1 limitation: file modes are not tracked in the v1 JSON contract, so
//! mode-only changes render as a header with no hunks.

use semd_core::{AnalysisState, ChangeSet, FileChange, SkipReason};

use crate::{layout::truncate_to_width, theme::Styler, RenderError, RenderOptions};

/// Render `cs` as a unified diff.
pub fn render_raw(
    cs: &ChangeSet,
    opts: &RenderOptions,
    out: &mut dyn std::io::Write,
) -> Result<(), RenderError> {
    let styler = Styler::new(opts.theme, opts.color_enabled);
    for file in &cs.files {
        for line in raw_file_lines(file, &styler, opts.width) {
            writeln!(out, "{line}")?;
        }
    }
    Ok(())
}

fn raw_file_lines(file: &FileChange, styler: &Styler, width: usize) -> Vec<String> {
    let (a_side, b_side) = sides(file);
    let mut out = vec![styler.header(&format!("diff --git {a_side} {b_side}"))];
    // Rename/move headers, git-style.
    if let Some((old, new, sim)) = rename_of(file) {
        out.push(format!(
            "similarity index {}%",
            (sim * 100.0).round() as u32
        ));
        out.push(format!("rename from {old}"));
        out.push(format!("rename to {new}"));
    }

    // Binary files: git-style notice, no hunks.
    if matches!(
        file.analysis,
        AnalysisState::Skipped {
            reason: SkipReason::Binary
        }
    ) {
        out.push(format!("Binary files {a_side} and {b_side} differ"));
        return out;
    }
    // Submodules: entry without content.
    if matches!(
        file.analysis,
        AnalysisState::Skipped {
            reason: SkipReason::Submodule
        }
    ) {
        out.push(format!("Submodule {b_side} differs (content not shown)"));
        return out;
    }
    // Failed reads: header plus the reason, never silent.
    if let AnalysisState::Failed { message } = &file.analysis {
        out.push(format!("semd: cannot show content: {message}"));
        return out;
    }
    // Too-large files: header plus the recorded reason.
    if matches!(
        file.analysis,
        AnalysisState::Skipped {
            reason: SkipReason::TooLarge
        }
    ) {
        out.push("semd: file skipped (too large); see --json warnings".to_owned());
        return out;
    }

    out.push(format!("--- {a_side}"));
    out.push(format!("+++ {b_side}"));
    for hunk in &file.hunks {
        out.push(styler.hunk(&format!(
            "@@ -{},{} +{},{} @@",
            hunk.old_start, hunk.old_lines, hunk.new_start, hunk.new_lines
        )));
        for line in &hunk.lines {
            let text = truncate_to_width(&line.text, width);
            match line.kind {
                semd_core::DiffLineKind::Context => out.push(format!(" {text}")),
                semd_core::DiffLineKind::Added => out.push(styler.add(&format!("+{text}"))),
                semd_core::DiffLineKind::Removed => out.push(styler.del(&format!("-{text}"))),
            }
        }
    }
    out
}

/// `a/old` / `b/new` labels, falling back to warning paths and `/dev/null`.
fn sides(file: &FileChange) -> (String, String) {
    let old = file
        .old
        .as_ref()
        .map(|r| format!("a/{}", r.path))
        .or_else(|| fallback(file).map(|p| format!("a/{p}")))
        .unwrap_or_else(|| "/dev/null".to_owned());
    let new = file
        .new
        .as_ref()
        .map(|r| format!("b/{}", r.path))
        .or_else(|| fallback(file).map(|p| format!("b/{p}")))
        .unwrap_or_else(|| "/dev/null".to_owned());
    (old, new)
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
    let old = file.old.as_ref()?.path.0.clone();
    let new = file.new.as_ref()?.path.0.clone();
    Some((old, new, sim))
}

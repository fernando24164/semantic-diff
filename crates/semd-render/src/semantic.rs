//! Semantic renderer: header, legend, grouped files, symbol rows, loose
//! hunks (`ARCHITECTURE.md` §7.1).
//!
//! Glyphs are used in color themes; `--theme mono` (or color disabled)
//! switches to ASCII tags: `[+] [-] [r] [>] [s] [~] [=] [o] [x]`.

use semd_core::{
    BlockMove, ChangeSet, DiffLineKind, FileChange, LineSpan, RefactorHint, SymbolDelta,
};

use crate::{
    layout::{sanitize_text, truncate_to_width},
    raw::format_hunk,
    side,
    theme::Styler,
    RenderError, RenderOptions, SortOrder,
};

/// Render the `--mode semantic` view.
pub fn render_semantic(
    cs: &ChangeSet,
    opts: &RenderOptions,
    out: &mut dyn std::io::Write,
) -> Result<(), RenderError> {
    let styler = Styler::new(opts.theme, opts.color_enabled);
    for line in header_lines(cs, opts, &styler) {
        writeln!(out, "{line}")?;
    }
    for file in ordered_files(cs, opts.sort) {
        writeln!(out)?;
        for line in file_lines(file, opts, &styler) {
            writeln!(out, "{line}")?;
        }
    }
    Ok(())
}

/// `--sort status` keeps the analysis order (structural changes first);
/// `--sort path` reorders by head path.
fn ordered_files(cs: &ChangeSet, sort: SortOrder) -> Vec<&FileChange> {
    let mut files: Vec<&FileChange> = cs.files.iter().collect();
    if sort == SortOrder::Path {
        files.sort_by(|a, b| file_path(a).cmp(file_path(b)));
    }
    files
}

fn file_path(file: &FileChange) -> &str {
    file.new
        .as_ref()
        .or(file.old.as_ref())
        .map(|r| r.path.0.as_str())
        .unwrap_or("")
}

fn header_lines(cs: &ChangeSet, opts: &RenderOptions, styler: &Styler) -> Vec<String> {
    let mut out = Vec::new();
    // Human header shows short SHAs; JSON keeps the full ids.
    let mut title = format!(
        "  semantic diff  {}...{}",
        short_spec(&cs.base.spec),
        short_spec(&cs.head.spec)
    );
    if cs.base.spec.ends_with(" (merge-base)") {
        if let Some(commit) = cs.base.commit {
            title.push_str(&format!("   (merge-base {})", &commit.to_string()[..7]));
        }
    }
    out.push(truncate_to_width(
        &styler.header(&sanitize_text(&title)),
        opts.width,
    ));
    let s = &cs.summary;
    out.push(truncate_to_width(
        &format!(
            "  {} changed   +{} -{}",
            files_word(s.files_changed),
            s.lines_added,
            s.lines_removed
        ),
        opts.width,
    ));
    out.push(truncate_to_width(
        &format!(
            "  files:   {}",
            counts(&[
                (s.files.moved, "moved", "moved"),
                (s.files.renamed, "renamed", "renamed"),
                (s.files.added, "added", "added"),
                (s.files.deleted, "deleted", "deleted"),
                (s.files.modified, "modified", "modified"),
            ])
        ),
        opts.width,
    ));
    out.push(truncate_to_width(
        &format!(
            "  symbols: {}",
            counts(&[
                (s.symbols.relocated, "relocated", "relocated"),
                (s.symbols.renamed, "renamed", "renamed"),
                (
                    s.symbols.signature_changed,
                    "signature change",
                    "signature changes"
                ),
                (s.symbols.body_changed, "body edit", "body edits"),
                (s.symbols.reformatted, "reformatted", "reformatted"),
                (s.symbols.reordered, "reordered", "reordered"),
                (s.symbols.added, "added", "added"),
                (s.symbols.removed, "removed", "removed"),
            ])
        ),
        opts.width,
    ));
    if s.block_moves > 0 {
        out.push(truncate_to_width(
            &format!("  block moves: {}", s.block_moves),
            opts.width,
        ));
    }
    if opts.legend {
        out.extend(
            legend_lines(styler.mono())
                .into_iter()
                .map(|line| truncate_to_width(&line, opts.width)),
        );
    }
    for warning in &cs.warnings {
        out.push(format!(
            "  ! {}",
            truncate_to_width(
                &sanitize_text(&warning.message),
                opts.width.saturating_sub(4)
            )
        ));
    }
    out
}

fn legend_lines(mono: bool) -> Vec<String> {
    if mono {
        vec![
            "  [+] added      [-] removed     [r] renamed      [>] moved".into(),
            "  [~] body       [s] signature   [=] reformatted  [x] extracted    [i] inlined".into(),
        ]
    } else {
        vec![
            "  +  added      −  removed     ✎  renamed      ⇄  moved".into(),
            "  ~  body       λ  signature   ≈  reformatted  ⤴  extracted    ⤵  inlined".into(),
        ]
    }
}

fn files_word(n: u32) -> String {
    if n == 1 {
        "1 file".into()
    } else {
        format!("{n} files")
    }
}

fn counts(parts: &[(u32, &str, &str)]) -> String {
    let present: Vec<String> = parts
        .iter()
        .filter(|(n, _, _)| *n > 0)
        .map(|(n, singular, plural)| {
            if *n == 1 {
                format!("1 {singular}")
            } else {
                format!("{n} {plural}")
            }
        })
        .collect();
    if present.is_empty() {
        "no changes".into()
    } else {
        present.join(" · ")
    }
}

fn file_lines(file: &FileChange, opts: &RenderOptions, styler: &Styler) -> Vec<String> {
    let mut out = Vec::new();
    out.push(file_header(file, styler, opts.width));
    match &file.analysis {
        semd_core::AnalysisState::Skipped { reason } => {
            out.push(format!("  (analysis skipped: {})", skip_reason(reason)));
        }
        semd_core::AnalysisState::Failed { message } => {
            out.push(truncate_to_width(
                &format!("  (analysis failed: {})", sanitize_text(message)),
                opts.width,
            ));
        }
        semd_core::AnalysisState::Analyzed => {}
    }
    for w in &file.warnings {
        out.push(format!(
            "  ! {}",
            truncate_to_width(&sanitize_text(&w.message), opts.width.saturating_sub(4))
        ));
    }

    const COLLAPSE_AFTER: usize = 30;
    let limit = if opts.expanded {
        file.symbols.len()
    } else {
        file.symbols.len().min(COLLAPSE_AFTER)
    };
    for delta in file.symbols.iter().take(limit) {
        out.push(symbol_row(delta, styler, opts.width));
        if opts.side_by_side && !opts.summary_only {
            out.extend(symbol_detail(
                file,
                delta,
                styler,
                opts.width.saturating_sub(4),
            ));
        }
    }
    if limit < file.symbols.len() {
        out.push(format!(
            "  … +{} more (--expanded)",
            file.symbols.len() - limit
        ));
    }

    for block in &file.block_moves {
        out.push(block_move_row(block, styler, opts.width));
    }

    for hunk in loose_hunks(file) {
        if opts.summary_only {
            break;
        }
        let inner = opts.width.saturating_sub(2);
        if opts.side_by_side {
            out.extend(
                side::render_hunk(hunk, styler, inner)
                    .into_iter()
                    .map(|l| format!("  {l}")),
            );
        } else {
            out.extend(
                format_hunk(hunk, styler, inner)
                    .into_iter()
                    .map(|l| format!("  {l}")),
            );
        }
    }
    out
}

fn file_header(file: &FileChange, styler: &Styler, width: usize) -> String {
    let mono = styler.mono();
    let arrow = if mono { "->" } else { "→" };
    let label = match (&file.old, &file.new) {
        (Some(old), Some(new)) if old.path != new.path => {
            format!("{} {arrow} {}", old.path, new.path)
        }
        (Some(old), _) => old.path.to_string(),
        (None, Some(new)) => new.path.to_string(),
        (None, None) => file
            .warnings
            .iter()
            .find_map(|warning| warning.path.as_ref().map(|path| path.0.clone()))
            .unwrap_or_else(|| "<unknown>".into()),
    };
    let status = match file.status {
        semd_core::FileStatus::Added => "added".to_owned(),
        semd_core::FileStatus::Deleted => "deleted".into(),
        semd_core::FileStatus::Modified => "modified".into(),
        semd_core::FileStatus::Renamed { similarity } => {
            format!("renamed · {}% similar", pct(similarity))
        }
        semd_core::FileStatus::Moved { similarity } => {
            format!("moved · {}% similar", pct(similarity))
        }
        semd_core::FileStatus::RenamedAndMoved { similarity } => {
            format!("renamed+moved · {}% similar", pct(similarity))
        }
    };
    let label = sanitize_text(&label);
    let line = truncate_to_width(&format!("  {label}   {status}"), width);
    match file.status {
        semd_core::FileStatus::Added => styler.add(&line),
        semd_core::FileStatus::Deleted => styler.del(&line),
        semd_core::FileStatus::Modified => line,
        semd_core::FileStatus::Renamed { .. } => styler.rename(&line),
        semd_core::FileStatus::Moved { .. } => styler.mv(&line),
        semd_core::FileStatus::RenamedAndMoved { .. } => styler.rename(&line),
    }
}

fn pct(v: f32) -> u32 {
    (v * 100.0).round() as u32
}

/// Shorten 40-hex SHAs for the human header (JSON keeps full ids).
fn short_spec(spec: &str) -> &str {
    if spec.len() == 40 && spec.bytes().all(|b| b.is_ascii_hexdigit()) {
        &spec[..7]
    } else {
        spec
    }
}

fn skip_reason(reason: &semd_core::SkipReason) -> &'static str {
    match reason {
        semd_core::SkipReason::Binary => "binary",
        semd_core::SkipReason::UnsupportedLanguage => "unsupported language",
        semd_core::SkipReason::TooLarge => "too large",
        semd_core::SkipReason::Submodule => "submodule",
        semd_core::SkipReason::LfsPointer => "lfs pointer",
        semd_core::SkipReason::NonUtf8Path => "non-UTF-8 path",
    }
}

/// Changed raw-diff lines that touch the symbol's spans, laid out in two
/// columns (`--side-by-side`). Renames with unchanged bodies render nothing.
fn symbol_detail(
    file: &FileChange,
    delta: &SymbolDelta,
    styler: &Styler,
    width: usize,
) -> Vec<String> {
    let Some(location) = &delta.location else {
        return Vec::new();
    };
    let mut lines = Vec::new();
    for hunk in &file.hunks {
        for line in &hunk.lines {
            let inside = match line.kind {
                DiffLineKind::Context => false,
                DiffLineKind::Removed => in_span(line.old_lineno, location.from_span),
                DiffLineKind::Added => in_span(line.new_lineno, location.to_span),
            };
            if inside {
                lines.push(line.clone());
            }
        }
    }
    if lines.is_empty() {
        return Vec::new();
    }
    side::render_changed(&lines, styler, width)
        .into_iter()
        .map(|line| format!("    {line}"))
        .collect()
}

fn in_span(lineno: Option<u32>, span: LineSpan) -> bool {
    lineno.is_some_and(|line| line >= span.start && line <= span.end)
}

/// One row per composable delta.
fn symbol_row(d: &SymbolDelta, styler: &Styler, width: usize) -> String {
    let mono = styler.mono();
    let name = d.name.as_ref();
    let renamed = name.is_some_and(|n| n.from != n.to);
    let relocated = d
        .location
        .as_ref()
        .is_some_and(|l| l.from_path != l.to_path);
    let display = match (renamed, name) {
        (true, Some(n)) => {
            if mono {
                format!("{} -> {}", n.from, n.to)
            } else {
                format!("{} → {}", n.from, n.to)
            }
        }
        _ => name.map(|n| n.to.clone()).unwrap_or_else(|| "?".into()),
    };
    let display = sanitize_text(&display);
    let mut kinds: Vec<&str> = Vec::new();
    if d.old.is_none() {
        kinds.push("added");
    } else if d.new.is_none() {
        kinds.push("removed");
    }
    if renamed {
        kinds.push("renamed");
    }
    if relocated {
        kinds.push("relocated");
    }
    if d.signature.is_some() {
        kinds.push("signature");
    }
    if d.body.is_some() {
        kinds.push("body");
    }
    if d.reformatted {
        kinds.push("reformatted");
    }
    if d.order.is_some() {
        kinds.push("reordered");
    }
    if !d.refactor.is_empty() {
        kinds.push("refactor");
    }
    if kinds.is_empty() {
        kinds.push("unchanged");
    }
    let tag = row_tag(d, mono);
    let mut detail = String::new();
    if !d.refactor.is_empty() {
        detail = refactor_detail(d);
    } else if let Some(b) = &d.body {
        detail = format!(
            "+{} -{} · {}% similar",
            added_of(d),
            removed_of(d),
            pct(b.similarity)
        );
    } else if let Some(s) = &d.signature {
        detail = format!(
            "{} -> {}",
            truncate_to_width(&s.from, 40),
            truncate_to_width(&s.to, 40)
        );
    } else if relocated {
        if let Some(l) = &d.location {
            detail = format!(
                "{}:{}-{} -> {}:{}-{}",
                l.from_path,
                l.from_span.start,
                l.from_span.end,
                l.to_path,
                l.to_span.start,
                l.to_span.end
            );
        }
    } else if d.old.is_none() || d.new.is_none() {
        if let Some(l) = &d.location {
            let span = if d.old.is_none() {
                &l.to_span
            } else {
                &l.from_span
            };
            detail = if span.end == span.start {
                "1 line".into()
            } else {
                format!("{} lines", span.end - span.start + 1)
            };
        }
    } else if renamed || relocated {
        detail = "body unchanged".into();
    }
    let detail = sanitize_text(&detail);
    let label = kinds.join("+");
    let row = format!("  {tag} {display}   {label}  {detail}");
    let row = truncate_to_width(row.trim_end(), width);
    if d.old.is_none() {
        styler.add(&row)
    } else if d.new.is_none() {
        styler.del(&row)
    } else if renamed {
        styler.rename(&row)
    } else if relocated {
        styler.mv(&row)
    } else if d.signature.is_some() {
        styler.signature(&row)
    } else if d.body.is_some() {
        row
    } else {
        styler.muted(&row)
    }
}

/// One row per block move: both endpoints, attached to the destination.
fn block_move_row(block: &BlockMove, styler: &Styler, width: usize) -> String {
    let mono = styler.mono();
    let arrow = if mono { "->" } else { "→" };
    let tag = if mono { "[>]" } else { "⇄" };
    let word = if block.lines == 1 { "line" } else { "lines" };
    let row = format!(
        "  {tag} {} {word} moved  {}:{}-{} {arrow} {}:{}-{}",
        block.lines,
        block.from.path,
        block.from.span.start,
        block.from.span.end,
        block.to.path,
        block.to.span.start,
        block.to.span.end
    );
    let row = sanitize_text(&row);
    let row = truncate_to_width(row.trim_end(), width);
    styler.mv(&row)
}

/// Human annotation for the hints attached to a row.
fn refactor_detail(d: &SymbolDelta) -> String {
    let mut parts = Vec::new();
    for hint in &d.refactor {
        match hint {
            RefactorHint::Extract { from, coverage, .. } => {
                parts.push(format!(
                    "extracted from {} ({}%)",
                    hint_names(from),
                    pct(*coverage)
                ));
            }
            RefactorHint::Inline { into, coverage, .. } => {
                parts.push(format!(
                    "inlined into {} ({}%)",
                    hint_names(into),
                    pct(*coverage)
                ));
            }
            RefactorHint::Wrapper { wraps, confidence } => {
                parts.push(format!("wraps {} ({}%)", ref_name(wraps), pct(*confidence)));
            }
        }
    }
    parts.join(" · ")
}

fn hint_names(refs: &[semd_core::SymbolRef]) -> String {
    refs.iter().map(ref_name).collect::<Vec<_>>().join(", ")
}

fn ref_name(reference: &semd_core::SymbolRef) -> String {
    if reference.name.is_empty() {
        format!("{}:{}", reference.path, reference.id.0)
    } else {
        reference.name.clone()
    }
}

fn added_of(d: &SymbolDelta) -> u32 {
    d.body.as_ref().map(|b| b.added_lines).unwrap_or(0)
}

fn removed_of(d: &SymbolDelta) -> u32 {
    d.body.as_ref().map(|b| b.removed_lines).unwrap_or(0)
}

fn row_tag(d: &SymbolDelta, mono: bool) -> String {
    let glyph = if d.old.is_none() {
        "+"
    } else if d.new.is_none() {
        if mono {
            "-"
        } else {
            "−"
        }
    } else if d.name.as_ref().is_some_and(|n| n.from != n.to) {
        if mono {
            "[r]"
        } else {
            "✎"
        }
    } else if d
        .location
        .as_ref()
        .is_some_and(|l| l.from_path != l.to_path)
    {
        if mono {
            "[>]"
        } else {
            "⇄"
        }
    } else if d.signature.is_some() {
        if mono {
            "[s]"
        } else {
            "λ"
        }
    } else if d.body.is_some() {
        if mono {
            "[~]"
        } else {
            "~"
        }
    } else if d.reformatted {
        if mono {
            "[=]"
        } else {
            "≈"
        }
    } else if d.order.is_some() {
        if mono {
            "[o]"
        } else {
            "○"
        }
    } else if d
        .refactor
        .iter()
        .any(|hint| matches!(hint, RefactorHint::Inline { .. }))
    {
        if mono {
            "[i]"
        } else {
            "⤵"
        }
    } else if !d.refactor.is_empty() {
        if mono {
            "[x]"
        } else {
            "⤴"
        }
    } else {
        " "
    };
    if mono && (glyph == "+" || glyph == "-") {
        format!("[{glyph}]")
    } else {
        glyph.into()
    }
}

/// Hunks with at least one changed line outside every symbol span on that
/// side. Context alone never makes a hunk loose.
fn loose_hunks(file: &FileChange) -> Vec<&semd_core::Hunk> {
    let spans: Vec<(LineSpan, LineSpan)> = file
        .symbols
        .iter()
        .filter_map(|d| d.location.as_ref().map(|l| (l.from_span, l.to_span)))
        .collect();
    if spans.is_empty() {
        return file.hunks.iter().collect();
    }
    file.hunks
        .iter()
        .filter(|h| {
            h.lines.iter().any(|line| match line.kind {
                DiffLineKind::Added => {
                    outside_spans(line.new_lineno, spans.iter().map(|(_, to)| to))
                }
                DiffLineKind::Removed => {
                    outside_spans(line.old_lineno, spans.iter().map(|(from, _)| from))
                }
                DiffLineKind::Context => false,
            })
        })
        .collect()
}

fn outside_spans<'a>(line: Option<u32>, mut spans: impl Iterator<Item = &'a LineSpan>) -> bool {
    let Some(line) = line else {
        return true;
    };
    !spans.any(|span| line >= span.start && line <= span.end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legend_has_mono_and_color_forms() {
        assert!(legend_lines(true)[0].contains("[+]"));
        assert!(legend_lines(false)[0].contains('+'));
    }

    #[test]
    fn short_spec_only_shortens_hex_shas() {
        assert_eq!(
            short_spec("0123456789abcdef0123456789abcdef01234567"),
            "0123456"
        );
        assert_eq!(short_spec("main"), "main");
    }
}

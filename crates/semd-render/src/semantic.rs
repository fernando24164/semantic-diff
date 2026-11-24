//! Semantic renderer: header, grouped files, symbol rows, loose hunks.
//!
//! M4 minimal view. Glyphs in color themes, ASCII tags with `--theme mono`
//! (the mono tags are part of the M5 contract: `[+] [-] [~] [>] [r] [s]
//! [=] [o]`). No legend yet (M5).

use semd_core::{ChangeSet, FileChange, SymbolDelta};

use crate::{
    layout::truncate_to_width, raw::format_hunk, theme::Styler, RenderError, RenderOptions,
};

/// Render the `--mode semantic` view.
pub fn render_semantic(
    cs: &ChangeSet,
    opts: &RenderOptions,
    out: &mut dyn std::io::Write,
) -> Result<(), RenderError> {
    let styler = Styler::new(opts.theme, opts.color_enabled);
    let mono = !opts.color_enabled || opts.theme == crate::Theme::Mono;
    for line in header_lines(cs, &styler) {
        writeln!(out, "{line}")?;
    }
    for file in &cs.files {
        for line in file_lines(file, &styler, mono, opts.width) {
            writeln!(out, "{line}")?;
        }
    }
    Ok(())
}

fn header_lines(cs: &ChangeSet, styler: &Styler) -> Vec<String> {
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
    out.push(styler.header(&title));
    let s = &cs.summary;
    out.push(format!(
        "  {} changed   +{} -{}",
        files_word(s.files_changed),
        s.lines_added,
        s.lines_removed
    ));
    out.push(format!(
        "  files:   {}",
        counts(&[
            (s.files.moved, "moved", "moved"),
            (s.files.renamed, "renamed", "renamed"),
            (s.files.added, "added", "added"),
            (s.files.deleted, "deleted", "deleted"),
            (s.files.modified, "modified", "modified"),
        ])
    ));
    out.push(format!(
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
            (s.symbols.added, "added", "added"),
            (s.symbols.removed, "removed", "removed"),
        ])
    ));
    out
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

fn file_lines(file: &FileChange, styler: &Styler, mono: bool, width: usize) -> Vec<String> {
    let mut out = Vec::new();
    out.push(file_header(file, styler, mono));
    match &file.analysis {
        semd_core::AnalysisState::Skipped { reason } => {
            out.push(format!("  (analysis skipped: {})", skip_reason(reason)));
        }
        semd_core::AnalysisState::Failed { message } => {
            out.push(format!("  (analysis failed: {message})"));
        }
        semd_core::AnalysisState::Analyzed => {}
    }
    for w in &file.warnings {
        out.push(format!("  ! {}", truncate_to_width(&w.message, width)));
    }
    for delta in &file.symbols {
        out.push(symbol_row(delta, styler, mono, width));
    }
    let loose = loose_hunks(file);
    for hunk in loose {
        out.extend(
            format_hunk(hunk, styler, width)
                .into_iter()
                .map(|l| format!("  {l}")),
        );
    }
    out
}

fn file_header(file: &FileChange, styler: &Styler, mono: bool) -> String {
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
    let line = format!("  {label}   {status}");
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

/// One row per composable delta.
fn symbol_row(d: &SymbolDelta, styler: &Styler, mono: bool, width: usize) -> String {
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
    if kinds.is_empty() {
        kinds.push("unchanged");
    }
    let tag = row_tag(d, mono);
    let mut detail = String::new();
    if let Some(b) = &d.body {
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
    let spans: Vec<(semd_core::LineSpan, semd_core::LineSpan)> = file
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
                semd_core::DiffLineKind::Added => {
                    outside_spans(line.new_lineno, spans.iter().map(|(_, to)| to))
                }
                semd_core::DiffLineKind::Removed => {
                    outside_spans(line.old_lineno, spans.iter().map(|(from, _)| from))
                }
                semd_core::DiffLineKind::Context => false,
            })
        })
        .collect()
}

fn outside_spans<'a>(
    line: Option<u32>,
    mut spans: impl Iterator<Item = &'a semd_core::LineSpan>,
) -> bool {
    let Some(line) = line else {
        return true;
    };
    !spans.any(|span| line >= span.start && line <= span.end)
}

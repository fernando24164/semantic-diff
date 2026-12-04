//! The analysis pipeline: parse in parallel, then match deterministically.
//!
//! ```text
//! RawDiff { base, head, files: [FileInput { change, old_text, new_text }] }
//!   → rayon: files::prepare (admission + tree-sitter)
//!   → symbols::match_files (within-file, then cross-file)
//!   → sort files (status group, path), summarize → ChangeSet
//! ```

use rayon::prelude::*;
use semd_core::{ChangeSet, FileStatus, Revision, Summary, Warning, WarningCode};

use crate::{
    blocks::detect_block_moves,
    files::{prepare, FileWork},
    refactor::detect_refactor_hints,
    symbols::match_files,
};

/// One raw file plus its source texts (assembled by the caller, which owns
/// revision access — `semd-analyze` never touches git or the filesystem).
pub struct FileInput {
    /// Raw git change.
    pub change: semd_core::FileChange,
    /// Base-side source text, when the caller could read it.
    pub old_text: Option<String>,
    /// Head-side source text, when the caller could read it.
    pub new_text: Option<String>,
}

/// Everything `analyze` needs: endpoints plus per-file inputs.
pub struct RawDiff {
    /// Base revision.
    pub base: Revision,
    /// Head revision.
    pub head: Revision,
    /// Per-file changes and texts.
    pub files: Vec<FileInput>,
}

/// Analyze a raw diff into a `ChangeSet` without a parse cache.
pub fn analyze(diff: RawDiff, config: &semd_core::AnalysisConfig) -> ChangeSet {
    analyze_with_cache(diff, config, None)
}

/// Analyze a raw diff into a `ChangeSet`. Infallible: per-file problems
/// become warnings and skipped/failed states, never errors. `cache` only
/// speeds up parsing; results are identical with or without it.
pub fn analyze_with_cache(
    diff: RawDiff,
    config: &semd_core::AnalysisConfig,
    cache: Option<&semd_parse::ParseCache>,
) -> ChangeSet {
    // Parallel parsing, then deterministic matching and ordering.
    let mut works: Vec<FileWork> = diff
        .files
        .into_par_iter()
        .map(|input| prepare(input.change, input.old_text, input.new_text, config, cache))
        .collect();

    let mut warnings = Vec::new();
    enforce_total_symbol_budget(&mut works, config, &mut warnings);

    match_files(&mut works, config);
    detect_block_moves(&mut works, config);
    detect_refactor_hints(&mut works, config);

    let mut files: Vec<semd_core::FileChange> = works.into_iter().map(|work| work.change).collect();
    files.sort_by_key(file_sort_key);

    let summary = Summary::from_files(&files);
    ChangeSet {
        schema_version: 1,
        base: diff.base,
        head: diff.head,
        files,
        summary,
        warnings,
    }
}

/// Enforce the global symbol budget (ARCH §11): files are visited in
/// deterministic path order and truncated to the remaining budget; the
/// file that overflows keeps its raw hunks but loses parsed symbols.
fn enforce_total_symbol_budget(
    works: &mut [FileWork],
    config: &semd_core::AnalysisConfig,
    warnings: &mut Vec<Warning>,
) {
    let mut order: Vec<usize> = (0..works.len()).collect();
    order.sort_by_key(|&i| {
        works[i]
            .new_path
            .as_ref()
            .or(works[i].old_path.as_ref())
            .map(|p| p.0.clone())
            .unwrap_or_default()
    });
    let mut used = 0usize;
    for i in order {
        let count = works[i].old.as_ref().map(|p| p.symbols.len()).unwrap_or(0)
            + works[i].new.as_ref().map(|p| p.symbols.len()).unwrap_or(0);
        if used + count <= config.max_total_symbols {
            used += count;
            continue;
        }
        let remaining = config.max_total_symbols.saturating_sub(used);
        // Split the remainder across both sides; drop the rest.
        let mut keep_old = works[i].old.as_ref().map(|p| p.symbols.len()).unwrap_or(0);
        let mut keep_new = works[i].new.as_ref().map(|p| p.symbols.len()).unwrap_or(0);
        if keep_old + keep_new > 0 {
            let half = remaining / 2;
            keep_old = keep_old.min(half + remaining % 2);
            keep_new = keep_new.min(remaining.saturating_sub(keep_old));
        }
        if let Some(old) = works[i].old.as_mut() {
            old.symbols.truncate(keep_old);
        }
        if let Some(new) = works[i].new.as_mut() {
            new.symbols.truncate(keep_new);
        }
        used = config.max_total_symbols;
        let path = works[i]
            .new_path
            .clone()
            .or_else(|| works[i].old_path.clone());
        if warnings.is_empty() {
            let message = match &path {
                Some(path) => format!(
                    "total symbol budget ({} symbols) exceeded at {}; symbol tables truncated",
                    config.max_total_symbols, path
                ),
                None => format!(
                    "total symbol budget ({} symbols) exceeded; symbol tables truncated",
                    config.max_total_symbols
                ),
            };
            warnings.push(Warning {
                code: WarningCode::TooLarge,
                path: path.clone(),
                message,
            });
        }
        works[i].change.warnings.push(Warning {
            code: WarningCode::TooLarge,
            path,
            message: "symbol table truncated (total budget)".into(),
        });
    }
}

/// Status-group order (structural changes first), then path.
fn file_sort_key(f: &semd_core::FileChange) -> (u8, String) {
    let group = match f.status {
        FileStatus::Moved { .. } => 0,
        FileStatus::Renamed { .. } => 1,
        FileStatus::RenamedAndMoved { .. } => 2,
        FileStatus::Modified => 3,
        FileStatus::Added => 4,
        FileStatus::Deleted => 5,
    };
    let path = f
        .new
        .as_ref()
        .or(f.old.as_ref())
        .map(|r| r.path.0.clone())
        .or_else(|| {
            f.warnings
                .iter()
                .find_map(|w| w.path.as_ref().map(|p| p.0.clone()))
        })
        .unwrap_or_default();
    (group, path)
}

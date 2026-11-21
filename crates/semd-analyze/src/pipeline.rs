//! The analysis pipeline: parse in parallel, then match deterministically.
//!
//! ```text
//! RawDiff { base, head, files: [FileInput { change, old_text, new_text }] }
//!   → rayon: files::prepare (admission + tree-sitter)
//!   → symbols::match_files (within-file, then cross-file)
//!   → sort files (status group, path), summarize → ChangeSet
//! ```

use rayon::prelude::*;
use semd_core::{ChangeSet, FileStatus, Revision, Summary};

use crate::{
    files::{prepare, FileWork},
    symbols::match_files,
};

/// One raw file plus its source texts (assembled by the caller, which owns
/// revision access — `semd-analyze` never touches git or the filesystem).
pub struct FileInput {
    pub change: semd_core::FileChange,
    pub old_text: Option<String>,
    pub new_text: Option<String>,
}

/// Everything `analyze` needs: endpoints plus per-file inputs.
pub struct RawDiff {
    pub base: Revision,
    pub head: Revision,
    pub files: Vec<FileInput>,
}

/// Analyze a raw diff into a `ChangeSet`. Infallible: per-file problems
/// become warnings and skipped/failed states, never errors.
pub fn analyze(diff: RawDiff, config: &semd_core::AnalysisConfig) -> ChangeSet {
    // Parallel parsing, then deterministic matching and ordering.
    let mut works: Vec<FileWork> = diff
        .files
        .into_par_iter()
        .map(|input| prepare(input.change, input.old_text, input.new_text, config))
        .collect();

    match_files(&mut works, config);

    let mut files: Vec<semd_core::FileChange> = works.into_iter().map(|work| work.change).collect();
    files.sort_by_key(file_sort_key);

    let summary = Summary::from_files(&files);
    ChangeSet {
        schema_version: 1,
        base: diff.base,
        head: diff.head,
        files,
        summary,
        warnings: Vec::new(),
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

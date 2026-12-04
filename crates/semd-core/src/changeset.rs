//! `ChangeSet`: everything a renderer needs. Renderers never touch git.

use crate::{file::FileChange, revision::Revision, RepoPath};

/// Top-level JSON document. `schema_version` is 1; additive changes only.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ChangeSet {
    /// Version of the JSON contract (`docs/CLI.md` §7).
    pub schema_version: u32,
    /// Base revision of the diff.
    pub base: Revision,
    /// Head revision of the diff.
    pub head: Revision,
    /// Sorted: status group, then path.
    pub files: Vec<FileChange>,
    /// Aggregate counts for the whole diff.
    pub summary: Summary,
    /// Analysis-level warnings (not per-file).
    #[serde(default)]
    pub warnings: Vec<Warning>,
}

/// Aggregate file, line and symbol counts.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Summary {
    /// Number of files in the diff.
    pub files_changed: u32,
    /// Counts by file status.
    pub files: FileCounts,
    /// Counts by symbol delta kind.
    pub symbols: SymbolCounts,
    /// Added diff lines, context excluded.
    pub lines_added: u32,
    /// Removed diff lines, context excluded.
    pub lines_removed: u32,
    /// Total block moves reported.
    pub block_moves: u32,
}

/// File counts by status.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FileCounts {
    /// Added files.
    pub added: u32,
    /// Deleted files.
    pub deleted: u32,
    /// Modified files.
    pub modified: u32,
    /// Files whose directory changed but basename did not.
    pub moved: u32,
    /// Files renamed and/or renamed-and-moved.
    pub renamed: u32,
}

/// Symbol delta counts by kind.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SymbolCounts {
    /// Symbols present only on the head side.
    pub added: u32,
    /// Symbols present only on the base side.
    pub removed: u32,
    /// Symbols with a changed qualified name.
    pub renamed: u32,
    /// Symbols whose path changed.
    pub relocated: u32,
    /// Symbols with a changed signature.
    pub signature_changed: u32,
    /// Symbols with a changed body.
    pub body_changed: u32,
    /// Symbols touched only by layout/comment changes.
    pub reformatted: u32,
    /// Symbols whose order changed within a file.
    pub reordered: u32,
}

impl Summary {
    /// Build a summary from file changes. Line totals come from the hunks;
    /// symbol counters come from the deltas. A delta may increment several
    /// buckets (e.g. renamed + relocated).
    pub fn from_files(files: &[FileChange]) -> Self {
        let mut out = Summary {
            files_changed: files.len() as u32,
            files: FileCounts::default(),
            symbols: SymbolCounts::default(),
            lines_added: 0,
            lines_removed: 0,
            block_moves: 0,
        };
        for f in files {
            use crate::file::FileStatus as S;
            match f.status {
                S::Added => out.files.added += 1,
                S::Deleted => out.files.deleted += 1,
                S::Modified => out.files.modified += 1,
                S::Moved { .. } => out.files.moved += 1,
                S::Renamed { .. } | S::RenamedAndMoved { .. } => out.files.renamed += 1,
            }
            for h in &f.hunks {
                for l in &h.lines {
                    match l.kind {
                        crate::file::DiffLineKind::Added => out.lines_added += 1,
                        crate::file::DiffLineKind::Removed => out.lines_removed += 1,
                        crate::file::DiffLineKind::Context => {}
                    }
                }
            }
            for d in &f.symbols {
                if d.old.is_none() {
                    out.symbols.added += 1;
                } else if d.new.is_none() {
                    out.symbols.removed += 1;
                }
                if d.name.as_ref().is_some_and(|n| n.from != n.to) {
                    out.symbols.renamed += 1;
                }
                if d.location
                    .as_ref()
                    .is_some_and(|l| l.from_path != l.to_path)
                {
                    out.symbols.relocated += 1;
                }
                if d.signature.is_some() {
                    out.symbols.signature_changed += 1;
                }
                if d.body.is_some() {
                    out.symbols.body_changed += 1;
                }
                if d.reformatted {
                    out.symbols.reformatted += 1;
                }
                if d.order.is_some() {
                    out.symbols.reordered += 1;
                }
            }
            out.block_moves += f.block_moves.len() as u32;
        }
        out
    }
}

/// A non-fatal analysis problem, surfaced with the diff.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Warning {
    /// Stable machine-readable category.
    pub code: WarningCode,
    /// File the warning belongs to, when it is per-file.
    #[serde(default)]
    pub path: Option<RepoPath>,
    /// Human-readable explanation.
    pub message: String,
}

/// Warning categories (`docs/CLI.md` §7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WarningCode {
    /// The file looked binary and was not analyzed.
    BinaryFile,
    /// No parser is registered for the file's language.
    UnsupportedLanguage,
    /// The file exceeded a size or budget cap.
    TooLarge,
    /// The path or content was not valid UTF-8.
    NonUtf8,
    /// The parser reported an error.
    ParserFailed,
    /// Matching could not choose between candidates.
    AmbiguousMatch,
    /// The parse cache was unavailable.
    CacheUnavailable,
    /// Anything else.
    Other,
}

/// Per-file analysis outcome. Skipped/failed files still render their hunks.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum AnalysisState {
    /// The file was parsed and matched.
    Analyzed,
    /// The file was deliberately not analyzed.
    Skipped {
        /// Why it was skipped.
        reason: SkipReason,
    },
    /// Analysis was attempted and failed.
    Failed {
        /// Parser or analysis error.
        message: String,
    },
}

/// Explicit reasons a file is not analyzed (`docs/CLI.md` §7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkipReason {
    /// Binary content (NUL byte in the first 8 KiB).
    Binary,
    /// No parser for the language.
    UnsupportedLanguage,
    /// Over the per-file size cap.
    TooLarge,
    /// Git submodule entry.
    Submodule,
    /// Git LFS pointer file.
    LfsPointer,
    /// The path itself is not valid UTF-8.
    NonUtf8Path,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_counts_hunk_lines() {
        use crate::file::{DiffLine, DiffLineKind, FileStatus, Hunk};
        let files = vec![FileChange {
            old: None,
            new: None,
            status: FileStatus::Modified,
            language: None,
            analysis: AnalysisState::Analyzed,
            hunks: vec![Hunk {
                old_start: 1,
                old_lines: 2,
                new_start: 1,
                new_lines: 2,
                lines: vec![
                    DiffLine {
                        kind: DiffLineKind::Removed,
                        old_lineno: Some(1),
                        new_lineno: None,
                        text: "a".into(),
                    },
                    DiffLine {
                        kind: DiffLineKind::Added,
                        old_lineno: None,
                        new_lineno: Some(1),
                        text: "b".into(),
                    },
                ],
            }],
            symbols: vec![],
            block_moves: vec![],
            warnings: vec![],
        }];
        let s = Summary::from_files(&files);
        assert_eq!(s.files_changed, 1);
        assert_eq!(s.files.modified, 1);
        assert_eq!(s.lines_added, 1);
        assert_eq!(s.lines_removed, 1);
    }
}

//! `ChangeSet`: everything a renderer needs. Renderers never touch git.

use crate::{file::FileChange, revision::Revision, RepoPath};

/// Top-level JSON document. `schema_version` is 1; additive changes only.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ChangeSet {
    pub schema_version: u32,
    pub base: Revision,
    pub head: Revision,
    /// Sorted: status group, then path.
    pub files: Vec<FileChange>,
    pub summary: Summary,
    /// Analysis-level warnings (not per-file).
    #[serde(default)]
    pub warnings: Vec<Warning>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Summary {
    pub files_changed: u32,
    pub files: FileCounts,
    pub symbols: SymbolCounts,
    pub lines_added: u32,
    pub lines_removed: u32,
    pub block_moves: u32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FileCounts {
    pub added: u32,
    pub deleted: u32,
    pub modified: u32,
    pub moved: u32,
    pub renamed: u32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SymbolCounts {
    pub added: u32,
    pub removed: u32,
    pub renamed: u32,
    pub relocated: u32,
    pub signature_changed: u32,
    pub body_changed: u32,
    pub reformatted: u32,
    pub reordered: u32,
}

impl Summary {
    /// Build a summary from file changes. Line totals come from the hunks;
    /// symbol counters come from the deltas (M4; empty before that). A
    /// delta may increment several buckets (e.g. renamed + relocated).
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

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Warning {
    pub code: WarningCode,
    #[serde(default)]
    pub path: Option<RepoPath>,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WarningCode {
    BinaryFile,
    UnsupportedLanguage,
    TooLarge,
    NonUtf8,
    ParserFailed,
    AmbiguousMatch,
    CacheUnavailable,
    Other,
}

/// Per-file analysis outcome. Skipped/failed files still render their hunks.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum AnalysisState {
    Analyzed,
    Skipped { reason: SkipReason },
    Failed { message: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkipReason {
    Binary,
    UnsupportedLanguage,
    TooLarge,
    Submodule,
    LfsPointer,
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

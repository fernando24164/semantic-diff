//! Tree diffs: enumerate changed files, read both sides, build hunks.
//!
//! Rename detection is **off** until M2 (plain path matching). Commit
//! targets are read from the object database only, never from disk.

use std::path::Path;

use semd_core::{
    AnalysisState, BlobId, DiffLine, DiffLineKind, FileChange, FileRef, FileStatus, Hunk, RepoPath,
    SkipReason, Warning, WarningCode,
};

use super::{
    blob::{
        count_lines, hash_worktree_bytes, oid_to_blob, read_odb_blob, sniff_binary, split_lines,
    },
    worktree::{read_worktree_file, GITLINK_MODE},
    GitError, Repo, Target,
};

/// A raw (pre-semantic) file change. In M1 this is exactly a
/// [`FileChange`] with empty `symbols`/`block_moves`; semantic enrichment
/// arrives in M4.
pub type RawFileChange = FileChange;

/// What to diff.
#[derive(Debug, Clone)]
pub struct DiffRequest {
    pub base: Target,
    pub head: Target,
    /// Git pathspec filters (empty = everything).
    pub paths: Vec<String>,
    /// Include untracked files for worktree heads.
    pub include_untracked: bool,
    /// Per-file byte cap (`AnalysisConfig::max_file_bytes`).
    pub max_file_bytes: u64,
    /// Total byte budget across the diff (`AnalysisConfig::max_total_bytes`).
    pub max_total_bytes: u64,
    /// Context lines kept around each hunk.
    pub context: u32,
}

impl DiffRequest {
    pub fn new(base: Target, head: Target) -> Self {
        Self {
            base,
            head,
            paths: Vec::new(),
            include_untracked: true,
            max_file_bytes: 2 * 1024 * 1024,
            max_total_bytes: 64 * 1024 * 1024,
            context: 3,
        }
    }
}

impl Repo {
    /// Diff `base` against `head` (direction: base → head).
    ///
    /// M1 supports commit bases only; any other base is an
    /// [`GitError::UnsupportedDirection`]. Per-file read failures are
    /// recorded as `AnalysisState::Failed` and do not abort the diff.
    pub fn diff(&self, req: &DiffRequest) -> Result<Vec<RawFileChange>, GitError> {
        let base_tree = match &req.base {
            Target::Commit(id) => {
                let oid = git2::Oid::from_bytes(&id.0).map_err(|_| GitError::Sha256Unsupported)?;
                let commit = self.inner.find_commit(oid).map_err(GitError::from)?;
                Some(commit.tree().map_err(GitError::from)?)
            }
            other => {
                return Err(GitError::UnsupportedDirection(format!(
                    "M1 supports commit bases only, got {other:?}"
                )));
            }
        };

        let mut opts = git2::DiffOptions::new();
        for p in &req.paths {
            opts.pathspec(p);
        }
        opts.include_untracked(req.include_untracked);
        opts.recurse_untracked_dirs(true);
        opts.include_ignored(false);
        opts.include_typechange(true);

        let base_ref = base_tree.as_ref();
        let git_diff = match &req.head {
            Target::Commit(id) => {
                let oid = git2::Oid::from_bytes(&id.0).map_err(|_| GitError::Sha256Unsupported)?;
                let commit = self.inner.find_commit(oid).map_err(GitError::from)?;
                let head_tree = commit.tree().map_err(GitError::from)?;
                self.inner
                    .diff_tree_to_tree(base_ref, Some(&head_tree), Some(&mut opts))
                    .map_err(GitError::from)?
            }
            Target::Index => {
                let index = self.inner.index().map_err(GitError::from)?;
                self.inner
                    .diff_tree_to_index(base_ref, Some(&index), Some(&mut opts))
                    .map_err(GitError::from)?
            }
            Target::Worktree => {
                if self.inner.workdir().is_none() {
                    return Err(GitError::NoWorktree);
                }
                self.inner
                    .diff_tree_to_workdir_with_index(base_ref, Some(&mut opts))
                    .map_err(GitError::from)?
            }
        };

        let mut files = Vec::with_capacity(git_diff.deltas().len());
        let mut total_bytes: u64 = 0;
        for delta in git_diff.deltas() {
            if delta.status() == git2::Delta::Ignored {
                continue;
            }
            let mut change = self.change_for_delta(&delta, &req.head, req)?;
            // Total budget: files past it are skipped, never silently dropped.
            let bytes: u64 = change.old.as_ref().map(|r| r.byte_len).unwrap_or(0)
                + change.new.as_ref().map(|r| r.byte_len).unwrap_or(0);
            if total_bytes + bytes > req.max_total_bytes && !files.is_empty() {
                let path = display_path(&change);
                change.hunks.clear();
                change.analysis = AnalysisState::Skipped {
                    reason: SkipReason::TooLarge,
                };
                change.warnings.push(Warning {
                    code: WarningCode::TooLarge,
                    path,
                    message: format!(
                        "total diff budget ({} bytes) exceeded; file skipped",
                        req.max_total_bytes
                    ),
                });
            } else {
                total_bytes += bytes;
            }
            files.push(change);
        }

        // Deterministic output: sort by the head path, falling back to old.
        files.sort_by_key(sort_key);
        Ok(files)
    }

    /// Build one [`FileChange`] for a single git delta.
    fn change_for_delta(
        &self,
        delta: &git2::DiffDelta<'_>,
        head: &Target,
        req: &DiffRequest,
    ) -> Result<FileChange, GitError> {
        let old_path = delta.old_file().path().map(path_to_repo);
        let new_path = delta.new_file().path().map(path_to_repo);
        let status = map_status(delta);
        let warn_path = new_path.clone().or_else(|| old_path.clone());

        // Submodules: show the entry, never the content.
        if delta.old_file().mode() == GITLINK_MODE || delta.new_file().mode() == GITLINK_MODE {
            return Ok(FileChange {
                old: None,
                new: None,
                status,
                language: None,
                analysis: AnalysisState::Skipped {
                    reason: SkipReason::Submodule,
                },
                hunks: Vec::new(),
                symbols: Vec::new(),
                block_moves: Vec::new(),
                warnings: vec![Warning {
                    code: WarningCode::Other,
                    path: warn_path,
                    message: "submodule content is not analyzed; see the raw diff".into(),
                }],
            });
        }

        let need_old = status != FileStatus::Added;
        let need_new = status != FileStatus::Deleted;

        // Read both sides. Failures are per-file, never fatal.
        let old_bytes = if need_old {
            match self.read_old_side(delta) {
                Ok(b) => b,
                Err(e) => return Ok(failed_file(status, warn_path, e.to_string())),
            }
        } else {
            None
        };
        let new_bytes = if need_new {
            match self.read_new_side(delta, head) {
                Ok(b) => b,
                Err(e) => return Ok(failed_file(status, warn_path, e.to_string())),
            }
        } else {
            None
        };

        let old_len = old_bytes.as_ref().map(|b| b.len() as u64).unwrap_or(0);
        let new_len = new_bytes.as_ref().map(|b| b.len() as u64).unwrap_or(0);

        // Size cap, either side.
        if old_len > req.max_file_bytes || new_len > req.max_file_bytes {
            return Ok(FileChange {
                old: file_ref(old_path, old_side_blob(delta)?, old_len, &old_bytes),
                new: file_ref(
                    new_path,
                    new_side_blob(delta, head, &new_bytes)?,
                    new_len,
                    &new_bytes,
                ),
                status,
                language: None,
                analysis: AnalysisState::Skipped {
                    reason: SkipReason::TooLarge,
                },
                hunks: Vec::new(),
                symbols: Vec::new(),
                block_moves: Vec::new(),
                warnings: vec![Warning {
                    code: WarningCode::TooLarge,
                    path: warn_path,
                    message: format!(
                        "file exceeds max_file_bytes ({} bytes); content not shown",
                        req.max_file_bytes
                    ),
                }],
            });
        }

        // Binary sniff (NUL in the first 8 KiB of either side).
        if old_bytes.as_deref().is_some_and(sniff_binary)
            || new_bytes.as_deref().is_some_and(sniff_binary)
        {
            return Ok(FileChange {
                old: file_ref(old_path, old_side_blob(delta)?, old_len, &old_bytes),
                new: file_ref(
                    new_path,
                    new_side_blob(delta, head, &new_bytes)?,
                    new_len,
                    &new_bytes,
                ),
                status,
                language: None,
                analysis: AnalysisState::Skipped {
                    reason: SkipReason::Binary,
                },
                hunks: Vec::new(),
                symbols: Vec::new(),
                block_moves: Vec::new(),
                warnings: vec![Warning {
                    code: WarningCode::BinaryFile,
                    path: warn_path,
                    message: "binary file; content not shown".into(),
                }],
            });
        }

        // Lossy UTF-8 with a warning.
        let mut warnings = Vec::new();
        let old_text = old_bytes
            .as_deref()
            .map(|b| decode_lossy(b, &mut warnings, &old_path));
        let new_text = new_bytes
            .as_deref()
            .map(|b| decode_lossy(b, &mut warnings, &new_path));
        for w in &mut warnings {
            if w.path.is_none() {
                w.path = warn_path.clone();
            }
        }

        let hunks = match (&old_text, &new_text) {
            (Some(o), Some(n)) => build_hunks(o, n, req.context as usize),
            (None, Some(n)) => build_hunks("", n, req.context as usize),
            (Some(o), None) => build_hunks(o, "", req.context as usize),
            (None, None) => Vec::new(),
        };

        Ok(FileChange {
            old: file_ref(old_path, old_side_blob(delta)?, old_len, &old_bytes),
            new: file_ref(
                new_path,
                new_side_blob(delta, head, &new_bytes)?,
                new_len,
                &new_bytes,
            ),
            status,
            language: None,
            analysis: AnalysisState::Analyzed,
            hunks,
            symbols: Vec::new(),
            block_moves: Vec::new(),
            warnings,
        })
    }

    /// Read the base side of a delta from the object database.
    fn read_old_side(&self, delta: &git2::DiffDelta<'_>) -> Result<Option<Vec<u8>>, GitError> {
        let id = delta.old_file().id();
        if id.is_zero() {
            return Ok(None);
        }
        read_odb_blob(&self.inner, id).map(Some)
    }

    /// Read the head side: ODB for commits/index, disk for the worktree.
    fn read_new_side(
        &self,
        delta: &git2::DiffDelta<'_>,
        head: &Target,
    ) -> Result<Option<Vec<u8>>, GitError> {
        match head {
            Target::Commit(_) | Target::Index => {
                let id = delta.new_file().id();
                if id.is_zero() {
                    return Ok(None);
                }
                read_odb_blob(&self.inner, id).map(Some)
            }
            Target::Worktree => {
                let rel = delta
                    .new_file()
                    .path()
                    .ok_or_else(|| GitError::UnreadableFile {
                        path: "<unknown>".into(),
                        message: "delta has no head path".into(),
                    })?;
                let workdir = self.inner.workdir().ok_or(GitError::NoWorktree)?;
                read_worktree_file(workdir, rel)
                    .map(Some)
                    .map_err(|e| GitError::UnreadableFile {
                        path: rel.to_string_lossy().into_owned(),
                        message: e.to_string(),
                    })
            }
        }
    }
}

/// Map a libgit2 delta status. Rename detection is off in M1, so any
/// rename-like status falls back to `Modified` with its content intact
/// (M2 owns renames).
fn map_status(delta: &git2::DiffDelta<'_>) -> FileStatus {
    match delta.status() {
        git2::Delta::Added | git2::Delta::Untracked | git2::Delta::Unreadable => FileStatus::Added,
        git2::Delta::Deleted => FileStatus::Deleted,
        git2::Delta::Renamed | git2::Delta::Copied => FileStatus::Modified,
        _ => FileStatus::Modified,
    }
}

/// A failed file keeps its detected status but carries
/// `AnalysisState::Failed` instead of content. Paths are recovered from the
/// warning by the renderer.
fn failed_file(status: FileStatus, warn_path: Option<RepoPath>, message: String) -> FileChange {
    FileChange {
        old: None,
        new: None,
        status,
        language: None,
        analysis: AnalysisState::Failed {
            message: message.clone(),
        },
        hunks: Vec::new(),
        symbols: Vec::new(),
        block_moves: Vec::new(),
        warnings: vec![Warning {
            code: WarningCode::Other,
            path: warn_path,
            message: format!("cannot read file: {message}"),
        }],
    }
}

fn old_side_blob(delta: &git2::DiffDelta<'_>) -> Result<Option<BlobId>, GitError> {
    let id = delta.old_file().id();
    if id.is_zero() {
        return Ok(None);
    }
    oid_to_blob(&id).map(Some)
}

fn new_side_blob(
    delta: &git2::DiffDelta<'_>,
    head: &Target,
    bytes: &Option<Vec<u8>>,
) -> Result<Option<BlobId>, GitError> {
    match head {
        Target::Commit(_) | Target::Index => {
            let id = delta.new_file().id();
            if id.is_zero() {
                return Ok(None);
            }
            oid_to_blob(&id).map(Some)
        }
        Target::Worktree => match bytes {
            Some(b) => hash_worktree_bytes(b).map(Some),
            None => Ok(None),
        },
    }
}

fn file_ref(
    path: Option<RepoPath>,
    blob: Option<BlobId>,
    len: u64,
    bytes: &Option<Vec<u8>>,
) -> Option<FileRef> {
    let path = path?;
    // Bytes are present exactly when the ref exists, except for skipped
    // (binary/too-large) files where refs are still built; count lines
    // from decoded text only when available.
    let line_count = bytes
        .as_deref()
        .map(|b| count_lines(&String::from_utf8_lossy(b)))
        .unwrap_or(0);
    Some(FileRef {
        path,
        blob: blob?,
        byte_len: len,
        line_count,
    })
}

fn decode_lossy(bytes: &[u8], warnings: &mut Vec<Warning>, path: &Option<RepoPath>) -> String {
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_owned(),
        Err(_) => {
            warnings.push(Warning {
                code: WarningCode::NonUtf8,
                path: path.clone(),
                message: "non-UTF-8 content decoded lossily".into(),
            });
            String::from_utf8_lossy(bytes).into_owned()
        }
    }
}

fn path_to_repo(p: &Path) -> RepoPath {
    RepoPath::new(&p.to_string_lossy())
}

fn sort_key(f: &FileChange) -> String {
    f.new
        .as_ref()
        .or(f.old.as_ref())
        .map(|r| r.path.0.clone())
        .or_else(|| {
            f.warnings
                .iter()
                .find_map(|w| w.path.as_ref().map(|p| p.0.clone()))
        })
        .unwrap_or_default()
}

fn display_path(f: &FileChange) -> Option<RepoPath> {
    f.new
        .as_ref()
        .or(f.old.as_ref())
        .map(|r| r.path.clone())
        .or_else(|| f.warnings.iter().find_map(|w| w.path.clone()))
}

/// Build unified hunks with `context` lines via `similar`.
///
/// Line numbers are 1-based. `old_start`/`new_start` point at the first
/// line of the group (context or change).
pub(crate) fn build_hunks(old_text: &str, new_text: &str, context: usize) -> Vec<Hunk> {
    let old_lines = split_lines(old_text);
    let new_lines = split_lines(new_text);
    if old_lines.is_empty() && new_lines.is_empty() {
        return Vec::new();
    }
    let diff = similar::TextDiff::from_lines(old_text, new_text);
    let mut hunks = Vec::new();
    for group in diff.grouped_ops(context) {
        let first = &group[0];
        let mut old_no = first.old_range().start as u32 + 1;
        let mut new_no = first.new_range().start as u32 + 1;
        let old_start = old_no;
        let new_start = new_no;
        let mut old_count = 0u32;
        let mut new_count = 0u32;
        let mut lines = Vec::new();
        for op in &group {
            match op {
                similar::DiffOp::Equal {
                    old_index,
                    new_index,
                    len,
                } => {
                    for k in 0..*len {
                        lines.push(DiffLine {
                            kind: DiffLineKind::Context,
                            old_lineno: Some(old_no),
                            new_lineno: Some(new_no),
                            text: old_lines[old_index + k].to_owned(),
                        });
                        old_no += 1;
                        new_no += 1;
                    }
                    old_count += *len as u32;
                    new_count += *len as u32;
                    let _ = new_index;
                }
                similar::DiffOp::Delete {
                    old_index, old_len, ..
                } => {
                    for k in 0..*old_len {
                        lines.push(DiffLine {
                            kind: DiffLineKind::Removed,
                            old_lineno: Some(old_no),
                            new_lineno: None,
                            text: old_lines[old_index + k].to_owned(),
                        });
                        old_no += 1;
                    }
                    old_count += *old_len as u32;
                }
                similar::DiffOp::Insert {
                    new_index, new_len, ..
                } => {
                    for k in 0..*new_len {
                        lines.push(DiffLine {
                            kind: DiffLineKind::Added,
                            old_lineno: None,
                            new_lineno: Some(new_no),
                            text: new_lines[new_index + k].to_owned(),
                        });
                        new_no += 1;
                    }
                    new_count += *new_len as u32;
                }
                similar::DiffOp::Replace {
                    old_index,
                    old_len,
                    new_index,
                    new_len,
                } => {
                    for k in 0..*old_len {
                        lines.push(DiffLine {
                            kind: DiffLineKind::Removed,
                            old_lineno: Some(old_no),
                            new_lineno: None,
                            text: old_lines[old_index + k].to_owned(),
                        });
                        old_no += 1;
                    }
                    for k in 0..*new_len {
                        lines.push(DiffLine {
                            kind: DiffLineKind::Added,
                            old_lineno: None,
                            new_lineno: Some(new_no),
                            text: new_lines[new_index + k].to_owned(),
                        });
                        new_no += 1;
                    }
                    old_count += *old_len as u32;
                    new_count += *new_len as u32;
                }
            }
        }
        if old_count == 0 && new_count == 0 {
            continue;
        }
        hunks.push(Hunk {
            old_start,
            old_lines: old_count,
            new_start,
            new_lines: new_count,
            lines,
        });
    }
    hunks
}

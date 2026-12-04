//! Tree diffs: enumerate changed files, read both sides, build hunks.
//!
//! Rename detection (M2): commit-to-commit and tree-to-index diffs use
//! libgit2 `find_similar`; worktree diffs additionally pair still-unpaired
//! delete+add entries with equal blob hashes. Commit targets are read from
//! the object database only, never from disk.

use std::path::Path;

use semd_core::{
    dice, AnalysisState, BlobId, DiffLine, DiffLineKind, FileChange, FileRef, FileStatus, Hunk,
    RepoPath, SkipReason, Warning, WarningCode,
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
    /// Base endpoint.
    pub base: Target,
    /// Head endpoint.
    pub head: Target,
    /// Git pathspec filters (empty = everything).
    pub paths: Vec<String>,
    /// Include untracked files for worktree heads.
    pub include_untracked: bool,
    /// Enable file rename/move detection (M2; `--no-renames` disables).
    pub renames: bool,
    /// libgit2 rename similarity threshold, 0–100 (`AnalysisConfig::rename_threshold`).
    pub rename_threshold: u8,
    /// Per-file byte cap (`AnalysisConfig::max_file_bytes`).
    pub max_file_bytes: u64,
    /// Total byte budget across the diff (`AnalysisConfig::max_total_bytes`).
    pub max_total_bytes: u64,
    /// Most diff lines kept per file (`AnalysisConfig::max_diff_lines_per_file`).
    pub max_diff_lines_per_file: usize,
    /// Context lines kept around each hunk.
    pub context: u32,
}

impl DiffRequest {
    /// Build a request with the documented defaults (renames on, untracked
    /// on, 50% rename threshold).
    pub fn new(base: Target, head: Target) -> Self {
        Self {
            base,
            head,
            paths: Vec::new(),
            include_untracked: true,
            renames: true,
            rename_threshold: 50,
            max_file_bytes: 2 * 1024 * 1024,
            max_total_bytes: 64 * 1024 * 1024,
            max_diff_lines_per_file: 100_000,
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
        let mut git_diff = match &req.head {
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

        // Rename detection runs on the whole diff *before* any delta is
        // read. Copies/rewrites stay off in v1 (too noisy for review).
        if req.renames {
            let mut find_opts = git2::DiffFindOptions::new();
            find_opts
                .renames(true)
                .rename_threshold(req.rename_threshold as u16)
                .copies(false)
                .rewrites(false);
            git_diff
                .find_similar(Some(&mut find_opts))
                .map_err(GitError::from)?;
        }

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

        // Worktree fallback: libgit2 rename detection is unreliable for
        // workdir diffs, so pair still-unpaired delete+add entries with
        // equal blob hashes. Runs before sorting for deterministic output.
        if req.renames && matches!(req.head, Target::Worktree) {
            files = pair_worktree_renames(files);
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
        // Skeleton rename kind from exact path bytes (case-sensitive).
        // Similarity is attached once both sides are read.
        let rename_kind = rename_kind_of(delta, delta.old_file().path(), delta.new_file().path());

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

        // Check sizes before reading so an oversize blob never enters memory.
        let old_size = if need_old {
            match self.old_side_size(delta) {
                Ok(n) => n,
                Err(e) => return Ok(failed_file(status, warn_path, e.to_string())),
            }
        } else {
            0
        };
        let new_size = if need_new {
            match self.new_side_size(delta, head) {
                Ok(n) => n,
                Err(e) => return Ok(failed_file(status, warn_path, e.to_string())),
            }
        } else {
            0
        };
        if [delta.old_file().path(), delta.new_file().path()]
            .into_iter()
            .flatten()
            .any(|path| path.to_str().is_none())
        {
            let old_blob = old_side_blob(delta)?;
            let new_blob = match head {
                Target::Worktree => None,
                Target::Commit(_) | Target::Index => {
                    new_side_blob(delta, head, &None, self.inner.workdir())?
                }
            };
            let status = with_rename(
                status,
                rename_kind,
                byte_similarity(&old_blob, &new_blob, old_size, new_size),
            );
            return Ok(non_utf8_file(status, warn_path));
        }
        if old_size > req.max_file_bytes || new_size > req.max_file_bytes {
            let old_blob = match old_side_blob(delta) {
                Ok(b) => b,
                Err(e) => return Ok(failed_file(status, warn_path, e.to_string())),
            };
            let new_blob = match new_side_blob(delta, head, &None, self.inner.workdir()) {
                Ok(b) => b,
                Err(e) => return Ok(failed_file(status, warn_path, e.to_string())),
            };
            let status = with_rename(
                status,
                rename_kind,
                byte_similarity(&old_blob, &new_blob, old_size, new_size),
            );
            return Ok(FileChange {
                old: file_ref(old_path, old_blob, old_size, &None),
                new: file_ref(new_path, new_blob, new_size, &None),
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
        let old_blob = old_side_blob(delta)?;
        let new_blob = new_side_blob(delta, head, &new_bytes, self.inner.workdir())?;

        // Size cap, either side.
        if old_len > req.max_file_bytes || new_len > req.max_file_bytes {
            let status = with_rename(
                status,
                rename_kind,
                byte_similarity(&old_blob, &new_blob, old_len, new_len),
            );
            return Ok(FileChange {
                old: file_ref(old_path, old_blob, old_len, &old_bytes),
                new: file_ref(new_path, new_blob, new_len, &new_bytes),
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
                old: file_ref(old_path, old_blob, old_len, &old_bytes),
                new: file_ref(new_path, new_blob, new_len, &new_bytes),
                status: with_rename(
                    status,
                    rename_kind,
                    byte_similarity(&old_blob, &new_blob, old_len, new_len),
                ),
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

        let mut hunks = match (&old_text, &new_text) {
            (Some(o), Some(n)) => build_hunks(o, n, req.context as usize),
            (None, Some(n)) => build_hunks("", n, req.context as usize),
            (Some(o), None) => build_hunks(o, "", req.context as usize),
            (None, None) => Vec::new(),
        };

        // Hard diff-line cap (ARCH §11): never hold an unbounded hunk
        // list in memory. The raw diff stays ground truth up to the cap;
        // past it the file is skipped with an explicit reason.
        let diff_lines: usize = hunks.iter().map(|h| h.lines.len()).sum();
        if diff_lines > req.max_diff_lines_per_file {
            let path = display_path(&FileChange {
                old: file_ref(old_path.clone(), old_blob, old_len, &old_bytes),
                new: file_ref(new_path.clone(), new_blob, new_len, &new_bytes),
                status,
                language: None,
                analysis: AnalysisState::Analyzed,
                hunks: Vec::new(),
                symbols: Vec::new(),
                block_moves: Vec::new(),
                warnings: Vec::new(),
            });
            hunks.clear();
            warnings.push(Warning {
                code: WarningCode::TooLarge,
                path: path.clone().or(warn_path.clone()),
                message: format!(
                    "diff exceeds max_diff_lines_per_file ({} lines); content not shown",
                    req.max_diff_lines_per_file
                ),
            });
            return Ok(FileChange {
                old: file_ref(old_path, old_blob, old_len, &old_bytes),
                new: file_ref(new_path, new_blob, new_len, &new_bytes),
                status,
                language: None,
                analysis: AnalysisState::Skipped {
                    reason: SkipReason::TooLarge,
                },
                hunks,
                symbols: Vec::new(),
                block_moves: Vec::new(),
                warnings,
            });
        }

        let old_fr = file_ref(old_path, old_blob, old_len, &old_bytes);
        let new_fr = file_ref(new_path, new_blob, new_len, &new_bytes);
        let (removed, added) = hunk_line_counts(&hunks);
        let status = with_rename(
            status,
            rename_kind,
            line_similarity(
                &old_blob,
                &new_blob,
                old_fr.as_ref().map(|r| r.line_count).unwrap_or(0),
                new_fr.as_ref().map(|r| r.line_count).unwrap_or(0),
                removed,
                added,
            ),
        );

        Ok(FileChange {
            old: old_fr,
            new: new_fr,
            status,
            language: None,
            analysis: AnalysisState::Analyzed,
            hunks,
            symbols: Vec::new(),
            block_moves: Vec::new(),
            warnings,
        })
    }

    /// Byte size of the base-side blob from the ODB header (no content read).
    fn old_side_size(&self, delta: &git2::DiffDelta<'_>) -> Result<u64, GitError> {
        let id = delta.old_file().id();
        if id.is_zero() {
            return Ok(0);
        }
        self.odb_blob_size(id)
    }

    /// Byte size of the head side: ODB header for commits/index, stat size
    /// for the worktree (libgit2 fills it without reading content).
    fn new_side_size(&self, delta: &git2::DiffDelta<'_>, head: &Target) -> Result<u64, GitError> {
        match head {
            Target::Commit(_) | Target::Index => {
                let id = delta.new_file().id();
                if id.is_zero() {
                    return Ok(0);
                }
                self.odb_blob_size(id)
            }
            Target::Worktree => Ok(delta.new_file().size()),
        }
    }

    fn odb_blob_size(&self, id: git2::Oid) -> Result<u64, GitError> {
        let (size, _) = self
            .inner
            .odb()
            .map_err(GitError::from)?
            .read_header(id)
            .map_err(GitError::from)?;
        Ok(size as u64)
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

/// Map a libgit2 delta status. `Renamed` is refined later by
/// [`with_rename`] (which needs both sides read); copies are out of scope
/// in v1 and stay `Modified` with their content intact.
fn map_status(delta: &git2::DiffDelta<'_>) -> FileStatus {
    match delta.status() {
        git2::Delta::Added | git2::Delta::Untracked | git2::Delta::Unreadable => FileStatus::Added,
        git2::Delta::Deleted => FileStatus::Deleted,
        git2::Delta::Renamed | git2::Delta::Copied => FileStatus::Modified,
        _ => FileStatus::Modified,
    }
}

/// Skeleton rename kind from exact path bytes (case-sensitive): libgit2
/// pairs the paths, we classify them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RenameKind {
    Renamed,
    Moved,
    RenamedAndMoved,
}

fn rename_kind_of(
    delta: &git2::DiffDelta<'_>,
    old_path: Option<&Path>,
    new_path: Option<&Path>,
) -> Option<RenameKind> {
    if delta.status() != git2::Delta::Renamed {
        return None;
    }
    Some(classify_rename(old_path?, new_path?))
}

/// Classify a rename pair by exact path comparison:
/// same basename + different directory → `Moved`; different basename +
/// same directory → `Renamed`; both differ → `RenamedAndMoved`.
fn classify_rename(old: &Path, new: &Path) -> RenameKind {
    let old_name = old.file_name().unwrap_or(old.as_os_str());
    let new_name = new.file_name().unwrap_or(new.as_os_str());
    match (old_name == new_name, old.parent() == new.parent()) {
        (true, true) => RenameKind::Renamed, // same path; defensive, keeps content
        (true, false) => RenameKind::Moved,
        (false, true) => RenameKind::Renamed,
        (false, false) => RenameKind::RenamedAndMoved,
    }
}

fn with_rename(status: FileStatus, kind: Option<RenameKind>, similarity: f32) -> FileStatus {
    match kind {
        None => status,
        Some(RenameKind::Renamed) => FileStatus::Renamed { similarity },
        Some(RenameKind::Moved) => FileStatus::Moved { similarity },
        Some(RenameKind::RenamedAndMoved) => FileStatus::RenamedAndMoved { similarity },
    }
}

/// Similarity for text pairs: 1.0 for identical blobs, else line-Dice
/// `2·kept / (old+new)` from the hunk stats. See ADR-0005: git2 0.20 does
/// not expose `git_diff_delta.similarity`, so the reported number is our
/// own estimate; the pairing decision (and threshold) is still libgit2's.
fn line_similarity(
    old_blob: &Option<BlobId>,
    new_blob: &Option<BlobId>,
    old_lines: u32,
    new_lines: u32,
    removed: u32,
    added: u32,
) -> f32 {
    if old_blob.is_some() && old_blob == new_blob {
        return 1.0;
    }
    let kept = old_lines
        .saturating_sub(removed)
        .min(new_lines.saturating_sub(added));
    dice(2 * kept as u64, (old_lines + new_lines) as u64)
}

/// Similarity without decoded text (binary/too-large): 1.0 for identical
/// blobs, else byte-size Dice as an approximation.
fn byte_similarity(
    old_blob: &Option<BlobId>,
    new_blob: &Option<BlobId>,
    old_len: u64,
    new_len: u64,
) -> f32 {
    if old_blob.is_some() && old_blob == new_blob {
        return 1.0;
    }
    dice(2 * old_len.min(new_len), old_len + new_len)
}

/// Added/removed line totals across all hunks.
fn hunk_line_counts(hunks: &[Hunk]) -> (u32, u32) {
    let mut removed = 0;
    let mut added = 0;
    for h in hunks {
        for l in &h.lines {
            match l.kind {
                DiffLineKind::Removed => removed += 1,
                DiffLineKind::Added => added += 1,
                DiffLineKind::Context => {}
            }
        }
    }
    (removed, added)
}

/// Worktree fallback: pair still-unpaired delete+add entries with equal
/// blob hashes. A hash shared by more than one entry on either side is
/// ambiguous and left alone — we never invent a pairing.
fn pair_worktree_renames(files: Vec<FileChange>) -> Vec<FileChange> {
    use std::collections::BTreeMap;

    // Group candidate indices by blob hash.
    let mut deleted: BTreeMap<BlobId, Vec<usize>> = BTreeMap::new();
    let mut added: BTreeMap<BlobId, Vec<usize>> = BTreeMap::new();
    for (i, f) in files.iter().enumerate() {
        if matches!(f.status, FileStatus::Deleted) {
            if let Some(r) = f.old.as_ref() {
                deleted.entry(r.blob).or_default().push(i);
            }
        } else if matches!(f.status, FileStatus::Added) {
            if let Some(r) = f.new.as_ref() {
                added.entry(r.blob).or_default().push(i);
            }
        }
    }

    // Unique on both sides → pair.
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    let mut consumed = vec![false; files.len()];
    for (blob, dels) in &deleted {
        if dels.len() == 1 {
            if let Some(adds) = added.get(blob) {
                if adds.len() == 1 {
                    pairs.push((dels[0], adds[0]));
                    consumed[dels[0]] = true;
                    consumed[adds[0]] = true;
                }
            }
        }
    }
    if pairs.is_empty() {
        return files;
    }

    let mut out = Vec::with_capacity(files.len() - pairs.len());
    let mut merged: BTreeMap<usize, FileChange> = BTreeMap::new();
    for (del_idx, add_idx) in pairs {
        let del = &files[del_idx];
        let add = &files[add_idx];
        // Candidates were grouped by the presence of these refs; anything
        // else is a bug we refuse to crash on — leave the pair unpaired.
        let (Some(old), Some(new)) = (del.old.clone(), add.new.clone()) else {
            continue;
        };
        let status = with_rename(
            FileStatus::Modified,
            Some(classify_rename(
                Path::new(&old.path.0),
                Path::new(&new.path.0),
            )),
            1.0,
        );
        let analysis = match (&del.analysis, &add.analysis) {
            (AnalysisState::Analyzed, AnalysisState::Analyzed) => AnalysisState::Analyzed,
            (AnalysisState::Skipped { reason: a }, AnalysisState::Skipped { reason: b })
                if a == b =>
            {
                AnalysisState::Skipped { reason: *a }
            }
            _ => AnalysisState::Failed {
                message: "rename pairing across mismatched analysis states".into(),
            },
        };
        let mut warnings = del.warnings.clone();
        for w in &add.warnings {
            if !warnings
                .iter()
                .any(|e| e.code == w.code && e.message == w.message)
            {
                warnings.push(w.clone());
            }
        }
        // Identical blobs ⇒ identical content ⇒ no hunks.
        merged.insert(
            del_idx,
            FileChange {
                old: Some(old),
                new: Some(new),
                status,
                language: None,
                analysis,
                hunks: Vec::new(),
                symbols: Vec::new(),
                block_moves: Vec::new(),
                warnings,
            },
        );
    }
    for (i, f) in files.into_iter().enumerate() {
        if let Some(m) = merged.remove(&i) {
            out.push(m);
        } else if !consumed[i] {
            out.push(f);
        }
    }
    out
}

/// A non-UTF-8 path keeps its lossy display name in a warning, but no refs or
/// content are analyzed through a name that cannot be opened reliably.
fn non_utf8_file(status: FileStatus, warn_path: Option<RepoPath>) -> FileChange {
    FileChange {
        old: None,
        new: None,
        status,
        language: None,
        analysis: AnalysisState::Skipped {
            reason: SkipReason::NonUtf8Path,
        },
        hunks: Vec::new(),
        symbols: Vec::new(),
        block_moves: Vec::new(),
        warnings: vec![Warning {
            code: WarningCode::NonUtf8,
            path: warn_path,
            message: "non-UTF-8 file name; content not analyzed".into(),
        }],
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
    workdir: Option<&Path>,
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
            None => {
                // Content was skipped (too large): hash the file from disk
                // without loading it into memory. A missing side has no blob.
                if !delta.new_file().exists() {
                    return Ok(None);
                }
                let rel = delta
                    .new_file()
                    .path()
                    .ok_or_else(|| GitError::UnreadableFile {
                        path: "<unknown>".into(),
                        message: "delta has no head path".into(),
                    })?;
                let workdir = workdir.ok_or(GitError::NoWorktree)?;
                let oid = git2::Oid::hash_file(git2::ObjectType::Blob, workdir.join(rel))
                    .map_err(GitError::from)?;
                oid_to_blob(&oid).map(Some)
            }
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
    // from raw bytes when available (no lossy String copy).
    let line_count = bytes.as_deref().map(count_lines).unwrap_or(0);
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

#[cfg(test)]
mod tests {
    use super::*;
    use semd_core::{AnalysisState, FileRef};

    fn blob(n: u8) -> BlobId {
        BlobId([n; 20])
    }

    fn refs(path: &str, blob: BlobId) -> FileRef {
        FileRef {
            path: RepoPath::new(path),
            blob,
            byte_len: 10,
            line_count: 3,
        }
    }

    fn deleted(path: &str, blob: BlobId) -> FileChange {
        FileChange {
            old: Some(refs(path, blob)),
            new: None,
            status: FileStatus::Deleted,
            language: None,
            analysis: AnalysisState::Analyzed,
            hunks: Vec::new(),
            symbols: Vec::new(),
            block_moves: Vec::new(),
            warnings: Vec::new(),
        }
    }

    fn added(path: &str, blob: BlobId) -> FileChange {
        FileChange {
            old: None,
            new: Some(refs(path, blob)),
            status: FileStatus::Added,
            language: None,
            analysis: AnalysisState::Analyzed,
            hunks: Vec::new(),
            symbols: Vec::new(),
            block_moves: Vec::new(),
            warnings: Vec::new(),
        }
    }

    #[test]
    fn classify_paths() {
        assert_eq!(
            classify_rename(Path::new("a.rs"), Path::new("b.rs")),
            RenameKind::Renamed
        );
        assert_eq!(
            classify_rename(Path::new("src/a.rs"), Path::new("dst/a.rs")),
            RenameKind::Moved
        );
        assert_eq!(
            classify_rename(Path::new("src/a.rs"), Path::new("dst/b.rs")),
            RenameKind::RenamedAndMoved
        );
        assert_eq!(
            classify_rename(Path::new("Foo.txt"), Path::new("foo.txt")),
            RenameKind::Renamed
        );
    }

    #[cfg(unix)]
    #[test]
    fn classify_paths_with_non_utf8_names() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt as _;

        let old = Path::new(OsStr::from_bytes(b"src/caf\xe9.rs"));
        let new = Path::new(OsStr::from_bytes(b"dst/caf\xe9.rs"));
        assert_eq!(classify_rename(old, new), RenameKind::Moved);
    }

    #[test]
    fn identical_blobs_are_exactly_one() {
        let b = Some(blob(7));
        assert_eq!(line_similarity(&b, &b, 10, 10, 0, 0), 1.0);
        assert_eq!(byte_similarity(&b, &b, 100, 100), 1.0);
    }

    #[test]
    fn line_dice_counts_kept_lines() {
        let a = Some(blob(1));
        let b = Some(blob(2));
        // 4 old, 4 new, 1 removed + 1 added → 3 kept → 6/8 = 0.75.
        assert_eq!(line_similarity(&a, &b, 4, 4, 1, 1), 0.75);
    }

    #[test]
    fn unique_hash_pairs_but_duplicates_do_not() {
        let files = vec![
            deleted("a.txt", blob(1)),
            added("b.txt", blob(1)),
            deleted("c.txt", blob(2)),
            added("d.txt", blob(2)),
            added("e.txt", blob(2)),
        ];
        let paired = pair_worktree_renames(files);
        // a→b paired (renamed); c/d/e ambiguous, left alone.
        assert_eq!(paired.len(), 4);
        let renamed: Vec<&FileChange> = paired
            .iter()
            .filter(|f| matches!(f.status, FileStatus::Renamed { .. }))
            .collect();
        assert_eq!(renamed.len(), 1);
        assert_eq!(renamed[0].old.as_ref().unwrap().path.0, "a.txt");
        assert_eq!(renamed[0].new.as_ref().unwrap().path.0, "b.txt");
        assert!(renamed[0].hunks.is_empty());
    }
}

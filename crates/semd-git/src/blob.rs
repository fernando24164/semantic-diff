//! Blob helpers: ODB reads, git hashing, binary sniffing.

use semd_core::BlobId;

use super::GitError;

/// Read a blob's raw bytes from the object database.
pub(crate) fn read_odb_blob(repo: &git2::Repository, id: git2::Oid) -> Result<Vec<u8>, GitError> {
    let blob = repo.find_blob(id).map_err(GitError::from)?;
    Ok(blob.content().to_vec())
}

/// True when the first 8 KiB contain a NUL byte (binary sniff).
pub(crate) fn sniff_binary(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(8192)];
    head.contains(&0)
}

/// The blob id `bytes` *would* have as a git blob object, without writing
/// anything to the object database. Used for worktree files.
pub(crate) fn hash_worktree_bytes(bytes: &[u8]) -> Result<BlobId, GitError> {
    let oid = git2::Oid::hash_object(git2::ObjectType::Blob, bytes).map_err(GitError::from)?;
    oid_to_blob(&oid)
}

/// Convert an ODB oid to a [`BlobId`]; SHA-256 oids are rejected in v1.
pub(crate) fn oid_to_blob(oid: &git2::Oid) -> Result<BlobId, GitError> {
    BlobId::from_bytes(oid.as_bytes()).map_err(|_| GitError::Sha256Unsupported)
}

/// Count display lines: newlines, plus a trailing partial line.
pub(crate) fn count_lines(bytes: &[u8]) -> u32 {
    if bytes.is_empty() {
        return 0;
    }
    let mut n = bytes.iter().filter(|&&b| b == b'\n').count() as u32;
    if !bytes.ends_with(b"\n") {
        n += 1;
    }
    n
}

/// Split into lines without trailing newlines. A `\r` from CRLF input is
/// preserved in the text (faithful display); hunk spans count lines only,
/// so `\r` never affects the math.
pub(crate) fn split_lines(text: &str) -> Vec<&str> {
    if text.is_empty() {
        return Vec::new();
    }
    let mut lines: Vec<&str> = text.split('\n').collect();
    if text.ends_with('\n') {
        lines.pop();
    }
    lines
}

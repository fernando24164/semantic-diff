//! Stable identifiers: commits, blobs, symbols and repo-relative paths.

use std::fmt;
use std::str::FromStr;

/// SHA-1 object id of a commit. v1 supports SHA-1 repositories only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CommitId(pub [u8; 20]);

/// SHA-1 object id of a blob. For worktree files this is the id the
/// content *would* have as a git blob (`hash-object` semantics).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BlobId(pub [u8; 20]);

/// Symbol id, unique within one (file, side) pair. Not meaningful across runs.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(transparent)]
pub struct SymbolId(pub u32);

/// Repo-relative path with forward slashes. Non-UTF-8 paths are
/// lossy-decoded and reported with a warning.
#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(transparent)]
pub struct RepoPath(pub String);

impl RepoPath {
    /// Create a path, normalizing `\` separators to `/`.
    pub fn new(path: &str) -> Self {
        Self(path.replace('\\', "/"))
    }
}

impl fmt::Display for RepoPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Display for CommitId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for byte in self.0 {
            write!(f, "{byte:02x}")?;
        }
        Ok(())
    }
}

impl fmt::Display for BlobId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for byte in self.0 {
            write!(f, "{byte:02x}")?;
        }
        Ok(())
    }
}

/// Decode a lowercase hex object id. Accepts full 40-hex-char ids only.
fn decode_hex40(hex: &str) -> Result<[u8; 20], crate::CoreError> {
    if hex.len() != 40 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(crate::CoreError::InvalidObjectId(hex.to_string()));
    }
    let mut out = [0u8; 20];
    for (i, chunk) in out.iter_mut().enumerate() {
        *chunk = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16)
            .map_err(|_| crate::CoreError::InvalidObjectId(hex.to_string()))?;
    }
    Ok(out)
}

impl FromStr for CommitId {
    type Err = crate::CoreError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        decode_hex40(s).map(CommitId)
    }
}

impl FromStr for BlobId {
    type Err = crate::CoreError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        decode_hex40(s).map(BlobId)
    }
}

impl CommitId {
    /// Build from raw object bytes. SHA-256 (32-byte) oids are rejected:
    /// v1 supports SHA-1 repositories only.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, crate::CoreError> {
        if bytes.len() != 20 {
            return Err(crate::CoreError::InvalidObjectId(format!(
                "expected 20-byte SHA-1, got {} bytes",
                bytes.len()
            )));
        }
        let mut out = [0u8; 20];
        out.copy_from_slice(bytes);
        Ok(CommitId(out))
    }
}

impl BlobId {
    /// Build from raw object bytes (see [`CommitId::from_bytes`]).
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, crate::CoreError> {
        if bytes.len() != 20 {
            return Err(crate::CoreError::InvalidObjectId(format!(
                "expected 20-byte SHA-1, got {} bytes",
                bytes.len()
            )));
        }
        let mut out = [0u8; 20];
        out.copy_from_slice(bytes);
        Ok(BlobId(out))
    }
}

impl serde::Serialize for CommitId {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

impl<'de> serde::Deserialize<'de> for CommitId {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let text = String::deserialize(d)?;
        text.parse().map_err(serde::de::Error::custom)
    }
}

impl serde::Serialize for BlobId {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

impl<'de> serde::Deserialize<'de> for BlobId {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let text = String::deserialize(d)?;
        text.parse().map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commit_id_round_trip() {
        let hex = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
        let id: CommitId = hex.parse().unwrap();
        assert_eq!(id.to_string(), hex);
    }

    #[test]
    fn reject_short_ids() {
        assert!("abc123".parse::<CommitId>().is_err());
    }
}

//! On-disk parse cache (`ARCHITECTURE.md` §11).
//!
//! Key: `(blob_oid, language, FINGERPRINT_ALGO_VERSION)`. Layout:
//! `$XDG_CACHE_HOME/semd/v1/symbols/<oid>.bin.zst`, postcard-compressed
//! with zstd. Writes go to a temp file and are renamed into place; readers
//! tolerate missing/corrupt/stale entries (they are misses, never errors).
//! The directory is pruned oldest-first past [`CACHE_LIMIT_BYTES`].

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::SystemTime;

use semd_core::{BlobId, LanguageId, FINGERPRINT_ALGO_VERSION};

use crate::ParsedFile;

/// Cache size cap before LRU pruning (500 MiB).
pub const CACHE_LIMIT_BYTES: u64 = 500 * 1024 * 1024;
/// Prune every N writes: scanning the directory per file would dominate
/// cold runs with thousands of small files.
const PRUNE_EVERY: usize = 256;
/// Hard cap for one decompressed entry; a corrupt frame cannot balloon.
const MAX_ENTRY_BYTES: usize = 64 * 1024 * 1024;

/// Borrowed form used when writing, so `put` does not clone the symbol table.
#[derive(serde::Serialize)]
struct EntryRef<'a> {
    version: u32,
    blob: BlobId,
    language: LanguageId,
    symbols: &'a [semd_core::Symbol],
    had_errors: bool,
}

#[derive(serde::Deserialize)]
struct Entry {
    version: u32,
    blob: BlobId,
    language: LanguageId,
    symbols: Vec<semd_core::Symbol>,
    had_errors: bool,
}

/// A handle to the symbol cache directory.
#[derive(Debug)]
pub struct ParseCache {
    dir: PathBuf,
    writes: AtomicUsize,
    temp_seq: AtomicU64,
}

impl ParseCache {
    /// Open the standard cache location. `None` when no cache root exists
    /// (no `SEMD_CACHE_DIR`, no `XDG_CACHE_HOME` and no `HOME`) or it cannot
    /// be created. `SEMD_CACHE_DIR` replaces the platform root.
    pub fn open_default() -> Option<Self> {
        if let Some(root) = std::env::var_os("SEMD_CACHE_DIR") {
            return Self::open_root(PathBuf::from(root));
        }
        let root = std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))?;
        Self::open_root(root.join("semd"))
    }

    /// Open a cache under `<root>/v1/symbols`. Used by `--cache-dir` and
    /// `SEMD_CACHE_DIR`.
    pub fn open_root(root: PathBuf) -> Option<Self> {
        Self::open_at(root.join("v1").join("symbols")).ok()
    }

    /// Open (creating) an explicit cache directory. Used by tests and the
    /// benchmark harness.
    pub fn open_at(dir: PathBuf) -> std::io::Result<Self> {
        std::fs::create_dir_all(&dir)?;
        Ok(Self {
            dir,
            writes: AtomicUsize::new(0),
            temp_seq: AtomicU64::new(0),
        })
    }

    /// Directory backing this cache.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Look up one parsed file. Stale, corrupt or foreign entries miss.
    pub fn get(&self, blob: &BlobId, language: LanguageId) -> Option<ParsedFile> {
        let bytes = std::fs::read(self.path(blob)).ok()?;
        let decoded = zstd::bulk::decompress(&bytes, MAX_ENTRY_BYTES).ok()?;
        let entry: Entry = postcard::from_bytes(&decoded).ok()?;
        if entry.version != FINGERPRINT_ALGO_VERSION
            || entry.blob != *blob
            || entry.language != language
        {
            return None;
        }
        Some(ParsedFile {
            language: entry.language,
            symbols: entry.symbols,
            had_errors: entry.had_errors,
        })
    }

    /// Store one parsed file. Failures are ignored: the cache is optional.
    pub fn put(&self, blob: &BlobId, parsed: &ParsedFile) {
        let entry = EntryRef {
            version: FINGERPRINT_ALGO_VERSION,
            blob: *blob,
            language: parsed.language,
            symbols: &parsed.symbols,
            had_errors: parsed.had_errors,
        };
        let Ok(raw) = postcard::to_allocvec(&entry) else {
            return;
        };
        let Ok(compressed) = zstd::bulk::compress(&raw, 3) else {
            return;
        };
        let seq = self.temp_seq.fetch_add(1, Ordering::Relaxed);
        let temp = self.dir.join(format!(".tmp-{}-{seq}", std::process::id()));
        if std::fs::write(&temp, &compressed).is_err() {
            let _ = std::fs::remove_file(&temp);
            return;
        }
        if std::fs::rename(&temp, self.path(blob)).is_err() {
            let _ = std::fs::remove_file(&temp);
            return;
        }
        if self.writes.fetch_add(1, Ordering::Relaxed) % PRUNE_EVERY == 0 {
            self.prune();
        }
    }

    fn path(&self, blob: &BlobId) -> PathBuf {
        self.dir.join(format!("{blob}.bin.zst"))
    }

    /// Evict least-recently-modified entries until the directory is under
    /// the cap. Best effort; a concurrent writer may add a file afterwards.
    /// `shortcut:` this is approximate LRU (mtime is last write; reads do
    /// not touch it) — upgrade to access-time tracking only if hit
    /// distribution proves it matters.
    fn prune(&self) {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return;
        };
        let mut files: Vec<(SystemTime, u64, PathBuf)> = Vec::new();
        let mut total = 0u64;
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            let len = meta.len();
            total += len;
            let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            files.push((modified, len, entry.path()));
        }
        if total <= CACHE_LIMIT_BYTES {
            return;
        }
        files.sort();
        for (_, len, path) in files {
            if total <= CACHE_LIMIT_BYTES {
                break;
            }
            if std::fs::remove_file(&path).is_ok() {
                total = total.saturating_sub(len);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use semd_core::RepoPath;

    fn parsed() -> ParsedFile {
        semd_parse_fixture()
    }

    fn semd_parse_fixture() -> ParsedFile {
        crate::extract_file(
            &RepoPath::new("lib.rs"),
            "pub fn answer() -> u32 {\n    42\n}\n",
        )
        .expect("parse")
        .expect("rust")
    }

    fn blob(byte: u8) -> BlobId {
        BlobId([byte; 20])
    }

    #[test]
    fn round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let cache = ParseCache::open_at(dir.path().join("symbols")).unwrap();
        let parsed = parsed();
        cache.put(&blob(1), &parsed);
        let loaded = cache.get(&blob(1), parsed.language).expect("hit");
        assert_eq!(loaded, parsed);
    }

    #[test]
    fn different_language_is_a_miss() {
        let dir = tempfile::tempdir().unwrap();
        let cache = ParseCache::open_at(dir.path().to_path_buf()).unwrap();
        let parsed = parsed();
        cache.put(&blob(2), &parsed);
        assert!(cache.get(&blob(2), LanguageId::Python).is_none());
    }

    #[test]
    fn stale_algorithm_version_is_a_miss() {
        let dir = tempfile::tempdir().unwrap();
        let cache = ParseCache::open_at(dir.path().to_path_buf()).unwrap();
        let parsed = parsed();
        let entry = EntryRef {
            version: FINGERPRINT_ALGO_VERSION + 1,
            blob: blob(3),
            language: parsed.language,
            symbols: &parsed.symbols,
            had_errors: parsed.had_errors,
        };
        let raw = postcard::to_allocvec(&entry).unwrap();
        let compressed = zstd::bulk::compress(&raw, 3).unwrap();
        std::fs::write(cache.path(&blob(3)), compressed).unwrap();
        assert!(cache.get(&blob(3), parsed.language).is_none());
    }

    #[test]
    fn corrupt_entry_is_a_miss() {
        let dir = tempfile::tempdir().unwrap();
        let cache = ParseCache::open_at(dir.path().to_path_buf()).unwrap();
        std::fs::write(cache.path(&blob(4)), b"not a zstd frame").unwrap();
        assert!(cache.get(&blob(4), LanguageId::Rust).is_none());
    }

    #[test]
    fn concurrent_writers_leave_a_readable_entry() {
        let dir = tempfile::tempdir().unwrap();
        let cache = ParseCache::open_at(dir.path().to_path_buf()).unwrap();
        let parsed = parsed();
        std::thread::scope(|scope| {
            for _ in 0..8 {
                let cache = &cache;
                let parsed = &parsed;
                scope.spawn(move || cache.put(&blob(5), parsed));
            }
        });
        assert_eq!(cache.get(&blob(5), parsed.language).as_ref(), Some(&parsed));
    }
}

//! Temporary git repositories for integration tests.

use std::path::{Path, PathBuf};

/// An isolated git repository in a tempdir, with a fixed test identity.
pub struct TestRepo {
    dir: tempfile::TempDir,
    repo: git2::Repository,
}

impl TestRepo {
    /// Create an empty repository (no commits yet).
    pub fn init() -> Self {
        let dir = tempfile::tempdir().expect("tempdir for TestRepo");
        let repo = git2::Repository::init(dir.path()).expect("git init for TestRepo");
        {
            let mut config = repo.config().expect("repo config");
            config
                .set_str("user.name", "semd-test")
                .expect("set user.name");
            config
                .set_str("user.email", "semd-test@example.com")
                .expect("set user.email");
            config.set_str("commit.gpgsign", "false").expect("no gpg");
            config.set_str("init.defaultBranch", "main").ok();
        }
        Self { dir, repo }
    }

    /// Worktree root.
    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    /// Borrow the underlying repository (for branches, tags, ...).
    pub fn repo(&self) -> &git2::Repository {
        &self.repo
    }

    /// Write (or overwrite) a UTF-8 file, creating parent directories.
    pub fn write(&self, rel: &str, content: &str) {
        self.write_bytes(rel, content.as_bytes());
    }

    /// Write (or overwrite) raw bytes.
    pub fn write_bytes(&self, rel: &str, content: &[u8]) {
        let path = self.work_path(rel);
        if let Some(parent) = Path::new(&path).parent() {
            std::fs::create_dir_all(parent).expect("create parent dirs");
        }
        std::fs::write(&path, content).expect("write test file");
    }

    /// Delete a file from the worktree (staged on the next [`commit`](Self::commit)).
    pub fn remove(&self, rel: &str) {
        std::fs::remove_file(self.work_path(rel)).expect("remove test file");
    }

    /// Make a file executable (for mode-change fixtures). No-op on Windows,
    /// which has no executable bit.
    #[cfg(unix)]
    pub fn make_executable(&self, rel: &str) {
        use std::os::unix::fs::PermissionsExt as _;
        let path = self.work_path(rel);
        let mut perms = std::fs::metadata(&path)
            .expect("stat test file")
            .permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&path, perms).expect("chmod test file");
    }

    /// Make a file executable (for mode-change fixtures). No-op on Windows,
    /// which has no executable bit.
    #[cfg(not(unix))]
    pub fn make_executable(&self, _rel: &str) {}

    /// Stage everything (additions, modifications, deletions) and commit.
    /// Returns the full commit SHA as hex. Author/committer timestamps are
    /// fixed so materialized fixtures hash deterministically.
    pub fn commit(&self, message: &str) -> String {
        {
            let mut index = self.repo.index().expect("repo index");
            // Stage deletions of tracked files first.
            let mut missing = Vec::new();
            for entry in index.iter() {
                let bytes = entry.path.clone();
                let rel = String::from_utf8(bytes).expect("utf-8 index path");
                if !self.work_path(&rel).exists() {
                    missing.push(rel);
                }
            }
            for rel in missing {
                index.remove(Path::new(&rel), 0).expect("stage deletion");
            }
            index
                .add_all(["."], git2::IndexAddOption::DEFAULT, None)
                .expect("stage worktree");
            index.write().expect("write index");
        }
        let mut index = self.repo.index().expect("repo index");
        let tree_id = index.write_tree().expect("write tree");
        let tree = self.repo.find_tree(tree_id).expect("find tree");
        let when = git2::Time::new(1_700_000_000, 0);
        let sig =
            git2::Signature::new("semd-test", "semd-test@example.com", &when).expect("signature");
        let head = self.repo.head().ok().and_then(|h| h.peel_to_commit().ok());
        let parents: Vec<&git2::Commit<'_>> = head.iter().collect();
        let oid = self
            .repo
            .commit(Some("HEAD"), &sig, &sig, message, &tree, &parents)
            .expect("commit");
        oid.to_string()
    }

    /// Create a lightweight tag at `HEAD`.
    pub fn tag(&self, name: &str) {
        let head = self
            .repo
            .head()
            .expect("HEAD for tag")
            .peel_to_commit()
            .expect("commit for tag");
        self.repo
            .tag_lightweight(name, head.as_object(), false)
            .expect("tag");
    }

    /// Create a branch at `HEAD`.
    pub fn branch(&self, name: &str) {
        let head = self
            .repo
            .head()
            .expect("HEAD for branch")
            .peel_to_commit()
            .expect("commit for branch");
        self.repo.branch(name, &head, false).expect("branch");
    }

    /// Checkout a branch or commit (detached for SHAs).
    pub fn checkout(&self, rev: &str) {
        let obj = self
            .repo
            .revparse_single(rev)
            .expect("revparse for checkout");
        self.repo.checkout_tree(&obj, None).expect("checkout tree");
        self.repo.set_head_detached(obj.id()).expect("detach HEAD");
    }

    /// Resolve a rev to a full SHA.
    pub fn sha(&self, rev: &str) -> String {
        self.repo
            .revparse_single(rev)
            .expect("revparse for sha")
            .peel_to_commit()
            .expect("peel for sha")
            .id()
            .to_string()
    }

    fn work_path(&self, rel: &str) -> PathBuf {
        self.dir.path().join(rel)
    }
}

/// Absolute worktree path helper for tests that bypass [`TestRepo`].
pub fn work_path(repo: &TestRepo, rel: &str) -> PathBuf {
    repo.path().join(rel)
}

# ADR-0001: Git access through `git2` behind the `semd-git` module

- Status: accepted
- Date: 2026-11-18
- Deciders: project design

## Context

`semd` needs to: discover repositories, resolve revspecs (including merge-base), enumerate tree
diffs, read blobs from the object database, and detect file renames. It must be correct on bare
repos, worktrees, and unusual path encodings, without checking out files.

Options:

1. **`git2` (libgit2 bindings).** Mature, has tree diff + `find_similar` rename detection, ODB
   access, merge-base. Adds a C dependency; libgit2 is GPL-2.0 **with a linking exception**.
2. **`gix` (pure Rust).** Permissive license, no C toolchain, but a larger/churnier API and less
   ergonomic rewrite tracking at the time of writing.
3. **Shell out to `git`.** No dependency, but parsing porcelain/plumbing output, slower startup,
   version-dependent behavior, and quoting/encoding hazards.
4. **Hand-rolled object parsing.** Unreasonable for v1.

## Decision

Use `git2` for all local analysis. Hide it entirely inside `semd-git`, whose public surface is:

```rust
Repo::discover(&Path) -> Result<Repo, GitError>
Repo::resolve(&RevSpec) -> Result<Resolved, GitError>
Repo::diff(&DiffRequest) -> Result<Vec<RawFileChange>, GitError>
```

No backend trait. A trait is only justified when a second implementation exists; adding one now
would leak libgit2 concepts into the abstraction. The module boundary is the seam.

Network fetch for GitHub mode (M7) is the **only** place that may invoke the `git` executable,
because it inherits credential helpers, proxies, and SSH configuration. It must use
`std::process::Command` with argument vectors, never a shell string.

## Consequences

- Fast, correct local diffs and rename detection from day one.
- Build requires a C toolchain unless `git2`'s vendored libgit2 feature is used; release builds
  should use `vendored-libgit2` for reproducibility.
- License: the linking exception makes GPL-2.0 libgit2 compatible with distributing `semd` under
  MIT/Apache-2.0; record this in `deny.toml` and the README. If a strict legal review rejects it,
  switch to `gix` behind the same module surface.
- SHA-256 repositories are unsupported until libgit2 exposes them; detect and error clearly.
- `semd-git` owns all path/encoding normalization; the rest of the codebase sees UTF-8 `RepoPath`.

## Revisit triggers

- A second VCS (Jujutsu, Mercurial) becomes a real requirement.
- `gix` gains a stable, documented replacement for `find_similar` and ODB batch reads, and the
  C build becomes a distribution problem.
- libgit2 fails on a supported platform.

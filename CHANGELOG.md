# Changelog

All notable changes to `semd`. The format follows Keep a Changelog; versions use SemVer.

## [0.1.0] - 2026-12-04

First release. Local git diffs only; GitHub PR mode is not included.

### Added

- Semantic diff for Rust, Python, TypeScript, JavaScript and Go: symbol matching, renames,
  relocations, signature/body/visibility/order deltas, and formatting-only detection.
- File rename/move detection with similarity, and block moves across files.
- Advisory refactor hints (extract/inline/wrapper) with confidence and evidence.
- Semantic, raw, stat, JSON (`schema_version = 1`), compact JSON and TOON renderers.
- Two-column bodies with word-level highlights, four themes, `NO_COLOR`/`TERM=dumb` handling,
  width clamping, and a built-in pager with search and a folder explorer.
- Config discovery and merge: `--config`, `--no-config`, `SEMD_CONFIG`, repo `semd.toml`, user
  `config.toml` (`docs/CLI.md` §8, ADR-0007).
- Parse cache (`--no-cache`, `--cache-dir`, `SEMD_CACHE_DIR`) and `--jobs`/`RAYON_NUM_THREADS`.
- `semd completions <shell>` and `semd man`.
- `cargo xtask dist` local release bundle (binary, completions, man page, `SHA256SUMS`) and a
  tag-driven CI release workflow for Linux, macOS and Windows.
- `#![deny(missing_docs)]` on every library crate, with public items documented.

### Changed

- Default output is the semantic view; `--raw` keeps the unified diff.
- Unknown config keys and invalid values fail with exit 2 instead of being ignored.
- `semd.toml` `[ignore]` and `[github]` sections are rejected until their features ship.

### Known limitations

- Heuristics can misread generated, minified, macro-heavy or heavily duplicated code.
- No type resolution; cross-crate lookalikes can be paired.
- Non-UTF-8 paths are skipped with a reason; SHA-256 repositories are unsupported.
- GitHub PR / remote compare mode (`semd pr`, `semd compare`) is not in this release.
- macOS/Windows artifacts are CI-built with less manual testing than Linux.

### Release process

Crates are internal; v0.1 is binary-only (no `cargo publish`). Tag `v0.1.0` runs
`.github/workflows/release.yml`, which builds each target, generates completions and the man page,
and uploads archives plus `SHA256SUMS`.

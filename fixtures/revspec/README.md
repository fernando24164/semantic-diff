# `fixtures/revspec/*` cases need more than two commits, so they do not fit
# the `old/` + `new/` fixture layout. They are covered as Rust integration
# tests instead:
#
# - `crates/semd-git/tests/revspec.rs`: `two_dot_resolves_both_ends`,
#   `three_dot_resolves_merge_base`, `three_dot_without_merge_base_errors`,
#   plus parse errors, unborn HEAD, `--staged`, and not-a-repo.
#
# When the fixture harness grows multi-commit setup support, these cases
# should move here (M2+).

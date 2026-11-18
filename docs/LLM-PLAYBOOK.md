# LLM PLAYBOOK

How an agent should execute this roadmap. Read `AGENTS.md` first; it has the non-negotiables.
This document is the procedure.

---

## 1. Session loop

```text
1. Orient     read AGENTS.md, ROADMAP status board, milestone section, relevant ARCHITECTURE §
2. Verify     git status is clean; cargo xtask ci is green before you change anything
3. Plan        write a 5–10 line plan in your scratchpad: files, tests, commands
4. Test-first create/modify the fixture or unit test; run it; confirm it fails for the right reason
5. Implement  smallest change that makes the test pass; no future-milestone code
6. Verify     run the milestone acceptance commands, then the full gate
7. Finish     update ROADMAP checkboxes + status board; update docs if a contract changed
8. Hand off   summarize: what changed, what is proven, what is deliberately deferred
```

If a milestone is estimated at 2+ sessions, split it **before** starting: add `M3.1`/`M3.2` to the
roadmap with disjoint deliverables, or stop mid-milestone with the repo green and report exactly
where you stopped.

---

## 2. Fixture-first recipe

Fixtures are the primary specification. For a semantic behavior:

1. Create `fixtures/<lang>/<case>/old/` and `new/` with the smallest source that demonstrates the
   behavior.
2. Write `facts.json` with only the assertions that matter (subset match):
   ```json
   {
     "files": [{
       "status": { "kind": "modified" },
       "symbols": [{
         "name": { "from": "parse_jwt", "to": "parse_token" },
         "body": null,
         "location": null,
         "evidence": ["exact_body"]
       }]
     }]
   }
   ```
3. Add `stdout.txt` later (M5), rendered with `--theme mono --width 80`.
4. Run:
   ```bash
   cargo xtask fixtures --filter <lang>/<case>
   ```
   It must fail because the behavior does not exist yet. Paste the failure into your reasoning,
   then implement.

Rules:

- One fixture = one behavior. Do not build a mega-fixture that asserts five unrelated things.
- Negative fixtures (`fixtures/noise/`) are as important as positive ones.
- Never weaken `facts.json` to make a test pass. If the behavior is wrong, fix the code or write
  `docs/questions/Mx-*.md` and stop.
- Keep fixture sources tiny (< 40 lines each) and format them deterministically.

---

## 3. Implementation order inside a milestone

Prefer this order; it keeps each crate testable in isolation:

1. `semd-core` types (only if the milestone needs them) + serde round-trip tests.
2. `semd-git` data acquisition (M1, M2) with `TestRepo` integration tests.
3. `semd-parse` extraction + normalization with pure unit tests (M3, M6).
4. `semd-analyze` pure functions with synthetic `ParsedFile`s, then the pipeline.
5. `semd-render` with a hand-built `ChangeSet` (no git needed) + snapshots.
6. CLI wiring last, thin: args → call → render → exit code.

This ordering means a renderer bug never requires a git repository to reproduce, and a parser bug
never requires a terminal.

---

## 4. Verification commands

```bash
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo xtask fixtures                 # semantic fixture matrix
cargo xtask ci                       # everything CI runs
```

Milestone-specific acceptance commands are in `docs/ROADMAP.md`; run them exactly and capture the
output. For rendering snapshots, review the diff before accepting:

```bash
INSTA_UPDATE=always cargo test -p semd-render
git diff -- '*.snap' 'fixtures/**/stdout.txt'
```

Do not blanket-accept snapshots. If a snapshot changes unexpectedly, that is a finding.

Determinism check (every milestone that touches output):

```bash
for i in 1 2 3; do <command> | sha256sum; done
```

---

## 5. Dependency policy

Before adding a crate:

1. Check `ARCHITECTURE.md` §14 — maybe it is already chosen.
2. If new, write in the PR description: purpose, size/build impact, license, alternatives
   considered, why the standard library or an existing dependency is insufficient.
3. Add it to the workspace `[workspace.dependencies]` and the §14 table.
4. `cargo deny check` must pass.
5. Prefer crates that are pure Rust, actively maintained, and permissively licensed.

Never add a dependency for something under ~50 lines of straightforward code (e.g. ANSI stripping
helpers, a single hash function). Do not write your own parser, diff algorithm, or terminal
styling library.

---

## 6. Contract changes

Public contracts:

- types in `semd-core` §5 of the architecture,
- `semd-git`'s `Repo::{discover, resolve, diff}` surface,
- CLI flags in `docs/CLI.md`,
- JSON `schema_version = 1`.

If a milestone cannot be implemented without changing one:

1. Stop.
2. Write the reason and the proposed change in `docs/questions/Mx-contract.md`.
3. If you are confident it is correct, update `ARCHITECTURE.md` + `CLI.md` + add an ADR **in the
   same PR**; otherwise ask the human.
4. JSON: additive only. A rename/removal/type change requires `schema_version = 2` and a migration
   note — do not do this casually.

---

## 7. Commit and PR hygiene

Commit sequence for a milestone (example):

```text
test(m4): add rust rename-and-move fixture
feat(core): add SymbolDelta and Evidence types
feat(analyze): match symbols by exact body and fuzzy sketch
feat(render): minimal semantic symbol rows
docs(roadmap): complete M4
```

Rules:

- Conventional commits, imperative subject, ≤ 72 chars.
- No mixed commits ("fix tests + refactor + feature").
- Keep `cargo xtask ci` green at every commit that could be bisected.
- Do not reformat untouched files.
- PR body: milestone link, demo output, acceptance commands run, deviations from the spec,
  deferred items.

---

## 8. When you are stuck

Write a blocker file instead of guessing:

```markdown
<!-- docs/questions/M4-ambiguity-guard.md -->
# Question: duplicate body guard for identical trait impls

## Context
M4, fixtures/rust/noise/trait-impls. Three `impl Display for X` bodies are token-identical.

## Options
A. Skip matching entirely (current spec: limit 2).
B. Match by qualified name only.
C. Raise limit to 10.

## Recommendation
A + B, because ...

## Blocked work
M4 matching, fixtures/noise/trait-impls.
```

Then stop and report. Guessing around a contract produces code that later milestones must undo.

---

## 9. Prompt templates

### Start a milestone

```text
You are implementing milestone M3 of semd, a Rust semantic git diff CLI.

Read, in order:
- AGENTS.md
- docs/ROADMAP.md (status board + M3 section + global rules)
- docs/ARCHITECTURE.md §§1–6 and §12
- docs/ADR/0002-tree-sitter.md and 0003-symbol-identity.md

Implement ONLY M3. Follow the test-first loop in docs/LLM-PLAYBOOK.md. Do not start M4.
Before coding, reply with a short plan and the exact acceptance commands you will run.
Run `cargo xtask ci` at the end and report: files changed, tests added, acceptance output,
anything deferred.
```

### Fixture-first sub-task

```text
Add fixtures/rust/rename-and-move/{old,new,facts.json} for this scenario:
- auth.rs contains `fn parse_jwt(token: &str) -> Result<Claims>`;
- session.rs contains it renamed `parse_token`, body unchanged, line numbers shifted.
The fixture must fail on the current implementation for the right reason. Do not change src/.
Show me the failure output.
```

### Handoff / continuation

```text
Continue semd milestone M4 in this worktree. Start by running `git status` and `cargo xtask ci`.
Read docs/questions/M4-*.md if present. The last completed step was: <step>.
Remaining: <steps>. Constraints: <contracts>. Finish with the M4 acceptance commands and update
the roadmap checkboxes. Do not begin M5.
```

---

## 10. Review checklist (self-review before handoff)

- [ ] Does the diff do only this milestone?
- [ ] Is every new branch/path covered by a fixture or unit test?
- [ ] Are errors typed and contextual? Any `unwrap`/`expect`/`panic!` in libraries? (grep)
- [ ] Any `dbg!`, `println!`, `TODO`, `FIXME` left behind?
- [ ] Is output deterministic across two runs? Across `--jobs 1` and `--jobs 8`?
- [ ] Is the JSON valid and additive? Does `jq` acceptance pass?
- [ ] Do skipped files explain themselves?
- [ ] Are limits respected (file size, symbols, hints)?
- [ ] Does the roadmap reflect reality (status/checkboxes)?
- [ ] Would the next agent know exactly what to do from the PR description?

---

## 11. Anti-patterns

| Anti-pattern | Consequence | Do instead |
|---|---|---|
| Implementing M5 rendering while doing M4 matching | Huge unreviewable diff, unstable contracts | Finish M4 with mono output only |
| Matching symbols by name similarity (`parse_jwt` ≈ `parse_token`) | Invents renames | Require body/shape evidence |
| Using `HashMap` iteration for output | Non-deterministic snapshots | `BTreeMap` or sort before render |
| Parsing the whole repo to diff two files | Minutes-long runs | Parse only changed files + rename candidates |
| Treating comments as code tokens | Comment edits reported as refactors | Comments are trivia; docs tracked separately |
| Reporting line shifts as symbol moves | Noise on every insertion | Path change only, or hash-equal + independent evidence |
| Hiding added/removed under `--only` | User misses changes | Header always shows full totals |
| Cooking confidence numbers to look nice | User trusts a lie | Report estimated Jaccard + `evidence` honestly |
| Caching without an algorithm version | Stale, wrong results after upgrades | Include `FINGERPRINT_ALGO_VERSION` in the key |
| Shelling out to `git` for everything | Slow, parsing bugs, injection risk | `git2` in analysis; `git` only for network fetch |

---

## 12. Agent budget and context hygiene

- Read only the architecture sections your milestone references; the document is long on purpose
  but not all of it is relevant at once.
- Keep a scratch list of acceptance commands; run them from the repo root, not a subdirectory.
- Prefer `cargo test -p <crate>` while iterating; run the workspace gate before finishing.
- Do not "clean up" unrelated code to make the diff look nicer. Note it in the backlog instead.
- When a build error is caused by a dependency version, pin the version in the workspace and note
  it in the PR; do not downgrade the whole toolchain.

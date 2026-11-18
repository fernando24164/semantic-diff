# ADR-0003: Symbol identity, fingerprints, and confidence

- Status: accepted
- Date: 2026-11-18

## Context

To say "this function moved/renamed" across two revisions, we must decide when an old symbol and a
new symbol are "the same thing". Names change, bodies change, files move, and formatting is
unstable. Any rule will sometimes be wrong; the product must make uncertainty visible instead of
hiding it.

## Decision

### Identity is evidence-based, not path-based

A symbol is matched by a pipeline of increasingly weak evidence:

1. same file + same kind + same name → same symbol (body may differ);
2. same kind + equal normalized body hash → same symbol, possibly renamed/relocated;
3. same kind + MinHash Jaccard ≥ threshold → same symbol with confidence = similarity;
4. otherwise → added/removed.

Path and line changes never create identity by themselves. Line shifts alone are not moves.

### Fingerprints

| Hash | Contents | Purpose |
|---|---|---|
| `body_exact` | BLAKE3 of normalized body tokens (comments/trivia dropped, `,`/`;` dropped, literals kept) | exact rename/move detection, formatting-immunity |
| `shape_exact` | token classes only (`<id>`, `<lit>`), punctuation kept | structural similarity independent of names |
| `signature_exact` | normalized signature tokens, own name excluded | signature-change detection without false renames |
| `doc_exact` | normalized doc comments | supporting evidence, never decisive |

MinHash: 64 permutations over 5-token shingles, fixed seeds derived from a version constant.
Similarity is the fraction of equal minima (estimated Jaccard). Used only for symbols with ≥ 20
tokens; smaller symbols require exact hashes, which prevents two-line getters from matching each
other.

Normalization drops comments and `,`/`;` because rustfmt/gofmt add and remove trailing separators.
This makes a formatting-only edit produce **no** body delta, which is a feature: the user sees
the changed lines in the raw hunk and a `reformatted` marker if the edit intersects a symbol span,
but is not told a function was rewritten.

### Ambiguity guard

If an exact body hash occurs more than `duplicate_body_limit` (default 2) times among unmatched
symbols, it is ambiguous (generated getters, trait impls, boilerplate). In that case match only by
name; otherwise report added/removed. A plausible-looking but wrong pairing is worse than no
pairing.

### Confidence

- `ExactBody` / equal `shape_exact` → confidence 1.0.
- Fuzzy → estimated Jaccard, exposed as-is (rounded to 3 decimals), not "adjusted" to look nicer.
- Every delta carries `evidence: [ExactName | ExactBody | ExactShape | Fuzzy{..} | Chunk{..}]`.
- UI thresholds only affect display: `< 0.75` is labeled "possible"; JSON always contains the
  number.

### Deltas are composable

One symbol can be renamed, relocated, and signature-changed simultaneously. Represent `old/new`
plus optional `name`, `location`, `signature`, `body`, `visibility`, `order`, `refactor` parts —
not a single enum where one aspect wins. The renderer chooses a primary label; JSON loses nothing.

## Consequences

- Formatting noise disappears from the semantic view; raw diff still shows it.
- Ambiguous boilerplate produces no false rename claims, at the cost of missing some true moves.
- Token-level heuristics can still be fooled by copy-paste; confidence and raw fallback are the
  mitigation.
- Changing normalization/hash inputs requires bumping `FINGERPRINT_ALGO_VERSION` (and the cache
  key), plus re-baselining fixtures.

## Revisit triggers

- Users report systematic false positives in a language/pattern (add a fixture + adjust threshold).
- Type-aware mode lands (`--precise`); it can supersede fuzzy evidence when available, but the
  heuristic path remains the default.

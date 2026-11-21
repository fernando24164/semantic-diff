//! Symbol matching and delta construction (`ARCHITECTURE.md` §6.5).
//!
//! Two phases, fully deterministic (all candidate orderings are sorted):
//!
//! - **A — within each file pair**: identity (kind+name+scope), exact body
//!   (ambiguity-guarded), fuzzy sketch (≥ `min_similarity`), residual.
//! - **B — across files**: exact-body index (ambiguity-guarded, name-only
//!   fallback), fuzzy (≥ `cross_file_min_similarity`), residual.
//!
//! Location always carries both spans; a relocation is reported iff the
//! paths differ (pure line shifts never relocate). `name` is always set.

use std::collections::BTreeMap;

use semd_core::{
    round3, BodyChange, Evidence, Hunk, LineSpan, LocationChange, NameChange, OrderChange,
    SignatureChange, Symbol, SymbolDelta, SymbolId, VisibilityChange,
};

use crate::{
    files::FileWork,
    similarity::{line_overlap, sketch_similarity, token_ratio},
};

/// Match every file's symbols and fill `change.symbols` (sorted).
pub fn match_files(works: &mut [FileWork], config: &semd_core::AnalysisConfig) {
    let mut within: Vec<WithinPair> = Vec::new();
    let mut pool: Vec<PoolSym> = Vec::new();
    for (i, work) in works.iter().enumerate() {
        match_within_file(i, work, config, &mut within, &mut pool);
    }
    let cross = match_across_files(works, pool, config);

    // Order ranks for within-file pairs: position among matched pairs by
    // old order vs new order (insertions of unmatched symbols don't shift
    // matched-relative ranks).
    let mut order_of: BTreeMap<(usize, usize, usize), OrderChange> = BTreeMap::new();
    {
        let mut by_file: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (k, p) in within.iter().enumerate() {
            by_file.entry(p.file).or_default().push(k);
        }
        for (file, keys) in by_file {
            let old_syms = &works[file]
                .old
                .as_ref()
                .expect("within-file pair has old")
                .symbols;
            let new_syms = &works[file]
                .new
                .as_ref()
                .expect("within-file pair has new")
                .symbols;
            let mut by_old = keys.clone();
            let mut by_new = keys.clone();
            by_old.sort_by_key(|&k| old_syms[within[k].old_idx].span.start);
            by_new.sort_by_key(|&k| new_syms[within[k].new_idx].span.start);
            let mut rank_new: BTreeMap<usize, usize> = BTreeMap::new();
            for (r, k) in by_new.iter().enumerate() {
                rank_new.insert(*k, r);
            }
            for (r_old, k) in by_old.iter().enumerate() {
                let r_new = rank_new[k];
                if r_old != r_new {
                    order_of.insert(
                        (file, within[*k].old_idx, within[*k].new_idx),
                        OrderChange {
                            from_index: r_old as u32,
                            to_index: r_new as u32,
                        },
                    );
                }
            }
        }
    }

    for pair in within {
        let work = &works[pair.file];
        let order = order_of
            .get(&(pair.file, pair.old_idx, pair.new_idx))
            .cloned();
        if let Some(delta) = build_delta(
            work,
            Some(pair.old_idx),
            Some(pair.new_idx),
            pair.evidence,
            pair.fuzzy,
            order,
        ) {
            works[pair.file].change.symbols.push(delta);
        }
    }
    for pair in cross {
        if let Some(delta) = build_delta(
            &works[pair.file],
            pair.old_idx,
            pair.new_idx,
            pair.evidence,
            pair.fuzzy,
            None,
        ) {
            let file = pair.file;
            works[file].change.symbols.push(delta);
        }
    }
    // Residual pool entries became added/removed inside match_across_files
    // (it pushes their deltas directly).
    for work in works.iter_mut() {
        sort_symbols(&mut work.change.symbols);
    }
}

/// A matched pair (within-file or cross-file).
struct Pair {
    file: usize,
    old_idx: Option<usize>,
    new_idx: Option<usize>,
    evidence: Vec<Evidence>,
    fuzzy: Option<f32>,
}

/// Within-file pair (both sides present).
struct WithinPair {
    file: usize,
    old_idx: usize,
    new_idx: usize,
    evidence: Vec<Evidence>,
    fuzzy: Option<f32>,
}

/// An unmatched symbol awaiting cross-file matching.
struct PoolSym {
    file: usize,
    old_idx: Option<usize>,
    new_idx: Option<usize>,
}

fn scope_of(qualified: &str) -> &str {
    qualified.rsplit_once("::").map(|(s, _)| s).unwrap_or("")
}

/// Identity key: kind + name + scope.
fn identity_of(sym: &Symbol) -> (semd_core::SymbolKind, &str, &str) {
    (
        sym.kind.clone(),
        sym.name.as_str(),
        scope_of(sym.qualified_name.as_str()),
    )
}

/// Within-file matching for one file pair.
fn match_within_file(
    file: usize,
    work: &FileWork,
    config: &semd_core::AnalysisConfig,
    within: &mut Vec<WithinPair>,
    pool: &mut Vec<PoolSym>,
) {
    let (Some(old_p), Some(new_p)) = (work.old.as_ref(), work.new.as_ref()) else {
        // Added/deleted file: everything joins the cross-file pool.
        if let Some(old_p) = work.old.as_ref() {
            for idx in 0..old_p.symbols.len() {
                pool.push(PoolSym {
                    file,
                    old_idx: Some(idx),
                    new_idx: None,
                });
            }
        }
        if let Some(new_p) = work.new.as_ref() {
            for idx in 0..new_p.symbols.len() {
                pool.push(PoolSym {
                    file,
                    old_idx: None,
                    new_idx: Some(idx),
                });
            }
        }
        return;
    };

    let mut used_old = vec![false; old_p.symbols.len()];
    let mut used_new = vec![false; new_p.symbols.len()];
    let mut pairs: Vec<(usize, usize, Vec<Evidence>, Option<f32>)> = Vec::new();

    // Step 1: identity — kind + name + scope (overloads pair in span order).
    let mut old_by_id: BTreeMap<(semd_core::SymbolKind, &str, &str), Vec<usize>> = BTreeMap::new();
    for (i, s) in old_p.symbols.iter().enumerate() {
        old_by_id.entry(identity_of(s)).or_default().push(i);
    }
    let mut new_by_id: BTreeMap<(semd_core::SymbolKind, &str, &str), Vec<usize>> = BTreeMap::new();
    for (i, s) in new_p.symbols.iter().enumerate() {
        new_by_id.entry(identity_of(s)).or_default().push(i);
    }
    for (key, olds) in &old_by_id {
        if let Some(news) = new_by_id.get(key) {
            let mut olds = olds.clone();
            let mut news = news.clone();
            olds.sort_by_key(|&i| old_p.symbols[i].span.start);
            news.sort_by_key(|&i| new_p.symbols[i].span.start);
            for (o, n) in olds.into_iter().zip(news) {
                if !used_old[o] && !used_new[n] {
                    used_old[o] = true;
                    used_new[n] = true;
                    pairs.push((
                        o,
                        n,
                        identity_evidence(&old_p.symbols[o], &new_p.symbols[n]),
                        None,
                    ));
                }
            }
        }
    }

    // Step 2: exact body (ambiguity-guarded).
    exact_body_pairs(
        &old_p.symbols,
        &new_p.symbols,
        &mut used_old,
        &mut used_new,
        config.duplicate_body_limit,
        &mut pairs,
        false,
    );

    // Step 3: fuzzy sketch (within-file thresholds).
    fuzzy_pairs(
        &old_p.symbols,
        &new_p.symbols,
        &mut used_old,
        &mut used_new,
        config.min_similarity,
        0.6,
        &mut pairs,
    );

    for (o, n, evidence, fuzzy) in pairs {
        within.push(WithinPair {
            file,
            old_idx: o,
            new_idx: n,
            evidence,
            fuzzy,
        });
    }
    for (i, used) in used_old.iter().enumerate() {
        if !used {
            pool.push(PoolSym {
                file,
                old_idx: Some(i),
                new_idx: None,
            });
        }
    }
    for (i, used) in used_new.iter().enumerate() {
        if !used {
            pool.push(PoolSym {
                file,
                old_idx: None,
                new_idx: Some(i),
            });
        }
    }
}

fn identity_evidence(old: &Symbol, new: &Symbol) -> Vec<Evidence> {
    let mut evidence = vec![Evidence::ExactName];
    if old.fingerprint.body_exact == new.fingerprint.body_exact {
        evidence.push(Evidence::ExactBody);
    }
    if old.fingerprint.shape_exact == new.fingerprint.shape_exact {
        evidence.push(Evidence::ExactShape);
    }
    evidence
}

/// Exact `(kind, body)` groups: unmatched old and new indices per key.
type BodyGroups = BTreeMap<(semd_core::SymbolKind, [u8; 32]), (Vec<usize>, Vec<usize>)>;

/// Exact `(kind, body_exact)` pairing with the duplicate-body ambiguity
/// guard. When `name_only_fallback` is set (cross-file), ambiguous hashes
/// still pair same `(kind, name)` entries (relocations), never invented
/// cross-name claims.
fn exact_body_pairs(
    old_syms: &[Symbol],
    new_syms: &[Symbol],
    used_old: &mut [bool],
    used_new: &mut [bool],
    limit: usize,
    pairs: &mut Vec<(usize, usize, Vec<Evidence>, Option<f32>)>,
    name_only_fallback: bool,
) {
    let mut groups: BodyGroups = BodyGroups::new();
    for (i, s) in old_syms.iter().enumerate() {
        if !used_old[i] {
            groups
                .entry((s.kind.clone(), s.fingerprint.body_exact))
                .or_default()
                .0
                .push(i);
        }
    }
    for (i, s) in new_syms.iter().enumerate() {
        if !used_new[i] {
            groups
                .entry((s.kind.clone(), s.fingerprint.body_exact))
                .or_default()
                .1
                .push(i);
        }
    }
    for ((_, _), (olds, news)) in groups {
        if olds.len() + news.len() > limit {
            if name_only_fallback {
                // Same kind+name only (relocation); deterministic order.
                let mut olds = olds;
                let mut news = news;
                olds.sort_by_key(|&i| (old_syms[i].name.clone(), old_syms[i].span.start));
                news.sort_by_key(|&i| (new_syms[i].name.clone(), new_syms[i].span.start));
                for o in olds {
                    if used_old[o] {
                        continue;
                    }
                    if let Some(n) = news.iter().find(|&&n| {
                        !used_new[n]
                            && new_syms[n].kind == old_syms[o].kind
                            && new_syms[n].name == old_syms[o].name
                    }) {
                        let n = *n;
                        used_old[o] = true;
                        used_new[n] = true;
                        pairs.push((o, n, identity_evidence(&old_syms[o], &new_syms[n]), None));
                    }
                }
            }
            continue;
        }
        let mut olds = olds;
        let mut news = news;
        olds.sort_by_key(|&i| old_syms[i].span.start);
        news.sort_by_key(|&i| new_syms[i].span.start);
        for (o, n) in olds.into_iter().zip(news) {
            if !used_old[o] && !used_new[n] {
                used_old[o] = true;
                used_new[n] = true;
                let mut evidence = vec![Evidence::ExactBody];
                if old_syms[o].fingerprint.shape_exact == new_syms[n].fingerprint.shape_exact {
                    evidence.push(Evidence::ExactShape);
                }
                if old_syms[o].name == new_syms[n].name {
                    evidence.push(Evidence::ExactName);
                }
                pairs.push((o, n, evidence, None));
            }
        }
    }
}

/// Greedy best-first fuzzy pairing over MinHash sketches.
fn fuzzy_pairs(
    old_syms: &[Symbol],
    new_syms: &[Symbol],
    used_old: &mut [bool],
    used_new: &mut [bool],
    min_similarity: f32,
    min_ratio: f32,
    pairs: &mut Vec<(usize, usize, Vec<Evidence>, Option<f32>)>,
) {
    let mut candidates: Vec<(u32, usize, usize, f32)> = Vec::new();
    for (o, old_sym) in old_syms.iter().enumerate() {
        if used_old[o] {
            continue;
        }
        let mut compared = 0;
        let mut news: Vec<usize> = (0..new_syms.len()).filter(|&n| !used_new[n]).collect();
        news.sort_by_key(|&n| (new_syms[n].span.start, new_syms[n].name.clone()));
        for n in news {
            if compared >= 200 {
                break;
            }
            let new_sym = &new_syms[n];
            if old_sym.kind != new_sym.kind {
                continue;
            }
            let Some(ratio) = token_ratio(
                old_sym.fingerprint.token_count,
                new_sym.fingerprint.token_count,
            ) else {
                continue;
            };
            if ratio < min_ratio {
                continue;
            }
            let Some(sim) = sketch_similarity(&old_sym.fingerprint, &new_sym.fingerprint) else {
                continue;
            };
            compared += 1;
            if sim >= min_similarity {
                candidates.push(((sim * 1000.0) as u32, o, n, sim));
            }
        }
    }
    // Best-first, deterministic tie-breaks (ARCH §6.5).
    candidates.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    for (_, o, n, sim) in candidates {
        if !used_old[o] && !used_new[n] {
            used_old[o] = true;
            used_new[n] = true;
            let mut evidence = vec![Evidence::Fuzzy {
                similarity: round3(sim),
            }];
            if old_syms[o].fingerprint.shape_exact == new_syms[n].fingerprint.shape_exact {
                evidence.push(Evidence::ExactShape);
            }
            if old_syms[o].name == new_syms[n].name {
                evidence.push(Evidence::ExactName);
            }
            pairs.push((o, n, evidence, Some(sim)));
        }
    }
}

/// Cross-file matching over the residual pool. Returns matched pairs;
/// leftovers become added/removed deltas pushed directly to their files.
fn match_across_files(
    works: &mut [FileWork],
    pool: Vec<PoolSym>,
    config: &semd_core::AnalysisConfig,
) -> Vec<Pair> {
    // Split pool into owned vectors per side for indexed matching.
    let mut olds: Vec<(usize, usize)> = Vec::new(); // (file, sym idx)
    let mut news: Vec<(usize, usize)> = Vec::new();
    for p in pool {
        match (p.old_idx, p.new_idx) {
            (Some(o), None) => olds.push((p.file, o)),
            (None, Some(n)) => news.push((p.file, n)),
            _ => {}
        }
    }
    // Deterministic order before any greedy pass.
    olds.sort_by(|a, b| {
        sym_key(works, a.0, Some(a.1), None).cmp(&sym_key(works, b.0, Some(b.1), None))
    });
    news.sort_by(|a, b| {
        sym_key(works, a.0, None, Some(a.1)).cmp(&sym_key(works, b.0, None, Some(b.1)))
    });

    let mut used_old = vec![false; olds.len()];
    let mut used_new = vec![false; news.len()];
    let mut pairs: Vec<(usize, usize, Vec<Evidence>, Option<f32>)> = Vec::new();

    // Exact body index with the ambiguity guard.
    exact_body_cross(
        works,
        &olds,
        &news,
        &mut used_old,
        &mut used_new,
        config.duplicate_body_limit,
        &mut pairs,
    );
    // Fuzzy cross-file pass.
    fuzzy_cross(
        works,
        &olds,
        &news,
        &mut used_old,
        &mut used_new,
        config,
        &mut pairs,
    );

    let mut out: Vec<Pair> = Vec::new();
    for (oi, ni, evidence, fuzzy) in pairs {
        out.push(Pair {
            file: news[ni].0,
            old_idx: Some(olds[oi].1),
            new_idx: Some(news[ni].1),
            evidence,
            fuzzy,
        });
        // File attribution: the destination file owns the delta, but the
        // old symbol lives in another file. Deltas render under the file
        // that owns the NEW side (added side for pure removals: old file).
        let _ = oi;
    }
    // Residuals → added/removed on their own file.
    for (k, (file, idx)) in olds.iter().enumerate() {
        if !used_old[k] {
            let file_idx = *file;
            if let Some(delta) =
                build_delta(&works[file_idx], Some(*idx), None, Vec::new(), None, None)
            {
                works[file_idx].change.symbols.push(delta);
            }
        }
    }
    for (k, (file, idx)) in news.iter().enumerate() {
        if !used_new[k] {
            let file_idx = *file;
            if let Some(delta) =
                build_delta(&works[file_idx], None, Some(*idx), Vec::new(), None, None)
            {
                works[file_idx].change.symbols.push(delta);
            }
            let _ = idx;
        }
    }
    out
}

/// Sort key for deterministic pool order: (path, span start, name).
fn sym_key(
    works: &[FileWork],
    file: usize,
    old_idx: Option<usize>,
    new_idx: Option<usize>,
) -> (String, u32, String) {
    let work = &works[file];
    if let Some(i) = old_idx {
        if let Some(parsed) = work.old.as_ref() {
            let s = &parsed.symbols[i];
            let path = work
                .old_path
                .as_ref()
                .map(|p| p.0.clone())
                .unwrap_or_default();
            return (path, s.span.start, s.name.clone());
        }
    }
    if let Some(i) = new_idx {
        if let Some(parsed) = work.new.as_ref() {
            let s = &parsed.symbols[i];
            let path = work
                .new_path
                .as_ref()
                .map(|p| p.0.clone())
                .unwrap_or_default();
            return (path, s.span.start, s.name.clone());
        }
    }
    (String::new(), 0, String::new())
}

/// Exact-body cross-file pairing. `olds`/`news` are pool entries;
/// `used_*` and `pairs` use pool positions.
fn exact_body_cross(
    works: &[FileWork],
    olds: &[(usize, usize)],
    news: &[(usize, usize)],
    used_old: &mut [bool],
    used_new: &mut [bool],
    limit: usize,
    pairs: &mut Vec<(usize, usize, Vec<Evidence>, Option<f32>)>,
) {
    let sym = |file: usize, old: bool, idx: usize| -> &Symbol {
        if old {
            &works[file].old.as_ref().expect("pool old parsed").symbols[idx]
        } else {
            &works[file].new.as_ref().expect("pool new parsed").symbols[idx]
        }
    };
    let mut groups: BodyGroups = BodyGroups::new();
    for (k, (file, idx)) in olds.iter().enumerate() {
        let s = sym(*file, true, *idx);
        groups
            .entry((s.kind.clone(), s.fingerprint.body_exact))
            .or_default()
            .0
            .push(k);
    }
    for (k, (file, idx)) in news.iter().enumerate() {
        let s = sym(*file, false, *idx);
        groups
            .entry((s.kind.clone(), s.fingerprint.body_exact))
            .or_default()
            .1
            .push(k);
    }
    for ((_, _), (old_keys, new_keys)) in groups {
        if old_keys.len() + new_keys.len() > limit {
            // Ambiguous: same kind+name only (relocation), never invented.
            for ok in old_keys {
                if used_old[ok] {
                    continue;
                }
                let (ofile, oidx) = olds[ok];
                let osym = sym(ofile, true, oidx);
                // Prefer same basename, then same directory, then nearest.
                let mut cands: Vec<usize> = new_keys
                    .iter()
                    .filter(|&&nk| {
                        !used_new[nk] && {
                            let (_, nidx) = news[nk];
                            let nsym = sym(news[nk].0, false, nidx);
                            nsym.kind == osym.kind && nsym.name == osym.name
                        }
                    })
                    .copied()
                    .collect();
                cands.sort_by_key(|&nk| {
                    let (nfile, nidx) = news[nk];
                    let nsym = sym(nfile, false, nidx);
                    let opath = works[ofile]
                        .old_path
                        .as_ref()
                        .map(|p| p.0.as_str())
                        .unwrap_or("");
                    let npath = works[nfile]
                        .new_path
                        .as_ref()
                        .map(|p| p.0.as_str())
                        .unwrap_or("");
                    (
                        basename(opath) != basename(npath),
                        dirname(opath) != dirname(npath),
                        nsym.span.start.abs_diff(osym.span.start),
                        npath.to_owned(),
                    )
                });
                if let Some(&nk) = cands.first() {
                    used_old[ok] = true;
                    used_new[nk] = true;
                    let (nfile, nidx) = news[nk];
                    let nsym = sym(nfile, false, nidx);
                    let mut evidence = vec![Evidence::ExactName];
                    if nsym.fingerprint.body_exact == osym.fingerprint.body_exact {
                        evidence.push(Evidence::ExactBody);
                    }
                    if nsym.fingerprint.shape_exact == osym.fingerprint.shape_exact {
                        evidence.push(Evidence::ExactShape);
                    }
                    pairs.push((ok, nk, evidence, None));
                }
            }
            continue;
        }
        // Unambiguous: prefer same basename, then directory, then nearest.
        let mut old_keys = old_keys;
        old_keys.sort();
        for ok in old_keys {
            if used_old[ok] {
                continue;
            }
            let (ofile, oidx) = olds[ok];
            let osym = sym(ofile, true, oidx);
            let mut cands: Vec<usize> = new_keys
                .iter()
                .filter(|&&nk| !used_new[nk])
                .copied()
                .collect();
            cands.sort_by_key(|&nk| {
                let (nfile, nidx) = news[nk];
                let nsym = sym(nfile, false, nidx);
                let opath = works[ofile]
                    .old_path
                    .as_ref()
                    .map(|p| p.0.as_str())
                    .unwrap_or("");
                let npath = works[nfile]
                    .new_path
                    .as_ref()
                    .map(|p| p.0.as_str())
                    .unwrap_or("");
                (
                    basename(opath) != basename(npath),
                    dirname(opath) != dirname(npath),
                    nsym.span.start.abs_diff(osym.span.start),
                    npath.to_owned(),
                    nsym.name.clone(),
                )
            });
            if let Some(&nk) = cands.first() {
                used_old[ok] = true;
                used_new[nk] = true;
                let (nfile, nidx) = news[nk];
                let nsym = sym(nfile, false, nidx);
                let mut evidence = vec![Evidence::ExactBody];
                if nsym.fingerprint.shape_exact == osym.fingerprint.shape_exact {
                    evidence.push(Evidence::ExactShape);
                }
                if nsym.name == osym.name {
                    evidence.push(Evidence::ExactName);
                }
                pairs.push((ok, nk, evidence, None));
            }
        }
    }
}

/// Fuzzy cross-file pairing (≥ cross_file_min_similarity, ratio ≥ 0.8).
fn fuzzy_cross(
    works: &[FileWork],
    olds: &[(usize, usize)],
    news: &[(usize, usize)],
    used_old: &mut [bool],
    used_new: &mut [bool],
    config: &semd_core::AnalysisConfig,
    pairs: &mut Vec<(usize, usize, Vec<Evidence>, Option<f32>)>,
) {
    let sym = |file: usize, old: bool, idx: usize| -> &Symbol {
        if old {
            &works[file].old.as_ref().expect("pool old parsed").symbols[idx]
        } else {
            &works[file].new.as_ref().expect("pool new parsed").symbols[idx]
        }
    };
    let mut candidates: Vec<(u32, usize, usize, f32)> = Vec::new();
    for (ok, (ofile, oidx)) in olds.iter().enumerate() {
        if used_old[ok] {
            continue;
        }
        let osym = sym(*ofile, true, *oidx);
        let mut compared = 0;
        for (nk, (nfile, nidx)) in news.iter().enumerate() {
            if used_new[nk] || compared >= 200 {
                continue;
            }
            let nsym = sym(*nfile, false, *nidx);
            if nsym.kind != osym.kind {
                continue;
            }
            let Some(ratio) =
                token_ratio(osym.fingerprint.token_count, nsym.fingerprint.token_count)
            else {
                continue;
            };
            if ratio < 0.8 {
                continue;
            }
            let Some(sim) = sketch_similarity(&osym.fingerprint, &nsym.fingerprint) else {
                continue;
            };
            compared += 1;
            if sim >= config.cross_file_min_similarity {
                candidates.push(((sim * 1000.0) as u32, ok, nk, sim));
            }
        }
    }
    // Deterministic best-first: similarity desc, then old/new location.
    candidates.sort_by(|a, b| {
        b.0.cmp(&a.0).then_with(|| {
            let (af, ai) = olds[a.1];
            let (bf, bi) = olds[b.1];
            let apath = works[af]
                .old_path
                .as_ref()
                .map(|p| p.0.as_str())
                .unwrap_or("");
            let bpath = works[bf]
                .old_path
                .as_ref()
                .map(|p| p.0.as_str())
                .unwrap_or("");
            apath.cmp(bpath).then(
                sym(af, true, ai)
                    .span
                    .start
                    .cmp(&sym(bf, true, bi).span.start),
            )
        })
    });
    for (_, ok, nk, sim) in candidates {
        if !used_old[ok] && !used_new[nk] {
            used_old[ok] = true;
            used_new[nk] = true;
            let (ofile, oidx) = olds[ok];
            let (nfile, nidx) = news[nk];
            let osym = sym(ofile, true, oidx);
            let nsym = sym(nfile, false, nidx);
            let mut evidence = vec![Evidence::Fuzzy {
                similarity: round3(sim),
            }];
            if nsym.fingerprint.shape_exact == osym.fingerprint.shape_exact {
                evidence.push(Evidence::ExactShape);
            }
            if nsym.name == osym.name {
                evidence.push(Evidence::ExactName);
            }
            pairs.push((ok, nk, evidence, Some(sim)));
        }
    }
}

fn basename(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn dirname(path: &str) -> &str {
    path.rsplit_once('/').map(|(d, _)| d).unwrap_or("")
}

/// Build one delta. Returns `None` when the pair is identical (no row).
fn build_delta(
    work: &FileWork,
    old_idx: Option<usize>,
    new_idx: Option<usize>,
    evidence: Vec<Evidence>,
    fuzzy: Option<f32>,
    order: Option<OrderChange>,
) -> Option<SymbolDelta> {
    let old_sym = old_idx.and_then(|i| work.old.as_ref().map(|p| &p.symbols[i]));
    let new_sym = new_idx.and_then(|i| work.new.as_ref().map(|p| &p.symbols[i]));
    // Added symbols live entirely on the new side (and vice versa), so
    // both location ends use that side's path: never a relocation claim.
    let (old_path, new_path) = match (old_sym, new_sym) {
        (None, Some(_)) => {
            let p = work.new_path.clone().or_else(|| work.old_path.clone())?;
            (p.clone(), p)
        }
        (Some(_), None) => {
            let p = work.old_path.clone().or_else(|| work.new_path.clone())?;
            (p.clone(), p)
        }
        _ => (
            work.old_path.clone().or_else(|| work.new_path.clone())?,
            work.new_path.clone().or_else(|| work.old_path.clone())?,
        ),
    };
    // NB: `unwrap_or_else`, never `unwrap_or(x?)` — the eager form evaluates
    // the `?` even when the option is `Some` and wrongly returns `None`.
    let old_span = match (old_sym, new_sym) {
        (Some(s), _) => s.span,
        (None, Some(s)) => s.span,
        (None, None) => return None,
    };
    let new_span = match (old_sym, new_sym) {
        (_, Some(s)) => s.span,
        (Some(s), None) => s.span,
        (None, None) => return None,
    };
    let from_name = old_sym.map(|s| s.name.clone()).unwrap_or_default();
    let to_name = new_sym.map(|s| s.name.clone()).unwrap_or_default();
    // Added/removed carry their own name on both sides of `NameChange`.
    let (from_name, to_name) = match (&old_sym, &new_sym) {
        (None, Some(n)) => (n.name.clone(), n.name.clone()),
        (Some(o), None) => (o.name.clone(), o.name.clone()),
        _ => (from_name, to_name),
    };

    let signature = match (old_sym, new_sym) {
        (Some(o), Some(n)) if o.fingerprint.signature_exact != n.fingerprint.signature_exact => {
            Some(SignatureChange {
                from: o.signature.clone(),
                to: n.signature.clone(),
                parameter_count_delta: param_delta(&o.signature, &n.signature),
            })
        }
        _ => None,
    };

    let (added_lines, removed_lines) =
        changed_lines_in_spans(&work.change.hunks, &old_span, &new_span);
    let body = match (old_sym, new_sym) {
        (Some(o), Some(n)) if o.fingerprint.body_exact != n.fingerprint.body_exact => {
            let similarity =
                sketch_similarity(&o.fingerprint, &n.fingerprint).unwrap_or_else(|| {
                    line_overlap(
                        span_height(&o.span),
                        span_height(&n.span),
                        added_lines + removed_lines,
                    )
                });
            Some(BodyChange {
                similarity,
                added_lines,
                removed_lines,
            })
        }
        _ => None,
    };

    let visibility = match (old_sym, new_sym) {
        (Some(o), Some(n)) if o.visibility != n.visibility => Some(VisibilityChange {
            from: o.visibility,
            to: n.visibility,
        }),
        _ => None,
    };

    let renamed = from_name != to_name;
    let relocated = old_path != new_path;
    let unchanged = !renamed
        && !relocated
        && signature.is_none()
        && body.is_none()
        && visibility.is_none()
        && order.is_none();
    let touches = hunk_touches(&work.change.hunks, &old_span, &new_span);
    // `reformatted` is a matched pair whose tokens are identical but whose
    // span the raw diff touches (layout/comment-only edit).
    let reformatted = unchanged && touches && old_sym.is_some() && new_sym.is_some();
    // Identical matched pairs produce no row; added/removed always do.
    if old_sym.is_some() && new_sym.is_some() && unchanged && !reformatted {
        return None;
    }

    let confidence = if evidence
        .iter()
        .any(|e| !matches!(e, Evidence::Fuzzy { .. }))
    {
        1.0
    } else if let Some(sim) = fuzzy {
        round3(sim)
    } else if let Some(b) = &body {
        b.similarity
    } else {
        1.0
    };

    Some(SymbolDelta {
        old: old_idx.and_then(|i| old_sym_id(work, true, i)),
        new: new_idx.and_then(|i| old_sym_id(work, false, i)),
        name: Some(NameChange {
            from: from_name,
            to: to_name,
        }),
        location: Some(LocationChange {
            from_path: old_path,
            to_path: new_path,
            from_span: old_span,
            to_span: new_span,
        }),
        signature,
        body,
        visibility,
        order,
        reformatted,
        refactor: Vec::new(),
        confidence,
        evidence,
    })
}

fn old_sym_id(work: &FileWork, old_side: bool, idx: usize) -> Option<SymbolId> {
    if old_side {
        work.old.as_ref().map(|p| p.symbols[idx].id)
    } else {
        work.new.as_ref().map(|p| p.symbols[idx].id)
    }
}

fn span_height(span: &LineSpan) -> u32 {
    span.end.saturating_sub(span.start) + 1
}

/// Changed lines attributed to the symbol: added lines whose new number
/// is inside the new span, removed lines whose old number is inside the
/// old span.
fn changed_lines_in_spans(hunks: &[Hunk], old_span: &LineSpan, new_span: &LineSpan) -> (u32, u32) {
    let mut added = 0;
    let mut removed = 0;
    for h in hunks {
        for l in &h.lines {
            match l.kind {
                semd_core::DiffLineKind::Added => {
                    if l.new_lineno
                        .is_some_and(|n| n >= new_span.start && n <= new_span.end)
                    {
                        added += 1;
                    }
                }
                semd_core::DiffLineKind::Removed => {
                    if l.old_lineno
                        .is_some_and(|n| n >= old_span.start && n <= old_span.end)
                    {
                        removed += 1;
                    }
                }
                semd_core::DiffLineKind::Context => {}
            }
        }
    }
    (added, removed)
}

/// True when any hunk line falls inside either span.
fn hunk_touches(hunks: &[Hunk], old_span: &LineSpan, new_span: &LineSpan) -> bool {
    hunks.iter().any(|h| {
        h.lines.iter().any(|l| {
            l.old_lineno
                .is_some_and(|n| n >= old_span.start && n <= old_span.end)
                || l.new_lineno
                    .is_some_and(|n| n >= new_span.start && n <= new_span.end)
        })
    })
}

/// Heuristic parameter-count delta from signature text: top-level commas
/// between the first parens, +1 when non-empty.
fn param_delta(old_sig: &str, new_sig: &str) -> i16 {
    fn count(sig: &str) -> Option<i32> {
        let open = sig.find('(')?;
        let mut depth = 0;
        let mut commas = 0;
        let mut any = false;
        for c in sig[open..].chars() {
            match c {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                ',' if depth == 1 => commas += 1,
                _ if depth >= 1 && !c.is_whitespace() => any = true,
                _ => {}
            }
        }
        if depth != 0 {
            return None;
        }
        Some(if any { commas + 1 } else { 0 })
    }
    match (count(old_sig), count(new_sig)) {
        (Some(a), Some(b)) => (b - a) as i16,
        _ => 0,
    }
}

fn sort_key(d: &SymbolDelta) -> (u32, u32, String) {
    let loc = d.location.as_ref();
    let new_start = loc.map(|l| l.to_span.start).unwrap_or(u32::MAX);
    let old_start = loc.map(|l| l.from_span.start).unwrap_or(u32::MAX);
    let name = d.name.as_ref().map(|n| n.to.clone()).unwrap_or_default();
    (new_start, old_start, name)
}

/// Sort symbol rows by (new start, old start, name).
fn sort_symbols(deltas: &mut [SymbolDelta]) {
    deltas.sort_by_key(sort_key);
}

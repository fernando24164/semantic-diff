//! Refactor hints (`ARCHITECTURE.md` §6.7): extract, inline, wrapper.
//!
//! Advisory only: hints are attached to the underlying added/removed symbol
//! rows and never suppress them. Detection is chunk-overlap based and
//! requires unique chunks so boilerplate cannot produce a hint.

use std::collections::BTreeMap;

use semd_core::{AnalysisConfig, LineSpan, RefactorHint, Side, SymbolDelta, SymbolId, SymbolRef};

use crate::{chunks::chunk_lines, files::FileWork};

const MIN_MATCHED_LINES: u32 = 4;
const MIN_COVERAGE: f32 = 0.6;
const WRAPPER_MAX_TOKENS: u32 = 25;
const MAX_TOTAL_HINTS: usize = 500;

/// One hint candidate before caps are applied.
struct Candidate {
    file: usize,
    delta: usize,
    hint: RefactorHint,
}

/// Changed lines inside a symbol's **body**: the span's first line is the
/// signature, and a lone trailing `}`/`]`/`)`/`end` is the closer that the
/// other side does not have. Both are excluded so chunk fingerprints
/// compare bodies, not bookkeeping.
///
/// shortcut: a multi-line signature leaks its remaining lines into the
/// body; upgrade to a parser-provided body span when hint noise matters.
fn body_changed_lines(
    hunks: &[semd_core::Hunk],
    added: bool,
    span: LineSpan,
) -> Vec<crate::chunks::Line> {
    let mut lines = changed_lines(hunks, added, span);
    lines.retain(|line| line.lineno > span.start);
    while lines.last().is_some_and(|line| {
        let normalized = crate::chunks::normalize(&line.text);
        matches!(normalized.as_str(), "}" | "]" | ")" | "end")
    }) {
        lines.pop();
    }
    lines
}

fn changed_lines(
    hunks: &[semd_core::Hunk],
    added: bool,
    span: LineSpan,
) -> Vec<crate::chunks::Line> {
    let mut out = Vec::new();
    for hunk in hunks {
        for line in &hunk.lines {
            let inside = if added {
                line.kind == semd_core::DiffLineKind::Added
                    && line
                        .new_lineno
                        .is_some_and(|n| n >= span.start && n <= span.end)
            } else {
                line.kind == semd_core::DiffLineKind::Removed
                    && line
                        .old_lineno
                        .is_some_and(|n| n >= span.start && n <= span.end)
            };
            if inside {
                out.push(crate::chunks::Line {
                    lineno: if added {
                        line.new_lineno.unwrap_or(0)
                    } else {
                        line.old_lineno.unwrap_or(0)
                    },
                    text: line.text.clone(),
                });
            }
        }
    }
    out
}

fn symbol_by_id(work: &FileWork, side: Side, id: SymbolId) -> Option<&semd_core::Symbol> {
    match side {
        Side::Old => work.old.as_ref()?.symbols.iter().find(|s| s.id == id),
        Side::New => work.new.as_ref()?.symbols.iter().find(|s| s.id == id),
    }
}

fn work_for(works: &[FileWork], side: Side, path: &semd_core::RepoPath) -> Option<usize> {
    works.iter().position(|w| match side {
        Side::Old => w.old_path.as_ref() == Some(path),
        Side::New => w.new_path.as_ref() == Some(path),
    })
}

fn non_empty(chunks: &[crate::chunks::Chunk]) -> u32 {
    chunks.iter().map(|c| c.non_empty).sum()
}

/// Fingerprints that occur exactly once in `chunks` (unique evidence).
fn unique_chunks(chunks: &[crate::chunks::Chunk]) -> BTreeMap<[u8; 32], &crate::chunks::Chunk> {
    let mut counts: BTreeMap<[u8; 32], u32> = BTreeMap::new();
    for chunk in chunks {
        *counts.entry(chunk.fingerprint).or_insert(0) += 1;
    }
    chunks
        .iter()
        .filter(|c| counts.get(&c.fingerprint) == Some(&1))
        .map(|c| (c.fingerprint, c))
        .collect()
}

/// Coverage of `total` lines by unique matched chunks, or `None` when the
/// evidence is too small.
fn coverage(chunks: &[crate::chunks::Chunk], matched: &[&crate::chunks::Chunk]) -> Option<f32> {
    let total = non_empty(chunks);
    if total < MIN_MATCHED_LINES {
        return None;
    }
    let covered: u32 = matched.iter().map(|c| c.non_empty).sum();
    if covered < MIN_MATCHED_LINES {
        return None;
    }
    let ratio = covered as f32 / total as f32;
    (ratio >= MIN_COVERAGE).then(|| semd_core::round3(ratio))
}

fn symbol_ref(delta: &SymbolDelta, side: Side) -> Option<SymbolRef> {
    let location = delta.location.as_ref()?;
    match side {
        Side::New => Some(SymbolRef {
            path: location.to_path.clone(),
            side: Side::New,
            id: delta.new?,
            name: delta.name.as_ref()?.to.clone(),
        }),
        Side::Old => Some(SymbolRef {
            path: location.from_path.clone(),
            side: Side::Old,
            id: delta.old?,
            name: delta.name.as_ref()?.from.clone(),
        }),
    }
}

fn rank(hint: &RefactorHint) -> u8 {
    match hint {
        RefactorHint::Extract { .. } => 0,
        RefactorHint::Inline { .. } => 1,
        RefactorHint::Wrapper { .. } => 2,
    }
}

fn confidence(hint: &RefactorHint) -> f32 {
    match hint {
        RefactorHint::Extract { coverage, .. } | RefactorHint::Inline { coverage, .. } => *coverage,
        RefactorHint::Wrapper { confidence, .. } => *confidence,
    }
}

/// Detect refactor hints and attach them to the owning deltas.
pub(crate) fn detect_refactor_hints(works: &mut [FileWork], config: &AnalysisConfig) {
    let mut candidates = Vec::new();
    collect_extract(works, config, &mut candidates);
    collect_inline(works, config, &mut candidates);
    collect_wrapper(works, config, &mut candidates);

    candidates.retain(|c| confidence(&c.hint) >= MIN_COVERAGE);
    candidates.sort_by_key(|c| (c.file, c.delta, rank(&c.hint)));

    let mut total = 0usize;
    for candidate in candidates {
        if total >= MAX_TOTAL_HINTS {
            break;
        }
        let Some(work) = works.get_mut(candidate.file) else {
            continue;
        };
        let Some(delta) = work.change.symbols.get_mut(candidate.delta) else {
            continue;
        };
        if delta.refactor.len() >= config.max_hints_per_file {
            continue;
        }
        delta.refactor.push(candidate.hint);
        total += 1;
    }
}

/// Extract: an added symbol whose body chunks overlap the deleted lines of
/// a symbol that still exists.
fn collect_extract(works: &[FileWork], config: &AnalysisConfig, out: &mut Vec<Candidate>) {
    for (file, work) in works.iter().enumerate() {
        for (delta_index, delta) in work.change.symbols.iter().enumerate() {
            if delta.old.is_some() || delta.new.is_none() {
                continue;
            }
            let Some(added_ref) = symbol_ref(delta, Side::New) else {
                continue;
            };
            let Some(added_sym) = symbol_by_id(work, Side::New, added_ref.id) else {
                continue;
            };
            let added_chunks = chunk_lines(
                &body_changed_lines(&work.change.hunks, true, added_sym.span),
                config.chunk_min_lines,
                config.chunk_max_lines,
            );
            if non_empty(&added_chunks) < MIN_MATCHED_LINES {
                continue;
            }
            let unique_added = unique_chunks(&added_chunks);
            let mut matched_fps: std::collections::BTreeSet<[u8; 32]> =
                std::collections::BTreeSet::new();
            let mut contributors: BTreeMap<(semd_core::RepoPath, SymbolId), SymbolRef> =
                BTreeMap::new();
            for other in works.iter() {
                for existing in &other.change.symbols {
                    if existing.old.is_none() || existing.new.is_none() {
                        continue;
                    }
                    let Some(existing_ref) = symbol_ref(existing, Side::New) else {
                        continue;
                    };
                    let Some(old_path) = existing.location.as_ref().map(|l| l.from_path.clone())
                    else {
                        continue;
                    };
                    let Some(old_work_index) = work_for(works, Side::Old, &old_path) else {
                        continue;
                    };
                    let old_work = &works[old_work_index];
                    let Some(existing_old_id) = existing.old else {
                        continue;
                    };
                    let Some(existing_old_sym) = symbol_by_id(old_work, Side::Old, existing_old_id)
                    else {
                        continue;
                    };
                    let removed_chunks = chunk_lines(
                        &body_changed_lines(&old_work.change.hunks, false, existing_old_sym.span),
                        config.chunk_min_lines,
                        config.chunk_max_lines,
                    );
                    let unique_removed = unique_chunks(&removed_chunks);
                    let mut any = false;
                    for fp in unique_added.keys() {
                        if unique_removed.contains_key(fp) {
                            matched_fps.insert(*fp);
                            any = true;
                        }
                    }
                    if !any {
                        continue;
                    }
                    let key = (existing_ref.path.clone(), existing_ref.id);
                    contributors.entry(key).or_insert(existing_ref);
                }
            }
            if contributors.is_empty() {
                continue;
            }
            let matched: Vec<&crate::chunks::Chunk> = unique_added
                .iter()
                .filter(|(fp, _)| matched_fps.contains(*fp))
                .map(|(_, chunk)| *chunk)
                .collect();
            let Some(reported) = coverage(&added_chunks, &matched) else {
                continue;
            };
            let mut from: Vec<SymbolRef> = contributors.into_values().collect();
            from.sort_by_key(|a| (a.path.0.clone(), a.id.0));
            out.push(Candidate {
                file,
                delta: delta_index,
                hint: RefactorHint::Extract {
                    into: added_ref,
                    from,
                    coverage: reported,
                },
            });
        }
    }
}

/// Inline: a removed symbol whose deleted chunks appear in the added lines
/// of a symbol that still exists.
fn collect_inline(works: &[FileWork], config: &AnalysisConfig, out: &mut Vec<Candidate>) {
    for (file, work) in works.iter().enumerate() {
        for (delta_index, delta) in work.change.symbols.iter().enumerate() {
            if delta.old.is_none() || delta.new.is_some() {
                continue;
            }
            let Some(removed_ref) = symbol_ref(delta, Side::Old) else {
                continue;
            };
            let Some(removed_sym) = symbol_by_id(work, Side::Old, removed_ref.id) else {
                continue;
            };
            let removed_chunks = chunk_lines(
                &body_changed_lines(&work.change.hunks, false, removed_sym.span),
                config.chunk_min_lines,
                config.chunk_max_lines,
            );
            if non_empty(&removed_chunks) < MIN_MATCHED_LINES {
                continue;
            }
            let unique_removed = unique_chunks(&removed_chunks);
            let mut matched_fps: std::collections::BTreeSet<[u8; 32]> =
                std::collections::BTreeSet::new();
            let mut contributors: BTreeMap<(semd_core::RepoPath, SymbolId), SymbolRef> =
                BTreeMap::new();
            for other in works.iter() {
                for existing in &other.change.symbols {
                    if existing.old.is_none() || existing.new.is_none() {
                        continue;
                    }
                    let Some(existing_ref) = symbol_ref(existing, Side::New) else {
                        continue;
                    };
                    let Some(new_path) = existing.location.as_ref().map(|l| l.to_path.clone())
                    else {
                        continue;
                    };
                    let Some(new_work_index) = work_for(works, Side::New, &new_path) else {
                        continue;
                    };
                    let new_work = &works[new_work_index];
                    let Some(existing_new_id) = existing.new else {
                        continue;
                    };
                    let Some(existing_new_sym) = symbol_by_id(new_work, Side::New, existing_new_id)
                    else {
                        continue;
                    };
                    let added_chunks = chunk_lines(
                        &body_changed_lines(&new_work.change.hunks, true, existing_new_sym.span),
                        config.chunk_min_lines,
                        config.chunk_max_lines,
                    );
                    let unique_added = unique_chunks(&added_chunks);
                    let mut any = false;
                    for fp in unique_removed.keys() {
                        if unique_added.contains_key(fp) {
                            matched_fps.insert(*fp);
                            any = true;
                        }
                    }
                    if !any {
                        continue;
                    }
                    let key = (existing_ref.path.clone(), existing_ref.id);
                    contributors.entry(key).or_insert(existing_ref);
                }
            }
            if contributors.is_empty() {
                continue;
            }
            let matched: Vec<&crate::chunks::Chunk> = unique_removed
                .iter()
                .filter(|(fp, _)| matched_fps.contains(*fp))
                .map(|(_, chunk)| *chunk)
                .collect();
            let Some(reported) = coverage(&removed_chunks, &matched) else {
                continue;
            };
            let mut into: Vec<SymbolRef> = contributors.into_values().collect();
            into.sort_by_key(|a| (a.path.0.clone(), a.id.0));
            out.push(Candidate {
                file,
                delta: delta_index,
                hint: RefactorHint::Inline {
                    from: removed_ref,
                    into,
                    coverage: reported,
                },
            });
        }
    }
}

/// Wrapper: an added symbol with a tiny body that forwards its parameters
/// to exactly one existing symbol.
fn collect_wrapper(works: &[FileWork], config: &AnalysisConfig, out: &mut Vec<Candidate>) {
    let _ = config;
    // Identity keys of symbols that exist on the old side.
    let mut existing_keys: BTreeMap<(semd_core::SymbolKind, String, String), ()> = BTreeMap::new();
    for work in works.iter() {
        if let Some(old) = work.old.as_ref() {
            for sym in &old.symbols {
                existing_keys.insert(
                    (
                        sym.kind.clone(),
                        sym.name.clone(),
                        sym.qualified_name.clone(),
                    ),
                    (),
                );
            }
        }
    }

    for (file, work) in works.iter().enumerate() {
        for (delta_index, delta) in work.change.symbols.iter().enumerate() {
            if delta.old.is_some() || delta.new.is_none() {
                continue;
            }
            let Some(added_ref) = symbol_ref(delta, Side::New) else {
                continue;
            };
            let Some(added_sym) = symbol_by_id(work, Side::New, added_ref.id) else {
                continue;
            };
            if added_sym.fingerprint.token_count == 0
                || added_sym.fingerprint.token_count > WRAPPER_MAX_TOKENS
            {
                continue;
            }
            // Body only: the signature line is a changed line too, and its
            // name would otherwise count as a call target.
            let body_text = body_changed_lines(&work.change.hunks, true, added_sym.span)
                .into_iter()
                .map(|l| l.text)
                .collect::<Vec<_>>()
                .join("\n");
            if body_text.is_empty() {
                continue;
            }
            // A wrapper forwards to exactly one call.
            let called = called_names(&body_text);
            if called.len() != 1 {
                continue;
            }
            // Existing new symbols whose name is called by the body.
            let mut wraps: Vec<SymbolRef> = Vec::new();
            let mut seen_names: Vec<String> = Vec::new();
            for other in works.iter() {
                let Some(new) = other.new.as_ref() else {
                    continue;
                };
                for sym in &new.symbols {
                    if !called.contains(&sym.name) {
                        continue;
                    }
                    if !existing_keys.contains_key(&(
                        sym.kind.clone(),
                        sym.name.clone(),
                        sym.qualified_name.clone(),
                    )) {
                        continue;
                    }
                    let Some(path) = other.new_path.as_ref() else {
                        continue;
                    };
                    if !seen_names.contains(&sym.name) {
                        seen_names.push(sym.name.clone());
                    }
                    wraps.push(SymbolRef {
                        path: path.clone(),
                        side: Side::New,
                        id: sym.id,
                        name: sym.name.clone(),
                    });
                }
            }
            // Exactly one existing call target, and all parameters forwarded.
            if seen_names.len() != 1 {
                continue;
            }
            wraps.sort_by_key(|a| (a.path.0.clone(), a.id.0));
            let Some(target) = wraps.first().cloned() else {
                continue;
            };
            if !params_forwarded(&added_sym.signature, &body_text) {
                continue;
            }
            out.push(Candidate {
                file,
                delta: delta_index,
                hint: RefactorHint::Wrapper {
                    wraps: target,
                    confidence: 0.6,
                },
            });
        }
    }
}

/// Identifiers immediately followed by `(` in `text`.
fn called_names(text: &str) -> Vec<String> {
    let mut names = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if is_ident_start(bytes[i]) {
            let start = i;
            while i < bytes.len() && is_ident_continue(bytes[i]) {
                i += 1;
            }
            let name = &text[start..i];
            let mut j = i;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'(' && !names.iter().any(|n| n == name) {
                names.push(name.to_owned());
            }
        } else {
            i += 1;
        }
    }
    names
}

fn is_ident_start(byte: u8) -> bool {
    byte.is_ascii_alphabetic() || byte == b'_' || byte == b'$'
}

fn is_ident_continue(byte: u8) -> bool {
    is_ident_start(byte) || byte.is_ascii_digit()
}

/// True when every parameter name in `signature` appears in `body` (or the
/// signature declares no parameters).
fn params_forwarded(signature: &str, body: &str) -> bool {
    let Some(open) = signature.find('(') else {
        return true;
    };
    let Some(close) = matching_paren(signature, open) else {
        return true;
    };
    let params = &signature[open + 1..close];
    for part in params.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let name_part = part.split(':').next().unwrap_or(part).trim();
        let name = name_part
            .split_whitespace()
            .find(|word| {
                is_ident_start(word.as_bytes()[0]) && !matches!(*word, "mut" | "ref" | "const")
            })
            .unwrap_or("");
        if name.is_empty() {
            continue;
        }
        if !uses_ident(body, name) {
            return false;
        }
    }
    true
}

/// Whole-identifier match (`x` does not match `max`).
fn uses_ident(text: &str, name: &str) -> bool {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if is_ident_start(bytes[i]) {
            let start = i;
            while i < bytes.len() && is_ident_continue(bytes[i]) {
                i += 1;
            }
            if &text[start..i] == name {
                return true;
            }
        } else {
            i += 1;
        }
    }
    false
}

fn matching_paren(text: &str, open: usize) -> Option<usize> {
    let mut depth = 0i32;
    for (i, ch) in text.char_indices().skip(open) {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn called_names_finds_call_targets() {
        let names = called_names("fn wrapper(x: u32) -> u32 {\n    inner(x)\n}");
        assert_eq!(names, vec!["wrapper".to_owned(), "inner".to_owned()]);
    }

    #[test]
    fn params_forwarded_requires_every_parameter() {
        assert!(params_forwarded("fn w(x: u32) -> u32", "inner(x)"));
        assert!(!params_forwarded("fn w(x: u32, y: u32) -> u32", "inner(x)"));
        assert!(params_forwarded("fn w() -> u32", "inner()"));
        assert!(!params_forwarded("fn w(x: u32) -> u32", "max(1)"));
    }
}

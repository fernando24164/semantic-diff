//! Block-move detection (`ARCHITECTURE.md` §6.6): global old↔new chunk
//! matching over changed lines only. Attached to the destination file; the
//! row shows both paths.

use std::collections::BTreeMap;

use semd_core::{AnalysisConfig, BlockMove, LineSpan, Location, RepoPath};

use crate::{chunks::chunk_lines, files::FileWork};

/// One changed line with its owning file index.
struct LineRef {
    file: usize,
    lineno: u32,
    text: String,
}

struct ChunkRef {
    file: usize,
    path: String,
    start: u32,
    end: u32,
    fingerprint: [u8; 32],
    non_empty: u32,
}

/// A candidate block move before spans are merged.
struct PendingBlock {
    dest_file: usize,
    new_path: String,
    new_start: u32,
    new_end: u32,
    old_path: String,
    old_start: u32,
    old_end: u32,
    lines: u32,
}

/// Collect consecutive same-kind runs from a file's hunks and chunk each
/// run. Runs are chunked separately so a hunk's deleted and added blocks
/// never mix, and unrelated changes never join one chunk.
fn collect_runs(works: &[FileWork]) -> (Vec<Vec<LineRef>>, Vec<Vec<LineRef>>) {
    let mut old_runs = Vec::new();
    let mut new_runs = Vec::new();
    for (file, work) in works.iter().enumerate() {
        for hunk in &work.change.hunks {
            let mut old_run: Vec<LineRef> = Vec::new();
            let mut new_run: Vec<LineRef> = Vec::new();
            for line in &hunk.lines {
                match line.kind {
                    semd_core::DiffLineKind::Removed => {
                        if !new_run.is_empty() {
                            new_runs.push(std::mem::take(&mut new_run));
                        }
                        if let Some(no) = line.old_lineno {
                            old_run.push(LineRef {
                                file,
                                lineno: no,
                                text: line.text.clone(),
                            });
                        }
                    }
                    semd_core::DiffLineKind::Added => {
                        if !old_run.is_empty() {
                            old_runs.push(std::mem::take(&mut old_run));
                        }
                        if let Some(no) = line.new_lineno {
                            new_run.push(LineRef {
                                file,
                                lineno: no,
                                text: line.text.clone(),
                            });
                        }
                    }
                    semd_core::DiffLineKind::Context => {
                        if !old_run.is_empty() {
                            old_runs.push(std::mem::take(&mut old_run));
                        }
                        if !new_run.is_empty() {
                            new_runs.push(std::mem::take(&mut new_run));
                        }
                    }
                }
            }
            if !old_run.is_empty() {
                old_runs.push(old_run);
            }
            if !new_run.is_empty() {
                new_runs.push(new_run);
            }
        }
    }
    (old_runs, new_runs)
}

fn chunks_from_runs(
    works: &[FileWork],
    runs: Vec<Vec<LineRef>>,
    old_side: bool,
    config: &AnalysisConfig,
) -> Vec<ChunkRef> {
    let mut out = Vec::new();
    for run in runs {
        let Some(first) = run.first() else { continue };
        let path = if old_side {
            works[first.file].old_path.as_ref()
        } else {
            works[first.file].new_path.as_ref()
        };
        let Some(path) = path else { continue };
        let path = path.0.clone();
        let lines: Vec<crate::chunks::Line> = run
            .iter()
            .map(|l| crate::chunks::Line {
                lineno: l.lineno,
                text: l.text.clone(),
            })
            .collect();
        for chunk in chunk_lines(&lines, config.chunk_min_lines, config.chunk_max_lines) {
            out.push(ChunkRef {
                file: first.file,
                path: path.clone(),
                start: chunk.start,
                end: chunk.end,
                fingerprint: chunk.fingerprint,
                non_empty: chunk.non_empty,
            });
        }
    }
    out
}

/// Detect block moves across the whole diff and attach each to the
/// destination file. Deterministic: candidate order is fully sorted and
/// ambiguous ties are skipped rather than guessed.
pub(crate) fn detect_block_moves(works: &mut [FileWork], config: &AnalysisConfig) {
    let (old_runs, new_runs) = collect_runs(works);
    let mut old_chunks = chunks_from_runs(works, old_runs, true, config);
    let mut new_chunks = chunks_from_runs(works, new_runs, false, config);
    let chunk_key = |c: &ChunkRef| (c.path.clone(), c.start, c.fingerprint);
    old_chunks.sort_by_key(chunk_key);
    new_chunks.sort_by_key(chunk_key);

    // Index old chunks by fingerprint; drop boilerplate (> 8 occurrences).
    let mut old_by_fp: BTreeMap<[u8; 32], Vec<usize>> = BTreeMap::new();
    for (i, chunk) in old_chunks.iter().enumerate() {
        old_by_fp.entry(chunk.fingerprint).or_default().push(i);
    }
    let mut used_old = vec![false; old_chunks.len()];
    let mut matches: Vec<(usize, usize)> = Vec::new();

    for (ni, new) in new_chunks.iter().enumerate() {
        if new.non_empty < config.chunk_min_lines {
            continue;
        }
        let Some(candidates) = old_by_fp.get(&new.fingerprint) else {
            continue;
        };
        if candidates.len() > 8 {
            continue; // boilerplate
        }
        let mut best: Option<(usize, (u32, u32))> = None;
        let mut tied = false;
        for &oi in candidates {
            if used_old[oi] {
                continue;
            }
            let old = &old_chunks[oi];
            if old.non_empty < config.chunk_min_lines {
                continue;
            }
            let distance = ((old.path != new.path) as u32, old.start.abs_diff(new.start));
            match &best {
                None => best = Some((oi, distance)),
                Some((_, best_distance)) if distance < *best_distance => {
                    best = Some((oi, distance));
                    tied = false;
                }
                Some((_, best_distance)) if distance == *best_distance => tied = true,
                Some(_) => {}
            }
        }
        // Several equally near candidates: skip rather than guess.
        if tied {
            continue;
        }
        let Some((oi, _)) = best else {
            continue;
        };
        used_old[oi] = true;
        matches.push((oi, ni));
    }

    // Group adjacent chunk matches into one block move (same source and
    // destination file, contiguous on both sides).
    matches.sort_by(|a, b| {
        let na = &new_chunks[a.1];
        let nb = &new_chunks[b.1];
        (
            na.path.clone(),
            na.start,
            old_chunks[a.0].path.clone(),
            old_chunks[a.0].start,
        )
            .cmp(&(
                nb.path.clone(),
                nb.start,
                old_chunks[b.0].path.clone(),
                old_chunks[b.0].start,
            ))
    });
    let mut blocks: Vec<PendingBlock> = Vec::new();
    for (oi, ni) in matches {
        let old = &old_chunks[oi];
        let new = &new_chunks[ni];
        let mut merged = false;
        if let Some(last) = blocks.last_mut() {
            if last.dest_file == new.file
                && last.new_end + 1 == new.start
                && last.old_path == old.path
                && last.old_end + 1 == old.start
            {
                last.new_end = new.end;
                last.old_end = old.end;
                last.lines += new.non_empty;
                merged = true;
            }
        }
        if !merged {
            blocks.push(PendingBlock {
                dest_file: new.file,
                new_path: new.path.clone(),
                new_start: new.start,
                new_end: new.end,
                old_path: old.path.clone(),
                old_start: old.start,
                old_end: old.end,
                lines: new.non_empty,
            });
        }
    }

    for block in blocks {
        // A same-file overlap is an edit in place (e.g. a reindent), not a move.
        if block.old_path == block.new_path
            && block.old_start <= block.new_end
            && block.new_start <= block.old_end
        {
            continue;
        }
        let Some(work) = works.get_mut(block.dest_file) else {
            continue;
        };
        work.change.block_moves.push(BlockMove {
            from: Location {
                path: RepoPath(block.old_path),
                span: LineSpan {
                    start: block.old_start,
                    end: block.old_end,
                },
            },
            to: Location {
                path: RepoPath(block.new_path),
                span: LineSpan {
                    start: block.new_start,
                    end: block.new_end,
                },
            },
            lines: block.lines,
            confidence: 1.0,
        });
    }

    for work in works.iter_mut() {
        work.change.block_moves.sort_by(|a, b| {
            (a.to.span.start, a.from.path.0.clone(), a.from.span.start).cmp(&(
                b.to.span.start,
                b.from.path.0.clone(),
                b.from.span.start,
            ))
        });
        work.change.block_moves.truncate(config.max_hints_per_file);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use semd_core::{
        AnalysisState, BlobId, DiffLine, DiffLineKind, FileChange, FileRef, FileStatus, Hunk,
    };

    fn file_work(
        path: &str,
        old_path: Option<&str>,
        removed: Vec<(u32, &str)>,
        added: Vec<(u32, &str)>,
    ) -> FileWork {
        let change = file_change(path, old_path, removed, added);
        FileWork {
            old_path: old_path.map(|p| RepoPath(p.to_owned())),
            new_path: Some(RepoPath(path.to_owned())),
            old: None,
            new: None,
            change,
        }
    }

    fn file_change(
        path: &str,
        old_path: Option<&str>,
        removed: Vec<(u32, &str)>,
        added: Vec<(u32, &str)>,
    ) -> FileChange {
        let mk = |p: &str| FileRef {
            path: RepoPath(p.to_owned()),
            blob: BlobId([0; 20]),
            byte_len: 10,
            line_count: 10,
        };
        let mut lines = Vec::new();
        let mut old_lineno = 1;
        for (no, text) in &removed {
            while old_lineno < *no {
                lines.push(DiffLine {
                    kind: DiffLineKind::Context,
                    old_lineno: Some(old_lineno),
                    new_lineno: None,
                    text: String::new(),
                });
                old_lineno += 1;
            }
            lines.push(DiffLine {
                kind: DiffLineKind::Removed,
                old_lineno: Some(*no),
                new_lineno: None,
                text: (*text).to_owned(),
            });
            old_lineno = no + 1;
        }
        let mut new_lineno = 1;
        for (no, text) in &added {
            while new_lineno < *no {
                new_lineno += 1;
            }
            lines.push(DiffLine {
                kind: DiffLineKind::Added,
                old_lineno: None,
                new_lineno: Some(*no),
                text: (*text).to_owned(),
            });
            new_lineno = no + 1;
        }
        FileChange {
            old: old_path.map(mk),
            new: Some(mk(path)),
            status: FileStatus::Modified,
            language: None,
            analysis: AnalysisState::Analyzed,
            hunks: vec![Hunk {
                old_start: 1,
                old_lines: 10,
                new_start: 1,
                new_lines: 10,
                lines,
            }],
            symbols: Vec::new(),
            block_moves: Vec::new(),
            warnings: Vec::new(),
        }
    }

    fn body() -> Vec<&'static str> {
        vec![
            "    let a = 1;",
            "    let b = 2;",
            "    let c = 3;",
            "    let d = 4;",
            "    let e = 5;",
            "    let f = 6;",
            "    let g = 7;",
            "    let h = 8;",
        ]
    }

    #[test]
    fn within_file_move_is_detected() {
        let removed: Vec<(u32, &str)> = body()
            .iter()
            .enumerate()
            .map(|(i, t)| (i as u32 + 1, *t))
            .collect();
        let added: Vec<(u32, &str)> = body()
            .iter()
            .enumerate()
            .map(|(i, t)| (i as u32 + 10, *t))
            .collect();
        let mut works = vec![file_work("src/lib.rs", Some("src/lib.rs"), removed, added)];
        detect_block_moves(&mut works, &AnalysisConfig::default());
        let moves = &works[0].change.block_moves;
        assert_eq!(moves.len(), 1, "{moves:?}");
        assert_eq!(moves[0].from.path.0, "src/lib.rs");
        assert_eq!(moves[0].to.path.0, "src/lib.rs");
        assert!(moves[0].lines >= 4);
        assert_eq!(moves[0].confidence, 1.0);
    }

    #[test]
    fn formatting_only_reindent_is_not_a_move() {
        let old_body = [
            "    let a = 1;",
            "    let b = 2;",
            "    let c = 3;",
            "    let d = 4;",
            "    let e = 5;",
            "    let f = 6;",
            "    let g = 7;",
            "    let h = 8;",
        ];
        let new_body = [
            "  let a = 1;",
            "  let b = 2;",
            "  let c = 3;",
            "  let d = 4;",
            "  let e = 5;",
            "  let f = 6;",
            "  let g = 7;",
            "  let h = 8;",
        ];
        let removed: Vec<(u32, &str)> = old_body
            .iter()
            .enumerate()
            .map(|(i, t)| (i as u32 + 2, *t))
            .collect();
        let added: Vec<(u32, &str)> = new_body
            .iter()
            .enumerate()
            .map(|(i, t)| (i as u32 + 2, *t))
            .collect();
        let mut works = vec![file_work("src/lib.rs", Some("src/lib.rs"), removed, added)];
        detect_block_moves(&mut works, &AnalysisConfig::default());
        assert!(
            works[0].change.block_moves.is_empty(),
            "{:?}",
            works[0].change.block_moves
        );
    }

    #[test]
    fn boilerplate_is_not_reported() {
        let mut removed = Vec::new();
        let mut added = Vec::new();
        for copy in 0..10u32 {
            for (i, text) in body().iter().enumerate() {
                removed.push((copy * 10 + i as u32 + 1, *text));
                added.push((copy * 10 + i as u32 + 1, *text));
            }
        }
        let mut works = vec![file_work("src/lib.rs", Some("src/lib.rs"), removed, added)];
        detect_block_moves(&mut works, &AnalysisConfig::default());
        assert!(works[0].change.block_moves.is_empty());
    }
}

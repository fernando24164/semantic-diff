//! M8 criterion group: cold vs warm parse cache on synthetic files.

use std::hint::black_box;

use criterion::{criterion_group, criterion_main, BatchSize, BenchmarkId, Criterion};
use semd_analyze::{analyze_with_cache, FileInput, RawDiff};
use semd_core::{
    AnalysisConfig, AnalysisState, BlobId, DiffLine, DiffLineKind, FileChange, FileRef, FileStatus,
    Hunk, RepoPath, Revision,
};
use semd_parse::ParseCache;
use semd_testkit::{synthetic_files, SyntheticFile};

fn build_diff(files: &[SyntheticFile]) -> RawDiff {
    let inputs = files
        .iter()
        .map(|file| FileInput {
            change: FileChange {
                old: Some(file_ref(&file.path, file.old_blob, &file.old_text)),
                new: Some(file_ref(&file.path, file.new_blob, &file.new_text)),
                status: FileStatus::Modified,
                language: None,
                analysis: AnalysisState::Analyzed,
                hunks: vec![hunk()],
                symbols: Vec::new(),
                block_moves: Vec::new(),
                warnings: Vec::new(),
            },
            old_text: Some(file.old_text.clone()),
            new_text: Some(file.new_text.clone()),
        })
        .collect();
    RawDiff {
        base: Revision {
            spec: "base".into(),
            commit: None,
            label: "base".into(),
        },
        head: Revision {
            spec: "head".into(),
            commit: None,
            label: "head".into(),
        },
        files: inputs,
    }
}

fn file_ref(path: &str, blob: [u8; 20], text: &str) -> FileRef {
    FileRef {
        path: RepoPath::new(path),
        blob: BlobId(blob),
        byte_len: text.len() as u64,
        line_count: text.lines().count() as u32,
    }
}

fn hunk() -> Hunk {
    Hunk {
        old_start: 1,
        old_lines: 1,
        new_start: 1,
        new_lines: 1,
        lines: vec![
            DiffLine {
                kind: DiffLineKind::Removed,
                old_lineno: Some(1),
                new_lineno: None,
                text: "    let doubled = value.wrapping_mul(2);".into(),
            },
            DiffLine {
                kind: DiffLineKind::Added,
                old_lineno: None,
                new_lineno: Some(1),
                text: "    let doubled = value.wrapping_mul(3);".into(),
            },
        ],
    }
}

fn bench(c: &mut Criterion) {
    let config = AnalysisConfig::default();
    let files = synthetic_files(1_000, 6);
    let mut group = c.benchmark_group("m8");
    group.sample_size(10);

    group.bench_with_input(BenchmarkId::new("cold", files.len()), &files, |b, files| {
        b.iter_batched(
            || {
                let dir = tempfile::tempdir().expect("temp dir");
                let cache = ParseCache::open_at(dir.path().to_path_buf()).expect("cache");
                (build_diff(files), cache, dir)
            },
            |(diff, cache, _dir)| {
                black_box(analyze_with_cache(diff, &config, Some(&cache)));
            },
            BatchSize::SmallInput,
        );
    });

    let dir = tempfile::tempdir().expect("temp dir");
    let cache = ParseCache::open_at(dir.path().to_path_buf()).expect("cache");
    let _ = analyze_with_cache(build_diff(&files), &config, Some(&cache));
    group.bench_with_input(BenchmarkId::new("warm", files.len()), &files, |b, files| {
        b.iter_batched(
            || build_diff(files),
            |diff| {
                black_box(analyze_with_cache(diff, &config, Some(&cache)));
            },
            BatchSize::SmallInput,
        );
    });
    group.finish();
}

criterion_group!(benches, bench);
criterion_main!(benches);

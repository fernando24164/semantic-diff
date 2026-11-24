//! Renderer tests on hand-built changesets (no git needed).

use semd_core::{
    AnalysisState, BlobId, ChangeSet, DiffLine, DiffLineKind, Evidence, FileChange, FileRef,
    FileStatus, Hunk, LineSpan, LocationChange, NameChange, RepoPath, Revision, SkipReason,
    Summary, SymbolDelta, Warning, WarningCode,
};
use semd_render::{RenderMode, RenderOptions, Theme};

fn blob(n: u8) -> BlobId {
    BlobId([n; 20])
}

fn sample_changeset() -> ChangeSet {
    let files = vec![
        FileChange {
            old: Some(FileRef {
                path: RepoPath::new("src/main.rs"),
                blob: blob(1),
                byte_len: 40,
                line_count: 4,
            }),
            new: Some(FileRef {
                path: RepoPath::new("src/main.rs"),
                blob: blob(2),
                byte_len: 44,
                line_count: 4,
            }),
            status: FileStatus::Modified,
            language: None,
            analysis: AnalysisState::Analyzed,
            hunks: vec![Hunk {
                old_start: 1,
                old_lines: 4,
                new_start: 1,
                new_lines: 4,
                lines: vec![
                    DiffLine {
                        kind: DiffLineKind::Context,
                        old_lineno: Some(1),
                        new_lineno: Some(1),
                        text: "fn main() {".into(),
                    },
                    DiffLine {
                        kind: DiffLineKind::Removed,
                        old_lineno: Some(2),
                        new_lineno: None,
                        text: "    old_call();".into(),
                    },
                    DiffLine {
                        kind: DiffLineKind::Added,
                        old_lineno: None,
                        new_lineno: Some(2),
                        text: "    new_call();".into(),
                    },
                    DiffLine {
                        kind: DiffLineKind::Context,
                        old_lineno: Some(3),
                        new_lineno: Some(3),
                        text: "}".into(),
                    },
                ],
            }],
            symbols: vec![SymbolDelta {
                old: Some(semd_core::SymbolId(0)),
                new: Some(semd_core::SymbolId(1)),
                name: Some(NameChange {
                    from: "old_call".into(),
                    to: "new_call".into(),
                }),
                location: Some(LocationChange {
                    from_path: RepoPath::new("src/main.rs"),
                    to_path: RepoPath::new("src/main.rs"),
                    from_span: LineSpan { start: 2, end: 2 },
                    to_span: LineSpan { start: 2, end: 2 },
                }),
                signature: None,
                body: None,
                visibility: None,
                order: None,
                reformatted: false,
                refactor: vec![],
                confidence: 1.0,
                evidence: vec![Evidence::ExactBody],
            }],
            block_moves: vec![],
            warnings: vec![],
        },
        FileChange {
            old: None,
            new: Some(FileRef {
                path: RepoPath::new("README.md"),
                blob: blob(3),
                byte_len: 6,
                line_count: 1,
            }),
            status: FileStatus::Added,
            language: None,
            analysis: AnalysisState::Analyzed,
            hunks: vec![Hunk {
                old_start: 1,
                old_lines: 0,
                new_start: 1,
                new_lines: 1,
                lines: vec![DiffLine {
                    kind: DiffLineKind::Added,
                    old_lineno: None,
                    new_lineno: Some(1),
                    text: "hello".into(),
                }],
            }],
            symbols: vec![],
            block_moves: vec![],
            warnings: vec![],
        },
        FileChange {
            old: Some(FileRef {
                path: RepoPath::new("img.bin"),
                blob: blob(4),
                byte_len: 12,
                line_count: 1,
            }),
            new: Some(FileRef {
                path: RepoPath::new("img.bin"),
                blob: blob(5),
                byte_len: 13,
                line_count: 1,
            }),
            status: FileStatus::Modified,
            language: None,
            analysis: AnalysisState::Skipped {
                reason: SkipReason::Binary,
            },
            hunks: vec![],
            symbols: vec![],
            block_moves: vec![],
            warnings: vec![Warning {
                code: WarningCode::BinaryFile,
                path: Some(RepoPath::new("img.bin")),
                message: "binary file; content not shown".into(),
            }],
        },
    ];
    let summary = Summary::from_files(&files);
    ChangeSet {
        schema_version: 1,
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
        files,
        summary,
        warnings: vec![],
    }
}

fn render(mode: RenderMode, theme: Theme, color: bool) -> String {
    let cs = sample_changeset();
    let opts = RenderOptions {
        mode,
        theme,
        color_enabled: color,
        width: 80,
        context: 3,
    };
    let mut buf = Vec::new();
    semd_render::render(&cs, &opts, &mut buf).unwrap();
    String::from_utf8(buf).unwrap()
}

#[test]
fn raw_mono_snapshot() {
    insta::assert_snapshot!("raw_mono", render(RenderMode::Raw, Theme::Mono, false));
}

#[test]
fn stat_mono_snapshot() {
    insta::assert_snapshot!("stat_mono", render(RenderMode::Stat, Theme::Mono, false));
}

#[test]
fn raw_color_uses_ansi_roles() {
    let text = render(RenderMode::Raw, Theme::Default, true);
    assert!(text.contains("\x1b[31m-"), "removed lines are red:\n{text}");
    assert!(text.contains("\x1b[32m+"), "added lines are green:\n{text}");
    assert!(
        text.contains("\x1b[36m@@"),
        "hunk headers are cyan:\n{text}"
    );
}

#[test]
fn mono_output_has_no_escapes() {
    let text = render(RenderMode::Raw, Theme::Mono, false);
    assert!(!text.contains('\x1b'), "mono must be plain ASCII");
}

#[test]
fn json_has_no_ansi_regardless_of_theme() {
    let cs = sample_changeset();
    let plain = RenderOptions {
        mode: RenderMode::Json,
        theme: Theme::Mono,
        color_enabled: false,
        width: 80,
        context: 3,
    };
    let fancy = RenderOptions {
        mode: RenderMode::Json,
        theme: Theme::Default,
        color_enabled: true,
        width: 200,
        context: 3,
    };
    let mut a = Vec::new();
    let mut b = Vec::new();
    semd_render::render(&cs, &plain, &mut a).unwrap();
    semd_render::render(&cs, &fancy, &mut b).unwrap();
    assert_eq!(a, b, "JSON must not depend on theme/width/color");
    assert!(!String::from_utf8(a).unwrap().contains('\x1b'));
}

#[test]
fn json_compact_is_one_line() {
    let text = render(RenderMode::JsonCompact, Theme::Mono, false);
    assert_eq!(text.lines().count(), 1);
    let value: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(value["schema_version"], 1);
}

#[test]
fn semantic_mono_snapshot() {
    insta::assert_snapshot!(
        "semantic_mono",
        render(RenderMode::Semantic, Theme::Mono, false)
    );
}

#[test]
fn semantic_keeps_changed_lines_outside_symbol_spans() {
    let mut cs = sample_changeset();
    let file = &mut cs.files[0];
    file.hunks[0].old_lines = 4;
    file.hunks[0].new_lines = 4;
    file.hunks[0].lines.push(DiffLine {
        kind: DiffLineKind::Removed,
        old_lineno: Some(4),
        new_lineno: None,
        text: "// old outside".into(),
    });
    file.hunks[0].lines.push(DiffLine {
        kind: DiffLineKind::Added,
        old_lineno: None,
        new_lineno: Some(4),
        text: "// outside the symbol".into(),
    });
    let opts = RenderOptions {
        mode: RenderMode::Semantic,
        theme: Theme::Mono,
        color_enabled: false,
        width: 80,
        context: 3,
    };
    let mut buf = Vec::new();
    semd_render::render(&cs, &opts, &mut buf).unwrap();
    let text = String::from_utf8(buf).unwrap();
    assert!(text.contains("+// outside the symbol"), "{text}");
    assert!(text.contains("-// old outside"), "{text}");
}

#[test]
fn semantic_suppresses_hunks_whose_changes_are_inside_symbols() {
    let mut cs = sample_changeset();
    cs.files.truncate(1);
    let opts = RenderOptions {
        mode: RenderMode::Semantic,
        theme: Theme::Mono,
        color_enabled: false,
        width: 80,
        context: 3,
    };
    let mut buf = Vec::new();
    semd_render::render(&cs, &opts, &mut buf).unwrap();
    let text = String::from_utf8(buf).unwrap();
    assert!(!text.contains("@@"), "{text}");
    assert!(!text.contains("+    new_call();"), "{text}");
}

#[test]
fn semantic_color_uses_roles() {
    let text = render(RenderMode::Semantic, Theme::Default, true);
    assert!(
        text.contains("✎") || text.contains("\x1b["),
        "renamed glyph or color:\n{text}"
    );
}

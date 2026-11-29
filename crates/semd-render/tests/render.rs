//! Renderer tests on hand-built changesets (no git needed).

use semd_core::{
    AnalysisState, BlobId, ChangeSet, DiffLine, DiffLineKind, Evidence, FileChange, FileRef,
    FileStatus, Hunk, LineSpan, LocationChange, NameChange, RepoPath, Revision, SkipReason,
    Summary, SymbolDelta, Warning, WarningCode,
};
use semd_render::{filter::DeltaKinds, RenderMode, RenderOptions, SortOrder, Theme};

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

fn render_cs(cs: &ChangeSet, opts: &RenderOptions) -> String {
    let mut buf = Vec::new();
    semd_render::render(cs, opts, &mut buf).unwrap();
    String::from_utf8(buf).unwrap()
}

fn render(mode: RenderMode, theme: Theme, color: bool) -> String {
    let cs = sample_changeset();
    let opts = RenderOptions {
        mode,
        theme,
        color_enabled: color,
        width: 80,
        ..RenderOptions::default()
    };
    render_cs(&cs, &opts)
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
    let text = render(RenderMode::Raw, Theme::Ansi, true);
    assert!(text.contains("\x1b[31m-"), "removed lines are red:\n{text}");
    assert!(text.contains("\x1b[32m+"), "added lines are green:\n{text}");
    assert!(
        text.contains("\x1b[96m@@"),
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
        ..RenderOptions::default()
    };
    let fancy = RenderOptions {
        mode: RenderMode::Json,
        theme: Theme::Default,
        color_enabled: true,
        width: 200,
        ..RenderOptions::default()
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
        ..RenderOptions::default()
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
        ..RenderOptions::default()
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

#[test]
fn ansi_roles_snapshot() {
    let s = semd_render::theme::Styler::new(Theme::Default, true);
    let text = [
        s.add("add"),
        s.del("delete"),
        s.rename("rename"),
        s.mv("move"),
        s.refactor("refactor"),
        s.signature("signature"),
        s.header("header"),
        s.muted("muted"),
        s.context("context"),
        s.added_word("added_word"),
        s.removed_word("removed_word"),
    ]
    .join("\n");
    insta::assert_snapshot!("ansi_roles", text);
}

#[test]
fn side_by_side_shows_changed_body_columns() {
    let mut cs = sample_changeset();
    cs.files.truncate(1);
    let opts = RenderOptions {
        mode: RenderMode::Semantic,
        theme: Theme::Mono,
        width: 80,
        side_by_side: true,
        ..RenderOptions::default()
    };
    let text = render_cs(&cs, &opts);
    assert!(text.contains("old_call"), "{text}");
    assert!(text.contains("new_call"), "{text}");
    assert!(text.contains('│'), "{text}");
}

#[test]
fn legend_is_opt_in_and_mono_safe() {
    let cs = sample_changeset();
    let base = RenderOptions {
        mode: RenderMode::Semantic,
        theme: Theme::Mono,
        width: 80,
        ..RenderOptions::default()
    };
    assert!(!render_cs(&cs, &base).contains("[+] added"));
    let with_legend = RenderOptions {
        legend: true,
        ..base
    };
    let text = render_cs(&cs, &with_legend);
    assert!(text.contains("[+] added"), "{text}");
}

#[test]
fn long_symbol_lists_collapse_unless_expanded() {
    let mut cs = sample_changeset();
    let template = cs.files[0].symbols[0].clone();
    cs.files[0].symbols = (0..31)
        .map(|i| {
            let mut delta = template.clone();
            delta.name = Some(NameChange {
                from: format!("old_{i}"),
                to: format!("new_{i}"),
            });
            delta
        })
        .collect();
    let base = RenderOptions {
        mode: RenderMode::Semantic,
        theme: Theme::Mono,
        width: 80,
        ..RenderOptions::default()
    };
    let collapsed = render_cs(&cs, &base);
    assert!(collapsed.contains("+1 more (--expanded)"), "{collapsed}");
    let expanded = render_cs(
        &cs,
        &RenderOptions {
            expanded: true,
            ..base
        },
    );
    assert!(!expanded.contains("more (--expanded)"), "{expanded}");
    assert!(expanded.contains("new_30"), "{expanded}");
}

#[test]
fn filters_apply_to_json_but_summary_stays_full() {
    let cs = sample_changeset();
    let opts = RenderOptions {
        mode: RenderMode::JsonCompact,
        theme: Theme::Mono,
        width: 80,
        only: DeltaKinds::from_csv("body").unwrap(),
        min_confidence: 0.5,
        ..RenderOptions::default()
    };
    let text = render_cs(&cs, &opts);
    let value: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(value["files"][0]["symbols"], serde_json::json!([]));
    assert_eq!(value["summary"]["symbols"]["renamed"], 1);
}

#[test]
fn path_sort_orders_files_by_head_path() {
    let cs = sample_changeset();
    let opts = RenderOptions {
        mode: RenderMode::Semantic,
        theme: Theme::Mono,
        width: 80,
        sort: SortOrder::Path,
        ..RenderOptions::default()
    };
    let text = render_cs(&cs, &opts);
    let readme = text.find("README.md").unwrap();
    let img = text.find("img.bin").unwrap();
    let main = text.find("src/main.rs").unwrap();
    assert!(readme < img && img < main, "{text}");
}

#[test]
fn summary_only_keeps_semantic_rows_without_bodies() {
    let mut cs = sample_changeset();
    cs.files.truncate(1);
    let opts = RenderOptions {
        mode: RenderMode::Semantic,
        theme: Theme::Mono,
        width: 80,
        side_by_side: true,
        summary_only: true,
        ..RenderOptions::default()
    };
    let text = render_cs(&cs, &opts);
    assert!(text.contains("old_call"), "{text}");
    assert!(!text.contains('│'), "no body columns: {text}");
}

#[test]
fn summary_only_raw_keeps_headers_without_hunks() {
    let mut cs = sample_changeset();
    cs.files.truncate(1);
    let opts = RenderOptions {
        mode: RenderMode::Raw,
        theme: Theme::Mono,
        width: 80,
        summary_only: true,
        ..RenderOptions::default()
    };
    let text = render_cs(&cs, &opts);
    assert!(text.contains("diff --git"), "{text}");
    assert!(!text.contains("old_call"), "no hunk body: {text}");
}

#[test]
fn raw_side_by_side_keeps_both_sides() {
    let mut cs = sample_changeset();
    cs.files.truncate(1);
    let opts = RenderOptions {
        mode: RenderMode::Raw,
        theme: Theme::Mono,
        width: 80,
        side_by_side: true,
        ..RenderOptions::default()
    };
    let text = render_cs(&cs, &opts);
    assert!(text.contains("old_call"), "{text}");
    assert!(text.contains("new_call"), "{text}");
    assert!(text.contains('│'), "{text}");
}

#[test]
fn word_level_highlight_uses_background_roles() {
    let mut cs = sample_changeset();
    cs.files.truncate(1);
    let opts = RenderOptions {
        mode: RenderMode::Semantic,
        theme: Theme::Default,
        color_enabled: true,
        width: 80,
        side_by_side: true,
        ..RenderOptions::default()
    };
    let text = render_cs(&cs, &opts);
    assert!(text.contains("\x1b[48;2;31;74;40m"), "{text:?}");
    assert!(text.contains("\x1b[48;2;90;30;30m"), "{text:?}");
}

#[test]
fn every_line_fits_the_requested_width() {
    let mut cs = sample_changeset();
    cs.files[0].symbols[0].name = Some(NameChange {
        from: "a_very_long_old_symbol_name_that_keeps_going".into(),
        to: "a_very_long_new_symbol_name_that_keeps_going_and_going".into(),
    });
    for width in [60, 80, 200] {
        let opts = RenderOptions {
            mode: RenderMode::Semantic,
            theme: Theme::Mono,
            width,
            side_by_side: true,
            legend: true,
            ..RenderOptions::default()
        };
        let text = render_cs(&cs, &opts);
        for line in text.lines() {
            assert!(
                semd_render::layout::display_width(line) <= width,
                "width {width}: {line:?}"
            );
        }
    }
}

#[test]
fn toon_round_trips_the_changeset() {
    let cs = sample_changeset();
    let opts = RenderOptions {
        mode: RenderMode::Toon,
        theme: Theme::Mono,
        width: 80,
        ..RenderOptions::default()
    };
    let text = render_cs(&cs, &opts);
    assert!(text.starts_with("schema_version: 1"), "{text}");
    assert!(
        !text.contains('\u{1b}'),
        "machine output stays plain: {text}"
    );
    let back: ChangeSet = serde_toon::from_str(&text).expect("valid TOON");
    assert_eq!(back, cs);
}

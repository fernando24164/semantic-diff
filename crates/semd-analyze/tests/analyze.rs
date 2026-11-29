//! End-to-end matching over real repositories (parse → match → deltas).

use semd_analyze::{analyze, analyze_with_cache, FileInput, RawDiff};
use semd_core::{AnalysisConfig, ChangeSet, Revision};
use semd_git::{DiffRequest, Repo, Target};
use semd_testkit::TestRepo;

fn analyze_range(t: &TestRepo, base: &str, head: &str) -> ChangeSet {
    analyze_range_with_config(t, base, head, &AnalysisConfig::default())
}

fn analyze_range_with_config(
    t: &TestRepo,
    base: &str,
    head: &str,
    config: &AnalysisConfig,
) -> ChangeSet {
    analyze_range_with_cache(t, base, head, config, None)
}

fn analyze_range_with_cache(
    t: &TestRepo,
    base: &str,
    head: &str,
    config: &AnalysisConfig,
    cache: Option<&semd_parse::ParseCache>,
) -> ChangeSet {
    let repo = Repo::discover(t.path()).expect("discover");
    let base_id: semd_core::CommitId = base.parse().unwrap();
    let head_id: semd_core::CommitId = head.parse().unwrap();
    let req = DiffRequest::new(Target::Commit(base_id), Target::Commit(head_id));
    let changes = repo.diff(&req).expect("diff");
    let files = changes
        .into_iter()
        .map(|change| {
            let old_text = change.old.as_ref().map(|r| {
                let bytes = repo.read_blob(&r.blob).expect("read old blob");
                String::from_utf8_lossy(&bytes).into_owned()
            });
            let new_text = change.new.as_ref().map(|r| {
                let bytes = repo.read_blob(&r.blob).expect("read new blob");
                String::from_utf8_lossy(&bytes).into_owned()
            });
            FileInput {
                change,
                old_text,
                new_text,
            }
        })
        .collect();
    analyze_with_cache(
        RawDiff {
            base: Revision {
                spec: base.into(),
                commit: Some(base_id),
                label: "base".into(),
            },
            head: Revision {
                spec: head.into(),
                commit: Some(head_id),
                label: "head".into(),
            },
            files,
        },
        config,
        cache,
    )
}

fn symbols(cs: &ChangeSet) -> Vec<&semd_core::SymbolDelta> {
    cs.files.iter().flat_map(|f| f.symbols.iter()).collect()
}

#[test]
fn rename_function_body_unchanged() {
    let t = TestRepo::init();
    t.write("src/auth.rs", "fn parse_jwt(token: &str) -> u32 {\n    validate(token);\n    0\n}\nfn validate(_t: &str) {}\n");
    let base = t.commit("base");
    t.write("src/auth.rs", "fn parse_token(token: &str) -> u32 {\n    validate(token);\n    0\n}\nfn validate(_t: &str) {}\n");
    let head = t.commit("rename");

    let cs = analyze_range(&t, &base, &head);
    let deltas = symbols(&cs);
    assert_eq!(deltas.len(), 1, "{deltas:?}");
    let d = deltas[0];
    assert_eq!(d.name.as_ref().unwrap().from, "parse_jwt");
    assert_eq!(d.name.as_ref().unwrap().to, "parse_token");
    assert!(d.body.is_none(), "body unchanged: {d:?}");
    assert!(d.location.as_ref().unwrap().from_path == d.location.as_ref().unwrap().to_path);
    assert!(d.evidence.contains(&semd_core::Evidence::ExactBody));
    assert_eq!(d.confidence, 1.0);
}

#[test]
fn rename_and_move() {
    let t = TestRepo::init();
    t.write("src/auth.rs", "fn parse_jwt(token: &str) -> u32 {\n    validate(token);\n    0\n}\nfn validate(_t: &str) {}\n");
    let base = t.commit("base");
    t.remove("src/auth.rs");
    t.write("src/session.rs", "fn parse_token(token: &str) -> u32 {\n    validate(token);\n    0\n}\nfn validate(_t: &str) {}\n");
    let head = t.commit("move");

    let cs = analyze_range(&t, &base, &head);
    let deltas = symbols(&cs);
    // parse_* renamed+relocated; validate relocated.
    assert_eq!(deltas.len(), 2, "{deltas:?}");
    let renamed = deltas
        .iter()
        .find(|d| d.name.as_ref().unwrap().from == "parse_jwt")
        .unwrap();
    assert_eq!(renamed.name.as_ref().unwrap().to, "parse_token");
    assert_ne!(
        renamed.location.as_ref().unwrap().from_path,
        renamed.location.as_ref().unwrap().to_path
    );
    let relocated = deltas
        .iter()
        .find(|d| d.name.as_ref().unwrap().from == "validate")
        .unwrap();
    assert_eq!(relocated.name.as_ref().unwrap().to, "validate");
    assert_ne!(
        relocated.location.as_ref().unwrap().from_path,
        relocated.location.as_ref().unwrap().to_path
    );
}

#[test]
fn body_edit_reports_similarity() {
    let t = TestRepo::init();
    t.write(
        "lib.rs",
        "fn handle(n: u32) -> u32 {\n    let a = n;\n    let b = a + 1;\n    let c = b * 2;\n    let d = c - 3;\n    let e = d + 4;\n    e\n}\n",
    );
    let base = t.commit("base");
    t.write(
        "lib.rs",
        "fn handle(n: u32) -> u32 {\n    let a = n;\n    let b = a + 1;\n    let c = b * 20;\n    let d = c - 3;\n    let e = d + 4;\n    e\n}\n",
    );
    let head = t.commit("edit");

    let cs = analyze_range(&t, &base, &head);
    let deltas = symbols(&cs);
    assert_eq!(deltas.len(), 1, "{deltas:?}");
    let body = deltas[0].body.as_ref().expect("body change");
    assert!(
        body.similarity > 0.5 && body.similarity < 1.0,
        "similarity={}",
        body.similarity
    );
    assert!(deltas[0].signature.is_none());
}

#[test]
fn signature_change_not_body() {
    let t = TestRepo::init();
    t.write("lib.rs", "fn f(a: u32) -> u32 {\n    a\n}\n");
    let base = t.commit("base");
    t.write("lib.rs", "fn f(a: u32, b: u32) -> u32 {\n    a + b\n}\n");
    let head = t.commit("sig");

    let cs = analyze_range(&t, &base, &head);
    let deltas = symbols(&cs);
    assert_eq!(deltas.len(), 1, "{deltas:?}");
    let sig = deltas[0].signature.as_ref().expect("signature change");
    assert_eq!(sig.parameter_count_delta, 1);
}

#[test]
fn add_remove_without_matching() {
    let t = TestRepo::init();
    t.write(
        "lib.rs",
        "fn gone(x: u32) -> u32 {\n    x * 1111111111\n}\n",
    );
    let base = t.commit("base");
    t.write(
        "lib.rs",
        "fn fresh(y: &str) -> String {\n    format!(\"hi {y}\")\n}\n",
    );
    let head = t.commit("swap");

    let cs = analyze_range(&t, &base, &head);
    let deltas = symbols(&cs);
    assert_eq!(deltas.len(), 2, "{deltas:?}");
    assert!(deltas
        .iter()
        .any(|d| d.old.is_none() && d.name.as_ref().unwrap().to == "fresh"));
    assert!(deltas
        .iter()
        .any(|d| d.new.is_none() && d.name.as_ref().unwrap().from == "gone"));
    assert_eq!(cs.summary.symbols.added, 1);
    assert_eq!(cs.summary.symbols.removed, 1);
}

#[test]
fn formatting_only_marks_reformatted() {
    let t = TestRepo::init();
    t.write("lib.rs", "fn f(a: u32,b: u32) -> u32 {\n    a+b\n}\n");
    let base = t.commit("base");
    t.write(
        "lib.rs",
        "fn f(\n    a: u32,\n    b: u32,\n) -> u32 {\n    a + b\n}\n",
    );
    let head = t.commit("fmt");

    let cs = analyze_range(&t, &base, &head);
    let deltas = symbols(&cs);
    assert_eq!(deltas.len(), 1, "{deltas:?}");
    assert!(deltas[0].reformatted);
    assert!(deltas[0].body.is_none());
    assert_eq!(cs.summary.symbols.reformatted, 1);
}

#[test]
fn context_only_change_after_symbol_is_not_reformatted() {
    let t = TestRepo::init();
    t.write("lib.rs", "fn alpha() {\n    1\n}\n");
    let base = t.commit("base");
    t.write("lib.rs", "fn alpha() {\n    1\n}\n// note right after\n");
    let head = t.commit("comment");

    let cs = analyze_range(&t, &base, &head);
    assert!(symbols(&cs).is_empty(), "{cs:?}");
    assert_eq!(cs.summary.symbols.reformatted, 0);
}

#[test]
fn no_change_produces_no_symbols() {
    let t = TestRepo::init();
    t.write("lib.rs", "fn f() {}\n");
    let base = t.commit("base");
    t.write("lib.rs", "fn f() {}\n");
    let head = t.commit("same");

    let cs = analyze_range(&t, &base, &head);
    assert!(cs.files.is_empty());
    assert!(symbols(&cs).is_empty());
}

#[test]
fn duplicate_getters_produce_no_rename_claims() {
    let t = TestRepo::init();
    t.write(
        "lib.rs",
        "fn get_a() -> u32 {\n    1\n}\nfn get_b() -> u32 {\n    1\n}\n",
    );
    let base = t.commit("base");
    t.write(
        "lib.rs",
        "fn get_x() -> u32 {\n    1\n}\nfn get_y() -> u32 {\n    1\n}\n",
    );
    let head = t.commit("dupes");

    let cs = analyze_range(&t, &base, &head);
    let deltas = symbols(&cs);
    assert_eq!(deltas.len(), 4, "{deltas:?}");
    assert!(deltas
        .iter()
        .all(|d| d.name.as_ref().unwrap().from == d.name.as_ref().unwrap().to));
    assert_eq!(cs.summary.symbols.renamed, 0);
    assert_eq!(cs.summary.symbols.added, 2);
    assert_eq!(cs.summary.symbols.removed, 2);
}

#[test]
fn analysis_is_deterministic() {
    let t = TestRepo::init();
    t.write("src/auth.rs", "fn parse_jwt(token: &str) -> u32 {\n    validate(token);\n    0\n}\nfn validate(_t: &str) {}\n");
    let base = t.commit("base");
    t.remove("src/auth.rs");
    t.write("src/session.rs", "fn parse_token(token: &str) -> u32 {\n    validate(token);\n    0\n}\nfn validate(_t: &str) {}\n");
    let head = t.commit("move");

    let a = analyze_range(&t, &base, &head);
    let b = analyze_range(&t, &base, &head);
    assert_eq!(
        serde_json::to_string(&a).unwrap(),
        serde_json::to_string(&b).unwrap()
    );
}

#[test]
fn cross_file_kind_mismatch_produces_no_rename_claims() {
    // Same name, different kinds: matching requires equal `kind`
    // (ARCH §6.5), so this must stay added+removed, never a rename.
    let t = TestRepo::init();
    t.write("lib.rs", "fn item() -> u32 {\n    1\n}\n");
    let base = t.commit("base");
    t.write("lib.rs", "struct item;\n");
    let head = t.commit("kind-swap");

    let cs = analyze_range(&t, &base, &head);
    let deltas = symbols(&cs);
    assert_eq!(deltas.len(), 2, "{deltas:?}");
    assert!(deltas
        .iter()
        .all(|d| d.name.as_ref().unwrap().from == d.name.as_ref().unwrap().to));
    assert_eq!(cs.summary.symbols.renamed, 0);
}

#[test]
fn symbol_moved_between_two_modified_files_is_relocated() {
    // Both files already existed, so git reports two modified files and the
    // moved symbol can only be matched across files (never inside one pair).
    let gamma = "fn gamma(x: u32) -> u32 {\n    let a = x + 1;\n    let b = a + 2;\n    let c = b + 3;\n    let d = c + 4;\n    let e = d + 5;\n    e\n}\n";
    let t = TestRepo::init();
    t.write("a.rs", &format!("fn alpha() {{}}\nfn beta() {{}}\n{gamma}"));
    t.write("b.rs", "fn only_old() {}\n");
    let base = t.commit("base");
    t.write("a.rs", "fn alpha() {}\nfn beta() {}\n");
    t.write("b.rs", &format!("fn only_old() {{}}\n{gamma}"));
    let head = t.commit("move");

    let cs = analyze_range(&t, &base, &head);
    let rows = symbols(&cs);
    let moved: Vec<&semd_core::SymbolDelta> = rows
        .iter()
        .copied()
        .filter(|d| d.name.as_ref().is_some_and(|n| n.to == "gamma"))
        .collect();
    assert_eq!(moved.len(), 1, "{rows:?}");
    let d = moved[0];
    assert_eq!(d.name.as_ref().unwrap().from, "gamma");
    // The old side must come from a.rs, not be dropped as "added".
    assert!(d.old.is_some(), "old side resolved: {d:?}");
    let loc = d.location.as_ref().unwrap();
    assert_eq!(loc.from_path.0, "a.rs");
    assert_eq!(loc.to_path.0, "b.rs");
    assert_eq!(cs.summary.symbols.relocated, 1, "{:?}", cs.summary.symbols);
    assert_eq!(cs.summary.symbols.added, 0, "{:?}", cs.summary.symbols);
    assert_eq!(cs.summary.symbols.removed, 0, "{:?}", cs.summary.symbols);
}

#[test]
fn strict_thresholds_suppress_fuzzy_pairing() {
    // Same kind, similar-but-edited bodies under different names: the
    // default config pairs them fuzzily, while impossibly strict
    // thresholds leave added+removed.
    let old_body = "fn alpha(x: u32) -> u32 {\n    let v0 = x + 1;\n    let v1 = v0 + 1;\n    let v2 = v1 + 2;\n    let v3 = v2 + 3;\n    let v4 = v3 + 4;\n    let v5 = v4 + 5;\n    let v6 = v5 + 6;\n    let v7 = v6 + 7;\n    let v8 = v7 + 8;\n    let v9 = v8 + 9;\n    let v10 = v9 + 10;\n    let v11 = v10 + 11;\n    let v12 = v11 + 12;\n    let v13 = v12 + 13;\n    let v14 = v13 + 14;\n    let v15 = v14 + 15;\n    v15\n}\n";
    let new_body = "fn beta(x: u32) -> u32 {\n    let v0 = x + 1;\n    let v1 = v0 + 1;\n    let v2 = v1 + 2;\n    let v3 = v2 + 3;\n    let v4 = v3 + 4;\n    let v5 = v4 + 5;\n    let v6 = v5 + 6;\n    let v7 = v6 + 7;\n    let v8 = v7 + 99;\n    let v9 = v8 + 9;\n    let v10 = v9 + 10;\n    let v11 = v10 + 11;\n    let v12 = v11 + 12;\n    let v13 = v12 + 13;\n    let v14 = v13 + 14;\n    let v15 = v14 + 15;\n    v15\n}\n";
    let t = TestRepo::init();
    t.write("lib.rs", old_body);
    let base = t.commit("base");
    t.write("lib.rs", new_body);
    let head = t.commit("edit");

    let cs = analyze_range(&t, &base, &head);
    assert_eq!(symbols(&cs).len(), 1, "{:?}", symbols(&cs));

    // Re-run with strict thresholds: no fuzzy pairing allowed.
    let repo = Repo::discover(t.path()).expect("discover");
    let base_id: semd_core::CommitId = base.parse().unwrap();
    let head_id: semd_core::CommitId = head.parse().unwrap();
    let req = DiffRequest::new(Target::Commit(base_id), Target::Commit(head_id));
    let changes = repo.diff(&req).expect("diff");
    let files = changes
        .into_iter()
        .map(|change| {
            let old_text = change.old.as_ref().map(|r| {
                let bytes = repo.read_blob(&r.blob).expect("read old blob");
                String::from_utf8_lossy(&bytes).into_owned()
            });
            let new_text = change.new.as_ref().map(|r| {
                let bytes = repo.read_blob(&r.blob).expect("read new blob");
                String::from_utf8_lossy(&bytes).into_owned()
            });
            FileInput {
                change,
                old_text,
                new_text,
            }
        })
        .collect();
    let strict = AnalysisConfig {
        min_similarity: 1.0,
        cross_file_min_similarity: 1.0,
        ..AnalysisConfig::default()
    };
    let cs = analyze(
        RawDiff {
            base: Revision {
                spec: base.clone(),
                commit: Some(base_id),
                label: "base".into(),
            },
            head: Revision {
                spec: head.clone(),
                commit: Some(head_id),
                label: "head".into(),
            },
            files,
        },
        &strict,
    );
    let deltas = symbols(&cs);
    assert_eq!(deltas.len(), 2, "{deltas:?}");
    assert!(deltas.iter().all(|d| d.old.is_none() || d.new.is_none()));
}

#[test]
fn block_move_within_file_is_reported() {
    let t = TestRepo::init();
    t.write(
        "lib.rs",
        "fn alpha() {\n    step_one();\n    step_two();\n    step_three();\n    step_four();\n    tail_a();\n}\n\nfn beta() {\n    keep_b();\n}\n",
    );
    let base = t.commit("base");
    t.write(
        "lib.rs",
        "fn alpha() {\n    tail_a();\n}\n\nfn beta() {\n    keep_b();\n    step_one();\n    step_two();\n    step_three();\n    step_four();\n}\n",
    );
    let head = t.commit("move");

    let cs = analyze_range(&t, &base, &head);
    assert_eq!(cs.summary.block_moves, 1, "{cs:?}");
    let file = &cs.files[0];
    assert_eq!(file.block_moves.len(), 1);
    let block = &file.block_moves[0];
    assert_eq!(block.from.path.0, "lib.rs");
    assert_eq!(block.to.path.0, "lib.rs");
    assert!(block.lines >= 4, "{block:?}");
    assert_eq!(block.confidence, 1.0);
}

#[test]
fn block_move_across_files_is_reported_on_destination() {
    let t = TestRepo::init();
    t.write(
        "src/a.rs",
        "fn alpha() {\n    step_one();\n    step_two();\n    step_three();\n    step_four();\n    tail_a();\n}\n",
    );
    t.write("src/b.rs", "fn beta() {\n    keep_b();\n}\n");
    let base = t.commit("base");
    t.write("src/a.rs", "fn alpha() {\n    tail_a();\n}\n");
    t.write(
        "src/b.rs",
        "fn beta() {\n    keep_b();\n    step_one();\n    step_two();\n    step_three();\n    step_four();\n}\n",
    );
    let head = t.commit("move");

    let cs = analyze_range(&t, &base, &head);
    assert_eq!(cs.summary.block_moves, 1, "{cs:?}");
    let dest = cs
        .files
        .iter()
        .find(|f| f.block_moves.len() == 1)
        .expect("destination file holds the block move");
    let block = &dest.block_moves[0];
    assert_eq!(block.from.path.0, "src/a.rs");
    assert_eq!(block.to.path.0, "src/b.rs");
}

#[test]
fn extract_function_is_a_hint_on_the_added_row() {
    let t = TestRepo::init();
    t.write(
        "lib.rs",
        "fn login() {\n    validate();\n    issue();\n    persist();\n    audit();\n    done();\n}\n\nfn validate() {}\nfn issue() {}\nfn persist() {}\nfn audit() {}\nfn done() {}\n",
    );
    let base = t.commit("base");
    t.write(
        "lib.rs",
        "fn login() {\n    setup();\n    done();\n}\n\nfn setup() {\n     validate();\n     issue();\n     persist();\n     audit();\n}\n\nfn validate() {}\nfn issue() {}\nfn persist() {}\nfn audit() {}\nfn done() {}\n",
    );
    let head = t.commit("extract");

    let cs = analyze_range(&t, &base, &head);
    let added = symbols(&cs)
        .iter()
        .find(|d| d.old.is_none() && d.name.as_ref().is_some_and(|n| n.to == "setup"))
        .copied()
        .expect("setup row");
    assert_eq!(added.refactor.len(), 1, "{added:?}");
    match &added.refactor[0] {
        semd_core::RefactorHint::Extract {
            into,
            from,
            coverage,
        } => {
            assert_eq!(into.name, "setup");
            assert_eq!(from.len(), 1, "{from:?}");
            assert_eq!(from[0].name, "login");
            assert!(*coverage >= 0.6, "{coverage}");
        }
        other => panic!("expected extract hint, got {other:?}"),
    }
}

#[test]
fn inline_function_is_a_hint_on_the_removed_row() {
    let t = TestRepo::init();
    t.write(
        "lib.rs",
        "fn login() {\n    done();\n}\n\nfn setup() {\n    validate();\n    issue();\n    persist();\n    audit();\n}\n\nfn validate() {}\nfn issue() {}\nfn persist() {}\nfn audit() {}\nfn done() {}\n",
    );
    let base = t.commit("base");
    t.write(
        "lib.rs",
        "fn login() {\n     validate();\n     issue();\n     persist();\n     audit();\n    done();\n}\n\nfn validate() {}\nfn issue() {}\nfn persist() {}\nfn audit() {}\nfn done() {}\n",
    );
    let head = t.commit("inline");

    let cs = analyze_range(&t, &base, &head);
    let removed = symbols(&cs)
        .iter()
        .find(|d| d.new.is_none() && d.name.as_ref().is_some_and(|n| n.from == "setup"))
        .copied()
        .expect("setup row");
    assert_eq!(removed.refactor.len(), 1, "{removed:?}");
    match &removed.refactor[0] {
        semd_core::RefactorHint::Inline {
            from,
            into,
            coverage,
        } => {
            assert_eq!(from.name, "setup");
            assert_eq!(into.len(), 1, "{into:?}");
            assert_eq!(into[0].name, "login");
            assert!(*coverage >= 0.6, "{coverage}");
        }
        other => panic!("expected inline hint, got {other:?}"),
    }
}

#[test]
fn wrapper_is_a_low_confidence_hint() {
    let t = TestRepo::init();
    t.write(
        "lib.rs",
        "fn inner(x: u32) -> u32 {\n    x + 1\n}\n\nfn caller(x: u32) -> u32 {\n    inner(x)\n}\n",
    );
    let base = t.commit("base");
    t.write(
        "lib.rs",
        "fn inner(x: u32) -> u32 {\n    x + 1\n}\n\nfn wrapper(x: u32) -> u32 {\n    inner(x)\n}\n\nfn caller(x: u32) -> u32 {\n    wrapper(x)\n}\n",
    );
    let head = t.commit("wrapper");

    let cs = analyze_range(&t, &base, &head);
    let added = symbols(&cs)
        .iter()
        .find(|d| d.old.is_none() && d.name.as_ref().is_some_and(|n| n.to == "wrapper"))
        .copied()
        .expect("wrapper row");
    assert_eq!(added.refactor.len(), 1, "{added:?}");
    match &added.refactor[0] {
        semd_core::RefactorHint::Wrapper { wraps, confidence } => {
            assert_eq!(wraps.name, "inner");
            assert!(*confidence >= 0.6, "{confidence}");
        }
        other => panic!("expected wrapper hint, got {other:?}"),
    }
}

#[test]
fn total_symbol_budget_truncates_deterministically() {
    let t = TestRepo::init();
    let mut src = String::new();
    for i in 0..20 {
        src.push_str(&format!("fn f{i}() {{}}\n"));
    }
    t.write("lib.rs", &src);
    let base = t.commit("base");
    t.write("lib.rs", &format!("{src}// touch\n"));
    let head = t.commit("touch");

    let repo = Repo::discover(t.path()).expect("discover");
    let base_id: semd_core::CommitId = base.parse().unwrap();
    let head_id: semd_core::CommitId = head.parse().unwrap();
    let req = DiffRequest::new(Target::Commit(base_id), Target::Commit(head_id));
    let changes = repo.diff(&req).expect("diff");
    let files = changes
        .into_iter()
        .map(|change| {
            let old_text = change.old.as_ref().map(|r| {
                let bytes = repo.read_blob(&r.blob).expect("read old blob");
                String::from_utf8_lossy(&bytes).into_owned()
            });
            let new_text = change.new.as_ref().map(|r| {
                let bytes = repo.read_blob(&r.blob).expect("read new blob");
                String::from_utf8_lossy(&bytes).into_owned()
            });
            FileInput {
                change,
                old_text,
                new_text,
            }
        })
        .collect();
    let config = AnalysisConfig {
        max_total_symbols: 4,
        ..AnalysisConfig::default()
    };
    let cs = analyze(
        RawDiff {
            base: Revision {
                spec: base,
                commit: Some(base_id),
                label: "base".into(),
            },
            head: Revision {
                spec: head,
                commit: Some(head_id),
                label: "head".into(),
            },
            files,
        },
        &config,
    );
    assert_eq!(cs.warnings.len(), 1, "one top-level warning: {cs:?}");
    assert_eq!(
        cs.warnings[0].path,
        Some(semd_core::RepoPath::new("lib.rs"))
    );
    assert!(
        cs.warnings[0].message.contains("lib.rs"),
        "{}",
        cs.warnings[0].message
    );
    let truncated = cs
        .files
        .iter()
        .flat_map(|f| f.warnings.iter())
        .filter(|w| w.message == "symbol table truncated (total budget)")
        .count();
    assert_eq!(truncated, 1, "one file warns: {cs:?}");
}

#[test]
fn parse_cache_does_not_change_results() {
    let t = TestRepo::init();
    t.write(
        "src/auth.rs",
        "pub fn parse_jwt(token: &str) -> u32 {\n    validate(token);\n    1\n}\nfn validate(_t: &str) {}\n",
    );
    let base = t.commit("base");
    t.write(
        "src/auth.rs",
        "pub fn parse_token(token: &str) -> u32 {\n    validate(token);\n    2\n}\nfn validate(_t: &str) {}\n",
    );
    t.write(
        "src/session.rs",
        "pub fn refresh(value: u32) -> u32 {\n    value.wrapping_add(1)\n}\n",
    );
    let head = t.commit("head");

    let uncached = analyze_range(&t, &base, &head);
    let dir = tempfile::tempdir().unwrap();
    let cache = semd_parse::ParseCache::open_at(dir.path().to_path_buf()).unwrap();
    let config = AnalysisConfig::default();
    let cold = analyze_range_with_cache(&t, &base, &head, &config, Some(&cache));
    let warm = analyze_range_with_cache(&t, &base, &head, &config, Some(&cache));

    let uncached = serde_json::to_value(&uncached).unwrap();
    assert_eq!(serde_json::to_value(&cold).unwrap(), uncached);
    assert_eq!(serde_json::to_value(&warm).unwrap(), uncached);
}

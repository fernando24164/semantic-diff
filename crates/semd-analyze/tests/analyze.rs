//! End-to-end matching over real repositories (parse → match → deltas).

use semd_analyze::{analyze, FileInput, RawDiff};
use semd_core::{AnalysisConfig, ChangeSet, Revision};
use semd_git::{DiffRequest, Repo, Target};
use semd_testkit::TestRepo;

fn analyze_range(t: &TestRepo, base: &str, head: &str) -> ChangeSet {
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
    analyze(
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
        &AnalysisConfig::default(),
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

//! Symbol-tree fixtures: `fixtures/rust/<case>/old` parsed directly.
//!
//! These fixtures assert extraction (names, kinds, spans, qualification),
//! not diffs — hence the `.symbols-only` marker that keeps `xtask fixtures`
//! on the diff cases.

use std::path::PathBuf;

fn fixture_dir(case: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/rust")
        .join(case)
}

/// Extract every `.rs` file under `old/` into the harness JSON shape:
/// `{files: [{path, language, symbols: [{kind, name, qualified_name,
/// visibility, span, signature}]}]}`.
fn extract_fixture(case: &str) -> serde_json::Value {
    let old = fixture_dir(case).join("old");
    let mut files = Vec::new();
    collect_rs(&old, &old, &mut files);
    files.sort_by(|a: &serde_json::Value, b: &serde_json::Value| {
        a["path"].as_str().cmp(&b["path"].as_str())
    });
    serde_json::json!({"files": files})
}

fn collect_rs(root: &std::path::Path, dir: &std::path::Path, out: &mut Vec<serde_json::Value>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .expect("read fixture dir")
        .collect::<Result<_, _>>()
        .expect("entries");
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        if path.is_dir() {
            collect_rs(root, &path, out);
            continue;
        }
        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        let rel = path
            .strip_prefix(root)
            .expect("relative fixture path")
            .to_string_lossy()
            .replace('\\', "/");
        let text = std::fs::read_to_string(&path).expect("read fixture source");
        let parsed = semd_parse::extract_file(&semd_core::RepoPath::new(&rel), &text)
            .expect("parse fixture")
            .expect("rust detected");
        let symbols: Vec<serde_json::Value> = parsed
            .symbols
            .iter()
            .map(|s| {
                serde_json::json!({
                    "kind": s.kind,
                    "name": s.name,
                    "qualified_name": s.qualified_name,
                    "visibility": s.visibility,
                    "span": s.span,
                    "signature": s.signature,
                })
            })
            .collect();
        out.push(serde_json::json!({"path": rel, "language": "rust", "symbols": symbols}));
    }
}

#[test]
fn symbol_tree() {
    let dir = fixture_dir("symbol-tree");
    let actual = extract_fixture("symbol-tree");
    let expected = semd_testkit::load_facts(&dir);
    semd_testkit::assert_subset(&actual, &expected);
}

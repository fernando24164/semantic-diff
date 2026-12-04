//! `read_tree` for the `symbols` command: sorted entries, skips explicit.

use semd_git::{Repo, TreeSkip};
use semd_testkit::TestRepo;

const TOTAL: u64 = 1 << 20;

#[test]
fn read_tree_lists_files_sorted_with_skips() {
    let t = TestRepo::init();
    t.write("src/lib.rs", "fn f() {}\n");
    t.write("z.txt", "plain\n");
    t.write_bytes("img.bin", b"\x00\x01binary");
    let sha = t.commit("base");

    let repo = Repo::discover(t.path()).expect("discover");
    let entries = repo
        .read_tree(&sha.parse().unwrap(), 1024, TOTAL, None, |_| true)
        .expect("read tree");
    let paths: Vec<&str> = entries.iter().map(|e| e.path.0.as_str()).collect();
    assert_eq!(paths, vec!["img.bin", "src/lib.rs", "z.txt"]);
    assert!(entries[1].skip.is_none());
    assert_eq!(entries[0].skip, Some(TreeSkip::Binary));

    let small = repo
        .read_tree(&sha.parse().unwrap(), 2, TOTAL, None, |_| true)
        .expect("read tree capped");
    assert!(small
        .iter()
        .all(|e| e.skip == Some(TreeSkip::TooLarge) || e.bytes.is_none()));
}

#[test]
fn read_tree_stops_at_total_budget() {
    let t = TestRepo::init();
    t.write("a.txt", "aaaa");
    t.write("b.txt", "bbbb");
    t.write("c.txt", "cccc");
    let sha = t.commit("base");

    let repo = Repo::discover(t.path()).expect("discover");
    let entries = repo
        .read_tree(&sha.parse().unwrap(), 1024, 8, None, |_| true)
        .expect("read tree");

    assert_eq!(entries[0].bytes.as_deref(), Some(b"aaaa".as_slice()));
    assert_eq!(entries[1].bytes.as_deref(), Some(b"bbbb".as_slice()));
    assert_eq!(entries[2].skip, Some(TreeSkip::TotalBudget));
    assert!(entries[2].bytes.is_none());
}

// APFS rejects arbitrary non-UTF-8 names; only Linux can create them here.
#[cfg(target_os = "linux")]
#[test]
fn read_tree_reports_non_utf8_names_instead_of_omitting_them() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt as _;

    let t = TestRepo::init();
    let path = t.path().join(OsStr::from_bytes(b"caf\xe9.rs"));
    std::fs::write(&path, b"fn alpha() {}\n").unwrap();
    let sha = t.commit("base");

    let repo = Repo::discover(t.path()).expect("discover");
    let entries = repo
        .read_tree(&sha.parse().unwrap(), 1024, TOTAL, None, |_| true)
        .expect("read tree");
    assert_eq!(entries.len(), 1, "{entries:?}");
    assert_eq!(entries[0].path.0, "caf\u{fffd}.rs");
    assert_eq!(entries[0].skip, Some(TreeSkip::NonUtf8Path));
    assert!(entries[0].bytes.is_none());
}

#[cfg(target_os = "linux")]
#[test]
fn read_tree_reports_non_utf8_directory_names() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt as _;

    let t = TestRepo::init();
    let dir = t.path().join(OsStr::from_bytes(b"caf\xe9"));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("lib.rs"), b"fn alpha() {}\n").unwrap();
    let sha = t.commit("base");

    let repo = Repo::discover(t.path()).expect("discover");
    let entries = repo
        .read_tree(&sha.parse().unwrap(), 1024, TOTAL, None, |_| true)
        .expect("read tree");
    assert_eq!(entries.len(), 1, "{entries:?}");
    assert_eq!(entries[0].path.0, "caf\u{fffd}/lib.rs");
    assert_eq!(entries[0].skip, Some(TreeSkip::NonUtf8Path));
    assert!(entries[0].bytes.is_none());
}

#[test]
fn read_tree_filters_unsupported_files_before_byte_budget() {
    let t = TestRepo::init();
    t.write("a.txt", "aaaa");
    t.write("b.rs", "fn b() {}\n");
    let sha = t.commit("base");

    let repo = Repo::discover(t.path()).expect("discover");
    let entries = repo
        .read_tree(
            &sha.parse().unwrap(),
            1024,
            b"fn b() {}\n".len() as u64,
            None,
            |path| path.0.ends_with(".rs"),
        )
        .expect("read tree");
    assert_eq!(entries.len(), 1, "{entries:?}");
    assert_eq!(entries[0].path.0, "b.rs");
    assert_eq!(entries[0].bytes.as_deref(), Some(b"fn b() {}\n".as_slice()));
}

#[test]
fn read_tree_filters_by_path_prefix_before_reading() {
    let t = TestRepo::init();
    t.write("src/lib.rs", "fn f() {}\n");
    t.write("src/a/b.rs", "fn g() {}\n");
    t.write("src2/x.rs", "fn h() {}\n");
    t.write("other.rs", "fn i() {}\n");
    let sha = t.commit("base");

    let repo = Repo::discover(t.path()).expect("discover");
    let entries = repo
        .read_tree(&sha.parse().unwrap(), 1024, TOTAL, Some("src"), |_| true)
        .expect("read tree");
    let paths: Vec<&str> = entries.iter().map(|e| e.path.0.as_str()).collect();
    assert_eq!(paths, vec!["src/a/b.rs", "src/lib.rs"]);
}

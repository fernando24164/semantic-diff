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
        .read_tree(&sha.parse().unwrap(), 1024, TOTAL, None)
        .expect("read tree");
    let paths: Vec<&str> = entries.iter().map(|e| e.path.0.as_str()).collect();
    assert_eq!(paths, vec!["img.bin", "src/lib.rs", "z.txt"]);
    assert!(entries[1].skip.is_none());
    assert_eq!(entries[0].skip, Some(TreeSkip::Binary));

    let small = repo
        .read_tree(&sha.parse().unwrap(), 2, TOTAL, None)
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
        .read_tree(&sha.parse().unwrap(), 1024, 8, None)
        .expect("read tree");

    assert_eq!(entries[0].bytes.as_deref(), Some(b"aaaa".as_slice()));
    assert_eq!(entries[1].bytes.as_deref(), Some(b"bbbb".as_slice()));
    assert_eq!(entries[2].skip, Some(TreeSkip::TotalBudget));
    assert!(entries[2].bytes.is_none());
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
        .read_tree(&sha.parse().unwrap(), 1024, TOTAL, Some("src"))
        .expect("read tree");
    let paths: Vec<&str> = entries.iter().map(|e| e.path.0.as_str()).collect();
    assert_eq!(paths, vec!["src/a/b.rs", "src/lib.rs"]);
}

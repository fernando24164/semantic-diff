//! `read_tree` for the `symbols` command: sorted entries, skips explicit.

use semd_git::{Repo, TreeSkip};
use semd_testkit::TestRepo;

#[test]
fn read_tree_lists_files_sorted_with_skips() {
    let t = TestRepo::init();
    t.write("src/lib.rs", "fn f() {}\n");
    t.write("z.txt", "plain\n");
    t.write_bytes("img.bin", b"\x00\x01binary");
    let sha = t.commit("base");

    let repo = Repo::discover(t.path()).expect("discover");
    let entries = repo
        .read_tree(&sha.parse().unwrap(), 1024)
        .expect("read tree");
    let paths: Vec<&str> = entries.iter().map(|e| e.path.0.as_str()).collect();
    assert_eq!(paths, vec!["img.bin", "src/lib.rs", "z.txt"]);
    assert!(entries[1].skip.is_none());
    assert_eq!(entries[0].skip, Some(TreeSkip::Binary));

    let small = repo
        .read_tree(&sha.parse().unwrap(), 2)
        .expect("read tree capped");
    assert!(small
        .iter()
        .all(|e| e.skip == Some(TreeSkip::TooLarge) || e.bytes.is_none()));
}

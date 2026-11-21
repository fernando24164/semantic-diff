//! Revspec parsing and resolution: two-dot, three-dot, staged, errors.

use semd_git::{Repo, RevSpec, Target};
use semd_testkit::TestRepo;

fn open(repo: &TestRepo) -> Repo {
    Repo::discover(repo.path()).expect("discover test repo")
}

#[test]
fn parse_single_two_dot_three_dot() {
    assert!(matches!(
        RevSpec::parse("HEAD~1"),
        Ok(RevSpec::RevToWorktree(_))
    ));
    assert!(matches!(RevSpec::parse("a..b"), Ok(RevSpec::TwoDot { .. })));
    assert!(matches!(
        RevSpec::parse("a...b"),
        Ok(RevSpec::ThreeDot { .. })
    ));
}

#[test]
fn parse_rejects_empties() {
    for bad in ["", "a..", "..b", "a...", "...b", "..", "..."] {
        let err = RevSpec::parse(bad).expect_err(format!("{bad} should fail").as_str());
        assert!(
            err.to_string().contains(bad),
            "error names the revspec: {err}"
        );
    }
}

#[test]
fn two_dot_resolves_both_ends() {
    let t = TestRepo::init();
    t.write("f.txt", "a\n");
    let a = t.commit("a");
    t.write("f.txt", "b\n");
    let b = t.commit("b");

    let resolved = open(&t)
        .resolve(&RevSpec::TwoDot {
            base: a.clone(),
            head: b.clone(),
        })
        .expect("resolve two-dot");
    assert!(matches!(resolved.base, Target::Commit(_)));
    assert!(matches!(resolved.head, Target::Commit(_)));
    assert_eq!(
        resolved.base_rev.commit.expect("base commit").to_string(),
        a
    );
    assert_eq!(
        resolved.head_rev.commit.expect("head commit").to_string(),
        b
    );
    assert!(resolved.merge_base.is_none());
}

#[test]
fn three_dot_resolves_merge_base() {
    let t = TestRepo::init();
    t.write("f.txt", "root\n");
    let root = t.commit("root");
    t.branch("topic");
    t.write("f.txt", "root\nleft\n");
    let left = t.commit("left");
    t.checkout("topic");
    t.write("g.txt", "right\n");
    let right = t.commit("right");

    let resolved = open(&t)
        .resolve(&RevSpec::ThreeDot {
            base: left.clone(),
            head: right.clone(),
        })
        .expect("resolve three-dot");
    assert_eq!(
        resolved.base_rev.commit.expect("base commit").to_string(),
        root
    );
    assert_eq!(
        resolved.head_rev.commit.expect("head commit").to_string(),
        right
    );
    assert_eq!(resolved.merge_base.expect("merge-base").to_string(), root);
}

#[test]
fn three_dot_without_merge_base_errors() {
    let t = TestRepo::init();
    t.write("f.txt", "a\n");
    let a = t.commit("a");
    // Disconnected history: a parentless commit in the same object database.
    let orphan = {
        let repo = t.repo();
        let sig = git2::Signature::new(
            "semd-test",
            "semd-test@example.com",
            &git2::Time::new(1_700_000_000, 0),
        )
        .unwrap();
        let empty_id = repo.treebuilder(None).unwrap().write().unwrap();
        let empty_tree = repo.find_tree(empty_id).unwrap();
        repo.commit(None, &sig, &sig, "orphan", &empty_tree, &[])
            .unwrap()
            .to_string()
    };

    let err = open(&t)
        .resolve(&RevSpec::ThreeDot {
            base: a.clone(),
            head: orphan,
        })
        .expect_err("disconnected histories have no merge-base");
    assert!(
        err.to_string().contains(&a),
        "error names the revspec: {err}"
    );
}

#[test]
fn bad_revision_names_the_revspec() {
    let t = TestRepo::init();
    t.write("f.txt", "a\n");
    t.commit("a");
    let err = open(&t)
        .resolve(&RevSpec::parse("no-such-ref-xyz").unwrap())
        .expect_err("unknown ref must fail");
    assert!(err.to_string().contains("no-such-ref-xyz"), "{err}");
}

#[test]
fn unborn_head_is_a_clear_error() {
    let t = TestRepo::init();
    let err = open(&t)
        .resolve(&RevSpec::HeadToWorktree)
        .expect_err("empty repo");
    assert!(err.to_string().contains("no commits yet"), "{err}");
}

#[test]
fn staged_resolves_index() {
    let t = TestRepo::init();
    t.write("f.txt", "a\n");
    let base = t.commit("a");
    let resolved = open(&t)
        .resolve(&RevSpec::HeadToIndex)
        .expect("resolve staged");
    assert!(matches!(resolved.head, Target::Index));
    assert_eq!(resolved.base_rev.commit.expect("base").to_string(), base);
}

#[test]
fn not_a_repo_errors() {
    let dir = tempfile::tempdir().unwrap();
    let err = Repo::discover(dir.path())
        .err()
        .expect("outside a repo must fail");
    assert!(err.to_string().contains("not a git repository"), "{err}");
}

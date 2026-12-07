use std::ffi::OsString;

use coral_core::testutil::{Teammate, TestRepo, with_origin};

fn argv(repo: &TestRepo, args: &[&str]) -> Vec<OsString> {
    ["coral", "--repo", repo.path().to_str().unwrap()]
        .into_iter()
        .chain(args.iter().copied())
        .map(OsString::from)
        .collect()
}

/// `coral undo` takes a commit back as the window does: the branch steps back and the change
/// is staged again. Journalled like any other write, it wrote the commit's parent over the
/// files the commit had changed once other work let the undo through at all.
#[tokio::test]
async fn undoing_a_commit_keeps_its_change_beside_other_work() {
    let repo = TestRepo::new()
        .write("a.txt", "1\n")
        .write("b.txt", "1\n")
        .commit("base");
    let base = repo.git(["rev-parse", "HEAD"]);
    std::fs::write(repo.path().join("a.txt"), "committed\n").unwrap();
    repo.git(["add", "a.txt"]);
    coral_cli::run(argv(&repo, &["commit", "-m", "a"])).await;
    std::fs::write(repo.path().join("b.txt"), "being written\n").unwrap();

    coral_cli::run(argv(&repo, &["undo"])).await;

    assert_eq!(repo.git(["rev-parse", "HEAD"]), base);
    assert_eq!(repo.git(["status", "--porcelain"]), "M  a.txt\n M b.txt");
    assert_eq!(
        std::fs::read_to_string(repo.path().join("a.txt")).unwrap(),
        "committed\n"
    );
}

/// A checkout whose post-checkout hook fails has still switched branches: git gives the hook's
/// exit as its own. Not journaled, `coral undo` then said there was nothing to undo.
#[cfg(unix)]
#[tokio::test]
async fn a_checkout_that_failed_after_switching_can_be_undone() {
    use coral_core::testutil::executable;
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    repo.git(["branch", "other"]);
    let hook = repo.path().join(".git/hooks/post-checkout");
    executable(&hook, "#!/bin/sh\nexit 1\n");
    coral_cli::run(argv(&repo, &["checkout", "other"])).await;
    assert_eq!(repo.git(["symbolic-ref", "--short", "HEAD"]), "other");

    coral_cli::run(argv(&repo, &["undo"])).await;

    assert_eq!(repo.git(["symbolic-ref", "--short", "HEAD"]), "main");
}

/// A pull moves the branch as any other write does. Not journaled, `coral undo` after it took
/// back the step before, a tag made a moment earlier, and the pulled commits stayed.
#[tokio::test]
async fn undoing_a_pull_takes_the_pull_back() {
    let (repo, _home, origin) = with_origin();
    let before = repo.git(["rev-parse", "HEAD"]);
    let teammate = Teammate::of(&origin);
    teammate.write("t.txt", "theirs\n");
    teammate.git(&["add", "t.txt"]);
    teammate.git(&["commit", "--quiet", "-m", "theirs"]);
    teammate.git(&["push", "--quiet", "origin", "main"]);
    coral_cli::run(argv(&repo, &["tag-create", "v1"])).await;
    coral_cli::run(argv(&repo, &["pull"])).await;
    assert_ne!(repo.git(["rev-parse", "HEAD"]), before, "pulled");

    coral_cli::run(argv(&repo, &["undo"])).await;

    assert_eq!(repo.git(["rev-parse", "HEAD"]), before);
    assert_eq!(repo.git(["tag", "--list", "v1"]), "v1");
}

/// The same for a patch applied as a commit.
#[tokio::test]
async fn undoing_a_patch_applied_takes_its_commit_back() {
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    let base = repo.git(["rev-parse", "HEAD"]);
    let repo = repo.write("a.txt", "2\n").commit("two");
    let dir = tempfile::tempdir().unwrap();
    let patch = dir.path().join("two.patch");
    repo.git([
        "format-patch",
        "-1",
        "--quiet",
        "-o",
        dir.path().to_str().unwrap(),
    ]);
    let written = std::fs::read_dir(dir.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    std::fs::rename(written, &patch).unwrap();
    repo.git(["reset", "--quiet", "--hard", "HEAD~1"]);
    coral_cli::run(argv(&repo, &["tag-create", "v1"])).await;
    coral_cli::run(argv(
        &repo,
        &["apply-patch", "--file", patch.to_str().unwrap()],
    ))
    .await;
    assert_ne!(repo.git(["rev-parse", "HEAD"]), base, "applied");

    coral_cli::run(argv(&repo, &["undo"])).await;

    assert_eq!(repo.git(["rev-parse", "HEAD"]), base);
    assert_eq!(repo.git(["tag", "--list", "v1"]), "v1");
}

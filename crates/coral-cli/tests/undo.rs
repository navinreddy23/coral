use std::ffi::OsString;

use coral_core::testutil::TestRepo;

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
    use std::os::unix::fs::PermissionsExt;
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    repo.git(["branch", "other"]);
    let hook = repo.path().join(".git/hooks/post-checkout");
    std::fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    coral_cli::run(argv(&repo, &["checkout", "other"])).await;
    assert_eq!(repo.git(["symbolic-ref", "--short", "HEAD"]), "other");

    coral_cli::run(argv(&repo, &["undo"])).await;

    assert_eq!(repo.git(["symbolic-ref", "--short", "HEAD"]), "main");
}

//! What the commands that keep `--` (checkout, reset, grep) are handed on a git before 2.43.1,
//! which left `--end-of-options` among their revisions and died, and those that hand what they
//! do not know on to the revision walk (cherry-pick, revert), which lost it there and read the
//! name after it as an option: Ubuntu 24.04 ships 2.43.0.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;

use coral_core::CoralError;
use coral_core::grep::{GrepPattern, GrepQuery};
use coral_core::ops::ResetMode;
use coral_core::process::GitRunner;
use coral_core::repo::RepoLocation;
use coral_core::testutil::TestRepo;
use coral_core::undo::Restore;

// The git on PATH, answering as 2.43.0 and failing as 2.43.0 does where one of those three is
// handed `--end-of-options` (RelNotes/2.43.1: "git $cmd --end-of-options --rev -- --path for
// some $cmd failed to interpret --rev as a rev"), and dropping it from a cherry-pick or revert
// as 2.43.0's parse-options.c does without PARSE_OPT_KEEP_DASHDASH.
const AS_2_43_0: &str = r#"#!/bin/sh
sub=""; skip=0; marker=0; version=0
for a in "$@"; do
  if [ $skip = 1 ]; then skip=0; continue; fi
  case "$a" in
    -C|-c) skip=1 ;;
    --version) version=1 ;;
    --end-of-options) marker=1 ;;
    -*) ;;
    *) [ -z "$sub" ] && sub="$a" ;;
  esac
done
if [ -z "$sub" ] && [ $version = 1 ]; then echo "git version 2.43.0"; exit 0; fi
case "$sub" in
  checkout|reset|grep)
    if [ $marker = 1 ]; then echo "fatal: only one reference expected, 2 given." >&2; exit 128; fi ;;
  cherry-pick|revert)
    for a in "$@"; do shift; [ "$a" = --end-of-options ] || set -- "$@" "$a"; done ;;
esac
exec git "$@"
"#;

async fn open_as_2_43_0(repo: &TestRepo) -> (tempfile::TempDir, GitRunner, RepoLocation) {
    let dir = tempfile::tempdir().unwrap();
    let git = dir.path().join("git-2.43.0");
    std::fs::write(&git, AS_2_43_0).unwrap();
    std::fs::set_permissions(&git, std::fs::Permissions::from_mode(0o755)).unwrap();
    // A test on another thread forking while this one held the script open to write it leaves
    // the child holding it until that child execs, and running the script meanwhile fails with
    // ETXTBSY ("text file busy"), which reads here as no git at all.
    let mut tries = 0;
    let runner = loop {
        match GitRunner::at(git.clone()).await {
            Ok(runner) => break runner,
            Err(err) if tries == 50 => panic!("{err:?}"),
            Err(_) => tries += 1,
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    };
    let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
    (dir, runner, loc)
}

fn two_branches() -> TestRepo {
    let repo = TestRepo::new().write("a.txt", "base\n").commit("base");
    repo.git(["branch", "topic"]);
    repo.write("a.txt", "main\n").commit("on main")
}

#[tokio::test]
async fn a_checkout_a_reset_and_a_new_branch_checked_out_go_through() {
    let repo = two_branches();
    let base = repo.git(["rev-parse", "topic"]).trim().to_owned();
    let (_dir, runner, loc) = open_as_2_43_0(&repo).await;

    loc.checkout(&runner, "topic").await.unwrap();
    assert_eq!(
        repo.git(["symbolic-ref", "HEAD"]).trim(),
        "refs/heads/topic"
    );

    loc.reset(&runner, "main", ResetMode::Hard).await.unwrap();
    assert_eq!(
        repo.git(["rev-parse", "topic"]).trim(),
        repo.git(["rev-parse", "main"]).trim()
    );

    loc.branch_create(&runner, "fresh", Some(&base), true)
        .await
        .unwrap();
    assert_eq!(
        repo.git(["symbolic-ref", "HEAD"]).trim(),
        "refs/heads/fresh"
    );
    assert_eq!(repo.git(["rev-parse", "HEAD"]).trim(), base);
}

#[tokio::test]
async fn a_search_goes_through() {
    let repo = two_branches();
    let (_dir, runner, loc) = open_as_2_43_0(&repo).await;
    let query = GrepQuery {
        pattern: "main".to_owned(),
        how: GrepPattern::Fixed,
        ignore_case: false,
        paths: Vec::new(),
    };

    let found = loc.grep(&runner, "HEAD", &query).await.unwrap();

    assert_eq!(found.matches.len(), 1);
}

#[tokio::test]
async fn an_undo_back_onto_another_branch_goes_through() {
    let repo = two_branches();
    let (_dir, runner, loc) = open_as_2_43_0(&repo).await;
    let before = loc.snapshot_refs(&runner).await.unwrap();
    repo.git(["checkout", "-q", "topic"]);
    let after = loc.snapshot_refs(&runner).await.unwrap();
    loc.journal_change("checkout topic", before, after, Restore::Worktree)
        .unwrap();

    loc.undo_step(&runner, true).await.unwrap();

    assert_eq!(repo.git(["symbolic-ref", "HEAD"]).trim(), "refs/heads/main");
}

#[tokio::test]
async fn a_cherry_pick_and_a_revert_go_through() {
    let repo = two_branches();
    repo.git(["checkout", "-q", "topic"]);
    let repo = repo.write("b.txt", "topic\n").commit("on topic");
    repo.git(["checkout", "-q", "main"]);
    let (_dir, runner, loc) = open_as_2_43_0(&repo).await;

    loc.cherry_pick(&runner, &["topic"], true, None)
        .await
        .unwrap();
    loc.revert(&runner, &["HEAD"], None).await.unwrap();

    assert_eq!(
        repo.git(["log", "--format=%s", "-2"]),
        "Revert \"on topic\"\non topic"
    );
}

/// The name after the marker went to the revision walk as an option there: a branch `--all`
/// picked every branch's commits onto this one.
#[tokio::test]
async fn a_cherry_pick_or_revert_of_a_name_spelled_like_an_option_is_refused() {
    let repo = two_branches();
    let head = repo.git(["rev-parse", "HEAD"]).trim().to_owned();
    let topic = repo.git(["rev-parse", "topic"]).trim().to_owned();
    repo.git(["update-ref", "refs/heads/--all", &topic]);
    repo.git(["update-ref", "refs/tags/--branches", &topic]);
    let (_dir, runner, loc) = open_as_2_43_0(&repo).await;

    let picked = loc.cherry_pick(&runner, &["--all"], true, None).await;
    let reverted = loc.revert(&runner, &["--branches"], None).await;

    for result in [picked, reverted] {
        assert!(
            matches!(result, Err(CoralError::Refused { .. })),
            "{result:?}"
        );
    }
    assert_eq!(repo.git(["rev-parse", "HEAD"]).trim(), head);
    assert!(!repo.path().join(".git/sequencer").exists());
}

/// Without `--end-of-options`, git reads a name starting with a dash as an option: `-f` moved
/// the branch the reset was on, wherever the name pointed.
#[tokio::test]
async fn a_name_spelled_like_an_option_is_refused_and_nothing_moves() {
    let repo = two_branches();
    let base = repo.git(["rev-parse", "topic"]).trim().to_owned();
    let main = repo.git(["rev-parse", "main"]).trim().to_owned();
    repo.git(["update-ref", "refs/heads/-f", &base]);
    let (_dir, runner, loc) = open_as_2_43_0(&repo).await;

    let checkout = loc.checkout(&runner, "-f").await;
    let reset = loc.reset(&runner, "-f", ResetMode::Hard).await;
    let created = loc.branch_create(&runner, "fresh", Some("-f"), true).await;

    for result in [checkout, reset, created] {
        assert!(
            matches!(result, Err(CoralError::Refused { .. })),
            "{result:?}"
        );
    }
    assert_eq!(repo.git(["symbolic-ref", "HEAD"]).trim(), "refs/heads/main");
    assert_eq!(repo.git(["rev-parse", "main"]).trim(), main);
    assert_eq!(repo.git(["branch", "--list", "fresh"]).trim(), "");
}

/// Going back onto a branch named like an option is refused, and what the step moved besides
/// HEAD stays where the step left it.
#[tokio::test]
async fn an_undo_back_onto_a_branch_spelled_like_an_option_is_refused_whole() {
    let repo = two_branches();
    let main = repo.git(["rev-parse", "main"]).trim().to_owned();
    repo.git(["update-ref", "refs/heads/-f", &main]);
    repo.git(["symbolic-ref", "HEAD", "refs/heads/-f"]);
    let (_dir, runner, loc) = open_as_2_43_0(&repo).await;
    let before = loc.snapshot_refs(&runner).await.unwrap();
    repo.git(["checkout", "-q", "main"]);
    repo.git(["update-ref", "refs/heads/topic", &main]);
    let after = loc.snapshot_refs(&runner).await.unwrap();
    loc.journal_change("checkout main", before, after, Restore::Worktree)
        .unwrap();

    let undone = loc.undo_step(&runner, true).await;

    assert!(
        matches!(undone, Err(CoralError::Refused { .. })),
        "{undone:?}"
    );
    assert_eq!(repo.git(["symbolic-ref", "HEAD"]).trim(), "refs/heads/main");
    assert_eq!(repo.git(["rev-parse", "topic"]).trim(), main);
}

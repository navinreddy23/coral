//! `coral push --force-with-lease` on a branch stands on what it read, as the window's does.

use std::ffi::OsString;
use std::path::Path;

use coral_core::testutil::{Teammate, TestRepo, with_origin};

fn argv(args: &[&str]) -> Vec<OsString> {
    std::iter::once("coral")
        .chain(args.iter().copied())
        .map(OsString::from)
        .collect()
}

fn at(origin: &Path, name: &str) -> String {
    let out = std::process::Command::new("git")
        .args(["--git-dir", origin.to_str().unwrap(), "rev-parse", name])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

/// `feature` pushed with an upstream, then amended.
fn amended_feature() -> (TestRepo, tempfile::TempDir, std::path::PathBuf) {
    let (repo, home, origin) = with_origin();
    repo.git(["checkout", "--quiet", "-b", "feature"]);
    let repo = repo.write("a.txt", "a\n").commit("a");
    repo.git(["push", "--quiet", "--set-upstream", "origin", "feature"]);
    std::fs::write(repo.path().join("a.txt"), "a, as reviewed\n").unwrap();
    repo.git(["commit", "--quiet", "--all", "--amend", "--no-edit"]);
    (repo, home, origin)
}

async fn force(repo: &TestRepo) -> serde_json::Value {
    push(repo, &["--force-with-lease", "origin", "feature"]).await
}

async fn push(repo: &TestRepo, args: &[&str]) -> serde_json::Value {
    let mut all = vec!["--json", "--repo", repo.path().to_str().unwrap(), "push"];
    all.extend_from_slice(args);
    coral_cli::run(argv(&all)).await.json
}

/// A teammate's own commit on `branch` at the remote, which `repo` has fetched.
fn teammates_branch(repo: &TestRepo, origin: &Path, branch: &str) -> String {
    let teammate = Teammate::of(origin);
    teammate.git(&["checkout", "--quiet", "-b", branch]);
    teammate.write("t.txt", "theirs\n");
    teammate.git(&["add", "t.txt"]);
    teammate.git(&["commit", "--quiet", "-m", "theirs"]);
    teammate.git(&["push", "--quiet", "origin", branch]);
    repo.git(["fetch", "--quiet", "origin"]);
    at(origin, branch)
}

#[tokio::test]
async fn an_amended_branch_is_forced_onto_the_remote() {
    let (repo, _home, origin) = amended_feature();

    force(&repo).await;

    assert_eq!(at(&origin, "feature"), repo.git(["rev-parse", "feature"]));
}

/// A teammate pushed on top and nothing here fetched it. The bare lease compared the remote
/// with nothing, and a `+` in the config lifted even that.
#[tokio::test]
async fn a_teammates_commit_never_fetched_here_is_not_forced_away() {
    let (repo, _home, origin) = amended_feature();
    let teammate = Teammate::of(&origin);
    teammate.git(&["checkout", "--quiet", "feature"]);
    teammate.write("t.txt", "theirs\n");
    teammate.git(&["add", "t.txt"]);
    teammate.git(&["commit", "--quiet", "-m", "theirs"]);
    teammate.git(&["push", "--quiet", "origin", "feature"]);
    let theirs = at(&origin, "feature");
    repo.git(["config", "remote.origin.push", "+refs/heads/*:refs/heads/*"]);

    force(&repo).await;

    assert_eq!(at(&origin, "feature"), theirs);
}

/// git's push of the branch goes to another name, and was turned away there. Forcing the
/// branch's own name replaced a teammate's branch the push never went near.
#[tokio::test]
async fn a_branch_git_pushes_elsewhere_is_not_forced_onto_its_own_name() {
    let (repo, _home, origin) = with_origin();
    let theirs = teammates_branch(&repo, &origin, "feature");
    repo.git([
        "config",
        "remote.origin.push",
        "refs/heads/*:refs/heads/alice/*",
    ]);
    repo.git(["checkout", "--quiet", "-b", "feature"]);
    let repo = repo.write("a.txt", "a\n").commit("a");
    repo.git(["push", "--quiet", "origin", "feature"]);
    std::fs::write(repo.path().join("a.txt"), "a, as reviewed\n").unwrap();
    repo.git(["commit", "--quiet", "--all", "--amend", "--no-edit"]);

    force(&repo).await;

    assert_eq!(at(&origin, "feature"), theirs);
}

#[tokio::test]
async fn a_branch_following_another_name_is_not_forced_onto_its_own() {
    let (repo, _home, origin) = with_origin();
    let theirs = teammates_branch(&repo, &origin, "topic");
    repo.git(["config", "push.default", "upstream"]);
    repo.git([
        "checkout",
        "--quiet",
        "-b",
        "topic",
        "--track",
        "origin/main",
    ]);
    let repo = repo.write("a.txt", "a\n").commit("a");

    push(&repo, &["--force-with-lease", "origin"]).await;

    assert_eq!(at(&origin, "topic"), theirs);
}

/// A `+` forces with no lease at all, over commits never fetched here.
#[tokio::test]
async fn a_plus_refspec_forces_nothing() {
    let (repo, _home, origin) = with_origin();
    let teammate = Teammate::of(&origin);
    teammate.write("t.txt", "theirs\n");
    teammate.git(&["add", "t.txt"]);
    teammate.git(&["commit", "--quiet", "-m", "theirs"]);
    teammate.git(&["push", "--quiet", "origin", "main"]);
    let theirs = at(&origin, "main");
    let repo = repo.write("a.txt", "a\n").commit("a");

    let said = push(&repo, &["origin", "+main"]).await;

    assert_eq!(at(&origin, "main"), theirs);
    assert_eq!(said["error"]["code"], "refused", "{said}");
}

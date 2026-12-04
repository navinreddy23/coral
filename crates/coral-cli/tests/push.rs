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
    coral_cli::run(argv(&[
        "--json",
        "--repo",
        repo.path().to_str().unwrap(),
        "push",
        "--force-with-lease",
        "origin",
        "feature",
    ]))
    .await
    .json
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

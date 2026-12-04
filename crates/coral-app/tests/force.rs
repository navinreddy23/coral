//! Forcing a branch from the window: only ever on a lease that was read and asked about.

use coral_app_lib as app;
use coral_core::lease::Replaces;
use coral_core::testutil::{TestRepo, with_origin};

use app::actions::Action;

fn at(origin: &std::path::Path, name: &str) -> String {
    let out = std::process::Command::new("git")
        .args(["--git-dir", origin.to_str().unwrap(), "rev-parse", name])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

/// `feature` pushed with an upstream, then its last commit made again.
fn amended_after_pushing() -> (TestRepo, tempfile::TempDir, std::path::PathBuf) {
    let (repo, home, origin) = with_origin();
    repo.git(["checkout", "--quiet", "-b", "feature"]);
    let repo = repo.write("b.txt", "b\n").commit("b");
    repo.git(["push", "--quiet", "--set-upstream", "origin", "feature"]);
    std::fs::write(repo.path().join("b.txt"), "b, as reviewed\n").unwrap();
    repo.git(["commit", "--quiet", "--all", "--amend", "--no-edit"]);
    (repo, home, origin)
}

#[tokio::test(flavor = "multi_thread")]
async fn the_window_forces_a_branch_only_on_a_lease_it_was_shown() {
    let (repo, _home, origin) = amended_after_pushing();
    let path = repo.path().display().to_string();
    let pushed = at(&origin, "refs/heads/feature");

    // The bare lease, which stands on whatever the remote-tracking ref is when it runs.
    let refused = app::actions::run_action(
        &path,
        Action::Push {
            remote: None,
            set_upstream: true,
            refspec: None,
            tags: false,
            force_with_lease: true,
            delete: false,
        },
    )
    .await
    .expect_err("a branch is not forced without a lease that was read");

    assert!(refused.message.contains("lease"), "{}", refused.message);
    assert_eq!(at(&origin, "refs/heads/feature"), pushed);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_planned_force_puts_the_branch_on_the_remote() {
    let (repo, _home, origin) = amended_after_pushing();
    let path = repo.path().display().to_string();

    let plan = app::remotes::force_plan(path.clone(), None, None)
        .await
        .unwrap()
        .expect("a plan for the branch checked out");
    assert_eq!(plan.replaces, Replaces::OwnOnly { commits: 1 });

    let done = app::actions::run_action(
        &path,
        Action::ForcePush {
            lease: plan.lease.clone(),
        },
    )
    .await
    .unwrap();

    assert_eq!(done.what, "force push feature");
    assert!(!done.conflicted, "{}", done.message);
    assert_eq!(at(&origin, "refs/heads/feature"), plan.lease.tip);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_force_the_remote_has_moved_under_is_rejected_not_failed() {
    let (repo, _home, origin) = amended_after_pushing();
    let path = repo.path().display().to_string();
    let pushed = at(&origin, "refs/heads/feature");
    let mut plan = app::remotes::force_plan(path.clone(), None, None)
        .await
        .unwrap()
        .unwrap();
    plan.lease.expect = Some(repo.git(["rev-parse", "main"]));

    let done = app::actions::run_action(&path, Action::ForcePush { lease: plan.lease })
        .await
        .unwrap();

    assert!(done.conflicted, "the push was refused: {}", done.message);
    assert!(done.message.contains("stale info"), "{}", done.message);
    assert_eq!(at(&origin, "refs/heads/feature"), pushed);
}

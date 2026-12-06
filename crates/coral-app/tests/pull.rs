//! Pulling from the window into the branch the pull was asked for, and no other.

use coral_app_lib as app;
use coral_core::testutil::{TestRepo, with_origin};

use app::actions::Action;

/// `main` one commit behind its remote one, so a pull into it moves it, with `feature` beside
/// it at the same commit and `main` checked out.
fn behind_with_a_branch_beside() -> (TestRepo, tempfile::TempDir, String, String) {
    let (repo, home, _origin) = with_origin();
    let repo = repo.write("f.txt", "two\n").commit("second");
    repo.git(["push", "--quiet", "origin", "main"]);
    let ahead = repo.git(["rev-parse", "HEAD"]).trim().to_owned();
    repo.git(["reset", "--quiet", "--hard", "HEAD~1"]);
    repo.git(["branch", "feature"]);
    let behind = repo.git(["rev-parse", "HEAD"]).trim().to_owned();
    (repo, home, behind, ahead)
}

fn pull_into(into: &str) -> Action {
    Action::Pull {
        remote: Some("origin".to_owned()),
        mode: app::actions::PullKind::Rebase,
        autostash: false,
        into: Some(into.to_owned()),
    }
}

/// The answer to a refused push of `feature`, run once `main` had been checked out in the
/// terminal: the window had not yet seen the checkout, and the pull rebased `main`.
#[tokio::test(flavor = "multi_thread")]
async fn a_pull_for_one_branch_with_another_checked_out_is_refused() {
    let (repo, _home, behind, _ahead) = behind_with_a_branch_beside();
    let path = repo.path().display().to_string();

    let refused = app::actions::run_action(&path, pull_into("feature"))
        .await
        .expect_err("main is checked out, not feature");

    assert!(refused.message.contains("feature"), "{}", refused.message);
    assert_eq!(repo.git(["rev-parse", "main"]).trim(), behind);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pull_for_the_branch_checked_out_runs() {
    let (repo, _home, _behind, ahead) = behind_with_a_branch_beside();
    let path = repo.path().display().to_string();

    app::actions::run_action(&path, pull_into("main"))
        .await
        .unwrap();

    assert_eq!(repo.git(["rev-parse", "main"]).trim(), ahead);
}

//! Pulling, merging and rebasing from the window into the branch asked for, and no other.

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

/// A branch deleted while it is checked out leaves HEAD naming it with nothing behind the name;
/// the refusal said `main is checked out now, not main`.
#[tokio::test(flavor = "multi_thread")]
async fn a_pull_for_a_branch_deleted_while_checked_out_says_it_has_gone() {
    let (repo, _home, _behind, _ahead) = behind_with_a_branch_beside();
    let path = repo.path().display().to_string();
    repo.git(["update-ref", "-d", "refs/heads/main"]);

    let refused = app::actions::run_action(&path, pull_into("main"))
        .await
        .expect_err("main has no commit to pull into");

    assert!(!refused.message.contains("not main"), "{}", refused.message);
    assert!(refused.message.contains("main"), "{}", refused.message);
}

/// A branch dropped onto `feature` asks first, and `main` was checked out in the terminal by the
/// answer: the merge or rebase it sent named no branch and moved `main`.
#[tokio::test(flavor = "multi_thread")]
async fn a_merge_or_rebase_for_one_branch_with_another_checked_out_is_refused() {
    for action in [
        Action::Merge {
            rev: "origin/main".to_owned(),
            mode: coral_core::ops::MergeMode::Auto,
            into: Some("feature".to_owned()),
        },
        Action::Rebase {
            onto: "origin/main".to_owned(),
            from: None,
            into: Some("feature".to_owned()),
        },
    ] {
        let (repo, _home, behind, _ahead) = behind_with_a_branch_beside();
        let path = repo.path().display().to_string();

        let refused = app::actions::run_action(&path, action)
            .await
            .expect_err("main is checked out, not feature");

        assert!(refused.message.contains("feature"), "{}", refused.message);
        assert_eq!(repo.git(["rev-parse", "main"]).trim(), behind);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_merge_for_the_branch_checked_out_runs() {
    let (repo, _home, _behind, ahead) = behind_with_a_branch_beside();
    let path = repo.path().display().to_string();

    app::actions::run_action(
        &path,
        Action::Merge {
            rev: "origin/main".to_owned(),
            mode: coral_core::ops::MergeMode::Auto,
            into: Some("main".to_owned()),
        },
    )
    .await
    .unwrap();

    assert_eq!(repo.git(["rev-parse", "main"]).trim(), ahead);
}

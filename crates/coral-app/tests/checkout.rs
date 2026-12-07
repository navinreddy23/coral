//! The window checks out by name, and git reads two names as somewhere else whatever stands
//! under them.

use coral_app_lib as app;
use coral_core::testutil::TestRepo;

/// `main` checked out after `other`, so `-` is `other` to git, and a branch named `name` on a
/// commit of its own.
fn a_branch_named(name: &str) -> TestRepo {
    let repo = TestRepo::new().write("a", "1\n").commit("one");
    repo.git(["branch", "other"]);
    let repo = repo.write("a", "2\n").commit("two");
    repo.git(["update-ref", &format!("refs/heads/{name}"), "HEAD~1"]);
    repo.git(["checkout", "-q", "other"]);
    repo.git(["checkout", "-q", "main"]);
    repo
}

/// `@` "checked out" left HEAD on `main`, and the reset to `origin/@` that follows a checkout in
/// the window moved `main`; `-` went to `other`.
#[tokio::test(flavor = "multi_thread")]
async fn a_branch_git_reads_as_somewhere_else_is_not_checked_out() {
    for name in ["@", "-"] {
        let repo = a_branch_named(name);

        let out = app::actions::run_action(
            &repo.path().display().to_string(),
            app::actions::Action::Checkout {
                rev: name.to_owned(),
            },
        )
        .await;

        assert!(out.is_err(), "{name}: {out:?}");
        assert_eq!(
            repo.git(["symbolic-ref", "--short", "HEAD"]),
            "main",
            "{name}"
        );
    }
}

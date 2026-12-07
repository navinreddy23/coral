//! What a push leaves for undo: nothing. Undo moves refs on this machine, and what a push
//! changed is on the remote; putting the remote-tracking ref back said "undid push" while the
//! remote kept every commit, and the graph showed them unpushed until the next fetch.

use coral_app_lib as app;
use coral_core::testutil::{TestRepo, with_origin};

use app::actions::Action;

fn at(origin: &std::path::Path, name: &str) -> String {
    let out = std::process::Command::new("git")
        .args(["--git-dir", origin.to_str().unwrap(), "rev-parse", name])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

fn push() -> Action {
    Action::Push {
        remote: None,
        set_upstream: false,
        refspec: None,
        tags: false,
        force_with_lease: false,
        delete: false,
    }
}

async fn undo_refused(repo: &TestRepo) -> String {
    app::actions::run_action(&repo.path().display().to_string(), Action::Undo)
        .await
        .expect_err("there is nothing here to undo")
        .message
}

#[tokio::test(flavor = "multi_thread")]
async fn a_push_is_not_offered_as_something_to_undo() {
    let (repo, _home, origin) = with_origin();
    let repo = repo.write("b.txt", "b\n").commit("b");
    let path = repo.path().display().to_string();

    app::actions::run_action(&path, push()).await.unwrap();

    let refused = undo_refused(&repo).await;
    assert!(refused.contains("nothing to undo"), "{refused}");
    assert_eq!(
        repo.git(["rev-parse", "refs/remotes/origin/main"]),
        at(&origin, "refs/heads/main"),
        "the remote-tracking ref says what the remote has"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_forced_branch_is_not_offered_as_something_to_undo() {
    let (repo, _home, origin) = with_origin();
    repo.git(["checkout", "--quiet", "-b", "feature"]);
    let repo = repo.write("b.txt", "b\n").commit("b");
    repo.git(["push", "--quiet", "--set-upstream", "origin", "feature"]);
    std::fs::write(repo.path().join("b.txt"), "b, as reviewed\n").unwrap();
    repo.git(["commit", "--quiet", "--all", "--amend", "--no-edit"]);
    let path = repo.path().display().to_string();
    let plan = app::remotes::force_plan(path.clone(), None, None)
        .await
        .unwrap()
        .expect("a plan for the branch checked out");

    app::actions::run_action(&path, Action::ForcePush { lease: plan.lease })
        .await
        .unwrap();

    let refused = undo_refused(&repo).await;
    assert!(refused.contains("nothing to undo"), "{refused}");
    assert_eq!(
        repo.git(["rev-parse", "refs/remotes/origin/feature"]),
        at(&origin, "refs/heads/feature"),
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn undo_after_a_push_takes_back_the_step_before_it() {
    let (repo, _home, origin) = with_origin();
    let path = repo.path().display().to_string();
    let first = repo.git(["rev-parse", "main"]);
    app::actions::run_action(
        &path,
        Action::BranchCreate {
            name: "later".to_owned(),
            at: None,
            checkout: false,
        },
    )
    .await
    .unwrap();
    let repo = repo.write("b.txt", "b\n").commit("b");
    app::actions::run_action(&path, push()).await.unwrap();

    let done = app::actions::run_action(&path, Action::Undo).await.unwrap();

    assert_eq!(done.what, "undid create branch later");
    assert_eq!(repo.git(["branch", "--list", "later"]), "");
    assert_ne!(
        repo.git(["rev-parse", "main"]),
        first,
        "main keeps what was pushed"
    );
    assert_eq!(
        at(&origin, "refs/heads/main"),
        repo.git(["rev-parse", "main"])
    );
}

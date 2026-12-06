//! A rebase started from the window moves the branch that is checked out, and nothing else.
//!
//! The menu's, the palette's and drag-and-drop's rebase, and moving the commits above one,
//! passed `--update-refs`, so a branch on the same commit as the one being rebased — the copy
//! kept to compare against — was rebased along with it, and so was any branch on a commit inside
//! the range. git in a terminal leaves both where they are.

use coral_app_lib as app;
use coral_core::process::GitRunner;
use coral_core::repo::RepoLocation;
use coral_core::testutil::TestRepo;

/// `A` with two commits, `A-stacked` on the first of them, `A-rebase` made from `A` and checked
/// out, and `main` one commit past where `A` forked.
fn copied_branch() -> TestRepo {
    let r = TestRepo::new().write("base.txt", "base\n").commit("base");
    // The engine's runner reads the developer's own config, where either may be set. A flag on
    // the command line still beats the first, so a rebase that passes one is caught either way;
    // the apply backend ignores `rebase.updateRefs` altogether.
    r.git(["config", "rebase.updateRefs", "false"]);
    r.git(["config", "rebase.backend", "merge"]);
    r.git(["checkout", "-q", "-b", "A"]);
    let r = r.write("a.txt", "one\n").commit("a1");
    r.git(["branch", "A-stacked"]);
    let r = r.write("a.txt", "one\ntwo\n").commit("a2");
    r.git(["branch", "A-rebase"]);
    r.git(["checkout", "-q", "main"]);
    let r = r.write("main.txt", "main\n").commit("m1");
    r.git(["checkout", "-q", "A-rebase"]);
    r
}

fn at(repo: &TestRepo, branch: &str) -> String {
    repo.git(["rev-parse", &format!("refs/heads/{branch}")])
}

async fn rebase(repo: &TestRepo, onto: &str, from: Option<String>) -> app::actions::ActionOutcome {
    app::actions::run_action(
        &repo.path().display().to_string(),
        app::actions::Action::Rebase {
            onto: onto.to_owned(),
            from,
            into: None,
        },
    )
    .await
    .expect("the rebase runs")
}

async fn undo(repo: &TestRepo, backwards: bool) -> String {
    let runner = GitRunner::discover().await.unwrap();
    let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
    loc.undo_step(&runner, backwards)
        .await
        .expect("undo applies")
}

fn assert_only_the_copy_moved(repo: &TestRepo, a: &str, stacked: &str) {
    assert_eq!(at(repo, "A"), a, "A was rebased along with A-rebase");
    assert_eq!(
        at(repo, "A-stacked"),
        stacked,
        "A-stacked was rebased along with A-rebase"
    );
    assert_eq!(repo.git(["rev-parse", "A-rebase~2"]), at(repo, "main"));
    assert_eq!(repo.git(["symbolic-ref", "--short", "HEAD"]), "A-rebase");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rebase_moves_only_the_checked_out_branch() {
    let repo = copied_branch();
    let (a, stacked) = (at(&repo, "A"), at(&repo, "A-stacked"));

    let out = rebase(&repo, "main", None).await;

    assert!(!out.stopped, "{out:?}");
    assert_only_the_copy_moved(&repo, &a, &stacked);
}

#[tokio::test(flavor = "multi_thread")]
async fn moving_the_commits_above_one_moves_only_the_checked_out_branch() {
    let repo = copied_branch();
    let (a, stacked) = (at(&repo, "A"), at(&repo, "A-stacked"));
    let base = repo.git(["merge-base", "A", "main"]);

    let out = rebase(&repo, "main", Some(base)).await;

    assert!(!out.stopped, "{out:?}");
    assert_only_the_copy_moved(&repo, &a, &stacked);
}

/// git moves the branches `--update-refs` names only when the rebase finishes, so the Continue
/// that ends a stopped rebase is where they would have moved.
#[tokio::test(flavor = "multi_thread")]
async fn a_rebase_finished_after_a_conflict_moves_only_the_checked_out_branch() {
    let repo = copied_branch();
    repo.git(["checkout", "-q", "main"]);
    let repo = repo
        .write("a.txt", "theirs\n")
        .commit("main writes a.txt too");
    repo.git(["checkout", "-q", "A-rebase"]);
    let (a, stacked, copy) = (
        at(&repo, "A"),
        at(&repo, "A-stacked"),
        at(&repo, "A-rebase"),
    );

    let out = rebase(&repo, "main", None).await;
    assert!(out.stopped && out.conflicted, "{out:?}");

    let repo = repo.write("a.txt", "one\n");
    repo.git(["add", "a.txt"]);
    app::conflicts::operation_step(
        repo.path().display().to_string(),
        "continue".to_owned(),
        None,
    )
    .await
    .expect("the rebase finishes");

    assert!(
        !repo.path().join(".git/rebase-merge").exists(),
        "the rebase is still going"
    );
    assert_only_the_copy_moved(&repo, &a, &stacked);

    // The stop and the Continue are one step to undo, and it leaves A alone too.
    undo(&repo, true).await;
    assert_eq!(at(&repo, "A-rebase"), copy);
    assert_eq!(at(&repo, "A"), a);
    assert_eq!(at(&repo, "A-stacked"), stacked);
    assert_eq!(repo.git(["symbolic-ref", "--short", "HEAD"]), "A-rebase");
}

#[tokio::test(flavor = "multi_thread")]
async fn undoing_and_redoing_a_rebase_leaves_the_copy_alone() {
    let repo = copied_branch();
    let (a, stacked, copy) = (
        at(&repo, "A"),
        at(&repo, "A-stacked"),
        at(&repo, "A-rebase"),
    );
    rebase(&repo, "main", None).await;
    let rebased = at(&repo, "A-rebase");

    assert_eq!(undo(&repo, true).await, "undid rebase onto main");
    assert_eq!(at(&repo, "A-rebase"), copy);
    assert_eq!(at(&repo, "A"), a);

    undo(&repo, false).await;
    assert_eq!(at(&repo, "A-rebase"), rebased);
    assert_only_the_copy_moved(&repo, &a, &stacked);
}

/// Carrying a stack along is what `rebase.updateRefs` asks git for, and a rebase from the window
/// honours it as one in the terminal does — and undoes all of it in one step.
#[tokio::test(flavor = "multi_thread")]
async fn a_rebase_in_a_repository_that_asks_for_stacks_to_move_moves_them() {
    let repo = copied_branch();
    repo.git(["config", "rebase.updateRefs", "true"]);
    let (a, stacked) = (at(&repo, "A"), at(&repo, "A-stacked"));

    rebase(&repo, "main", None).await;

    assert_eq!(at(&repo, "A"), at(&repo, "A-rebase"));
    assert_eq!(
        at(&repo, "A-stacked"),
        repo.git(["rev-parse", "A-rebase~1"])
    );
    assert_eq!(repo.git(["rev-parse", "A-rebase~2"]), at(&repo, "main"));

    undo(&repo, true).await;
    assert_eq!(at(&repo, "A"), a);
    assert_eq!(at(&repo, "A-stacked"), stacked);
    assert_eq!(at(&repo, "A-rebase"), a);
}

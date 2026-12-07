//! Finishing a conflicted operation, which is where the commit for a merge or a rebase
//! actually lands.
//!
//! The window runs it through `operation_step`, not through `repo_action`, so it needs its own
//! ref snapshot: without one a conflicted merge left nothing in the journal, and the next Undo
//! stepped past it to an older entry whose refs had moved.

use coral_app_lib as app;
use coral_core::process::GitRunner;
use coral_core::repo::RepoLocation;
use coral_core::testutil::TestRepo;
use coral_core::undo::Journal;

/// Two branches that change the same line, merged so that the merge stops.
fn stopped_merge() -> TestRepo {
    let r = TestRepo::new().write("f.txt", "one\ntwo\n").commit("base");
    r.git(["checkout", "-q", "-b", "side"]);
    let r = r.write("f.txt", "one\nSIDE\n").commit("side");
    r.git(["checkout", "-q", "main"]);
    let r = r.write("f.txt", "one\nMAIN\n").commit("main");
    r.command(["merge", "side"]).output().expect("spawn git");
    r
}

#[tokio::test(flavor = "multi_thread")]
async fn finishing_a_merge_is_recorded_and_can_be_undone() {
    let repo = stopped_merge();
    let path = repo.path().display().to_string();
    let before = repo.git(["rev-parse", "main"]);

    repo.git(["checkout", "--ours", "f.txt"]);
    repo.git(["add", "f.txt"]);
    app::conflicts::operation_step(path.clone(), "continue".to_owned(), None)
        .await
        .expect("the merge finishes");

    let merged = repo.git(["rev-parse", "main"]);
    assert_ne!(merged, before, "the merge moved the branch");

    let runner = GitRunner::discover().await.unwrap();
    let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
    let journal = Journal::load(&loc);
    let last = journal.entries.last().expect("an entry for the step");
    assert_eq!(last.label, "finish the merge");

    let said = loc.undo_step(&runner, true).await.expect("undo applies");
    assert_eq!(said, "undid finish the merge");
    assert_eq!(repo.git(["rev-parse", "main"]), before);
}

#[tokio::test(flavor = "multi_thread")]
async fn aborting_records_nothing_when_it_moved_nothing() {
    let repo = stopped_merge();
    let path = repo.path().display().to_string();

    app::conflicts::operation_step(path, "abort".to_owned(), None)
        .await
        .expect("the merge aborts");

    let runner = GitRunner::discover().await.unwrap();
    let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
    // An abort puts every ref back where it was, and the journal only records what moved.
    let entries = Journal::load(&loc).entries;
    assert!(entries.is_empty(), "{entries:?}");
}

/// Labels carry a short object id, whatever the window sent.
///
/// Four of them did not: revert, cherry-pick, merge and checkout interpolated the revision
/// straight in, so a failure reported "revert 1f98d424e506cf1dcce211f7b42e967ab48bb485 stopped
/// on conflicts" while every other surface in the window showed eight characters.
#[tokio::test(flavor = "multi_thread")]
async fn a_label_never_carries_a_full_object_id() {
    let repo = TestRepo::new().write("f.txt", "one\n").commit("base");
    let repo = repo.write("f.txt", "two\n").commit("second");
    let path = repo.path().display().to_string();
    let full = repo.git(["rev-parse", "HEAD"]);
    assert_eq!(full.len(), 40);

    app::actions::run_action(
        &path,
        app::actions::Action::Revert {
            revs: vec![full.clone()],
            mainline: None,
        },
    )
    .await
    .expect("the revert applies");

    let runner = GitRunner::discover().await.unwrap();
    let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
    let last = Journal::load(&loc).entries.pop().expect("an entry");
    assert_eq!(last.label, format!("revert {}", &full[..8]));
}

/// Renaming a branch, which the engine and the CLI have always been able to do and the window
/// could not: the action did not exist, so the branch menu had no item to put it behind.
#[tokio::test(flavor = "multi_thread")]
async fn a_branch_can_be_renamed_from_the_window() {
    let repo = TestRepo::new().write("f.txt", "one\n").commit("base");
    repo.git(["branch", "feature"]);
    let path = repo.path().display().to_string();

    app::actions::run_action(
        &path,
        app::actions::Action::BranchRename {
            from: "feature".to_owned(),
            to: "feature/renamed".to_owned(),
        },
    )
    .await
    .expect("the rename applies");

    let branches = repo.git(["branch", "--format=%(refname:short)"]);
    assert!(branches.contains("feature/renamed"), "{branches}");
    assert!(!branches.contains("\nfeature\n"), "{branches}");

    let runner = GitRunner::discover().await.unwrap();
    let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
    let last = Journal::load(&loc).entries.pop().expect("an entry");
    assert_eq!(last.label, "rename feature to feature/renamed");
}

/// The activity log is what somebody reads afterwards to find out what happened.
///
/// A merge that stopped on conflicts, and a push the remote rejected, both come back as an
/// outcome rather than an error — and both were logged as "finished", so the record of a
/// rejected force push read exactly like the record of one that went through.
#[tokio::test(flavor = "multi_thread")]
async fn a_merge_that_stopped_is_not_logged_as_finished() {
    let repo = stopped_merge();
    let path = repo.path().display().to_string();
    // `stopped_merge` conflicts through plain git; do it again through the window so the log
    // has an entry for it.
    app::conflicts::operation_step(path.clone(), "abort".to_owned(), None)
        .await
        .expect("the merge aborts");
    let outcome = app::actions::run_action(
        &path,
        app::actions::Action::Merge {
            rev: "side".to_owned(),
            mode: coral_core::ops::MergeMode::NoFf,
            into: None,
        },
    )
    .await
    .expect("the merge runs");
    assert!(outcome.conflicted, "the fixture is built to conflict");

    let said: Vec<String> = app::activity::entries(Some(&path))
        .into_iter()
        .map(|e| e.message)
        .collect();
    let ended: Vec<&String> = said.iter().filter(|m| m.contains("merge side")).collect();
    assert!(
        ended.iter().any(|m| m.contains("did not complete")),
        "the log says what happened: {said:?}"
    );
    assert!(
        !ended.iter().any(|m| m.contains("finished")),
        "and does not also say it finished: {said:?}"
    );
}

/// A failure carries the name of the operation it belongs to.
///
/// Without it the window had nothing to title a red toast with but "Something went wrong",
/// which says only what the colour already said, and left git's own account of the failure to
/// do the whole job underneath it.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_action_says_which_operation_failed() {
    let repo = TestRepo::new().write("a.txt", "one\n").commit("first");
    let path = repo.path().display().to_string();

    let failed = app::actions::run_action(
        &path,
        app::actions::Action::TagCreate {
            name: "a release".to_owned(),
            at: None,
            message: None,
        },
    )
    .await
    .expect_err("git refuses a tag name with a space in it");

    assert_eq!(failed.what.as_deref(), Some("tag a release"));
    assert!(
        failed.message.contains("not a valid tag name"),
        "and still says why: {}",
        failed.message
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cleanup_that_stops_partway_can_still_be_undone() {
    // The branch checked out in another working tree is one git will not delete, so the bulk
    // delete fails after taking the ones before it.
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    for b in ["first", "second", "busy", "last"] {
        repo.git(["branch", b]);
    }
    let elsewhere = tempfile::tempdir().unwrap();
    let wt = elsewhere.path().join("wt");
    repo.git(["worktree", "add", "--quiet", wt.to_str().unwrap(), "busy"]);
    let path = repo.path().display().to_string();
    let doomed = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();

    let out = app::actions::run_action(
        &path,
        app::actions::Action::BranchDeleteMany {
            merged: doomed(&["first", "second", "busy", "last"]),
            unmerged: Vec::new(),
        },
    )
    .await;
    assert!(
        out.is_err(),
        "the branch in the other working tree stops it"
    );
    let left = repo.git(["branch", "--format=%(refname:short)"]);
    assert!(
        !left.contains("first") && !left.contains("second"),
        "{left}"
    );

    let runner = GitRunner::discover().await.unwrap();
    let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
    let last = Journal::load(&loc)
        .entries
        .pop()
        .expect("what it did delete is journaled");
    assert_eq!(last.label, "delete 4 branches");

    app::actions::run_action(&path, app::actions::Action::Undo)
        .await
        .unwrap();
    let back = repo.git(["branch", "--format=%(refname:short)"]);
    for b in ["first", "second", "busy", "last"] {
        assert!(back.lines().any(|l| l == b), "{b} is back: {back}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn undoing_a_working_tree_leaves_its_branch_while_the_tree_has_it_checked_out() {
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    let elsewhere = tempfile::tempdir().unwrap();
    let tree = elsewhere.path().join("spike").display().to_string();
    let path = repo.path().display().to_string();
    let branch = [
        "for-each-ref",
        "--format=%(refname:short)",
        "refs/heads/spike",
    ];

    app::actions::run_action(
        &path,
        app::actions::Action::WorktreeAdd {
            path: tree.clone(),
            rev: "HEAD".to_owned(),
            branch: Some("spike".to_owned()),
        },
    )
    .await
    .unwrap();

    let refused = app::actions::run_action(&path, app::actions::Action::Undo)
        .await
        .unwrap_err();
    assert!(
        refused.message.contains("checked out"),
        "says why: {}",
        refused.message
    );
    assert_eq!(repo.git(branch), "spike", "the branch stays");

    app::actions::run_action(
        &path,
        app::actions::Action::WorktreeRemove {
            path: tree,
            force: false,
        },
    )
    .await
    .unwrap();
    app::actions::run_action(&path, app::actions::Action::Undo)
        .await
        .unwrap();
    assert_eq!(
        repo.git(branch),
        "",
        "with the tree gone, undo takes the branch"
    );
}

/// The stash list is the reflog of `refs/stash`, and Undo put that ref back where it was
/// before the stash: nowhere. `update-ref -d` took the whole list with it, and the work stashed
/// a moment ago was left to `git fsck`.
#[tokio::test(flavor = "multi_thread")]
async fn undo_after_a_stash_keeps_the_stash() {
    let repo = TestRepo::new().write("f.txt", "one\n").commit("base");
    std::fs::write(repo.path().join("f.txt"), "being written\n").unwrap();
    std::fs::write(repo.path().join("new.txt"), "not yet added\n").unwrap();
    let path = repo.path().display().to_string();

    app::actions::run_action(
        &path,
        app::actions::Action::StashPush {
            message: None,
            paths: None,
            staged: false,
        },
    )
    .await
    .expect("the stash applies");
    let runner = GitRunner::discover().await.unwrap();
    let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
    assert!(
        Journal::load(&loc).entries.is_empty(),
        "a stash is popped to take it back, not offered to Undo"
    );
    let _ = app::actions::run_action(&path, app::actions::Action::Undo).await;

    let list = repo.git(["stash", "list"]);
    assert_eq!(list.lines().count(), 1, "{list}");
}

/// A continue can commit and then fail: a cherry-pick's commits the resolved pick, then stops on
/// a merge picked with no mainline. The branch had moved, and the window journaled nothing, so
/// Undo stepped past the commit to an older entry and was refused as moved since.
#[tokio::test(flavor = "multi_thread")]
async fn a_continue_that_commits_and_then_fails_is_recorded() {
    let r = TestRepo::new().write("f.txt", "base\n").commit("base");
    r.git(["checkout", "-q", "-b", "side"]);
    let r = r.write("f.txt", "side\n").commit("B");
    r.git(["checkout", "-q", "-b", "m", "main"]);
    let r = r.write("m.txt", "m\n").commit("m");
    r.git(["checkout", "-q", "side"]);
    r.git(["merge", "-q", "--no-ff", "m", "-m", "M"]);
    r.git(["checkout", "-q", "main"]);
    let r = r.write("f.txt", "main\n").commit("mainf");
    r.command(["cherry-pick", "side~1", "side"])
        .output()
        .expect("spawn git");
    let r = r.write("f.txt", "resolved\n");
    r.git(["add", "f.txt"]);
    let before = r.git(["rev-parse", "main"]);
    let path = r.path().display().to_string();

    let stepped = app::conflicts::operation_step(path, "continue".to_owned(), None).await;

    assert!(stepped.is_err(), "it stops on the merge");
    assert_ne!(
        r.git(["rev-parse", "main"]),
        before,
        "the pick was committed"
    );
    let runner = GitRunner::discover().await.unwrap();
    let loc = RepoLocation::discover(&runner, r.path()).await.unwrap();
    let journal = Journal::load(&loc);
    let last = journal.entries.last().expect("an entry for the step");
    assert_eq!(
        last.before.refs.get("refs/heads/main"),
        Some(&before),
        "{}",
        last.label
    );
}

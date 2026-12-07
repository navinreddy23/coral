use coral_core::ops::{CommitOpts, ResetMode};
use coral_core::process::GitRunner;
use coral_core::repo::{OpState, RepoLocation};
use coral_core::testutil::TestRepo;
use coral_core::undo::{Journal, JournalEntry, RefSnapshot, Restore};

async fn open(repo: &TestRepo) -> (GitRunner, RepoLocation) {
    let runner = GitRunner::discover().await.unwrap();
    let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
    (runner, loc)
}

fn entry(label: &str, before: RefSnapshot, after: RefSnapshot) -> JournalEntry {
    JournalEntry {
        label: label.to_owned(),
        before,
        after,
        at: 0,
        restore: Restore::Worktree,
        redo: Restore::Worktree,
        left_open: false,
    }
}

#[tokio::test]
async fn a_snapshot_captures_every_ref_and_where_head_points() {
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    repo.git(["branch", "feature"]);
    repo.git(["tag", "v1"]);
    let (runner, loc) = open(&repo).await;

    let snap = loc.snapshot_refs(&runner).await.unwrap();
    assert!(snap.refs.contains_key("refs/heads/main"));
    assert!(snap.refs.contains_key("refs/heads/feature"));
    assert!(snap.refs.contains_key("refs/tags/v1"));
    assert_eq!(snap.head_branch.as_deref(), Some("main"));
    assert_eq!(
        snap.head_oid.as_deref(),
        Some(repo.git(["rev-parse", "HEAD"]).as_str())
    );
}

#[tokio::test]
async fn a_snapshot_diff_names_only_what_moved() {
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    let (runner, loc) = open(&repo).await;
    let before = loc.snapshot_refs(&runner).await.unwrap();

    repo.git(["branch", "added"]);
    let _moved = repo.write("a.txt", "2\n").commit("moved main");
    let after = loc.snapshot_refs(&runner).await.unwrap();

    let changed: Vec<String> = before.diff(&after).into_iter().map(|(n, _, _)| n).collect();
    assert!(
        changed.contains(&"refs/heads/main".to_owned()),
        "main moved"
    );
    assert!(
        changed.contains(&"refs/heads/added".to_owned()),
        "a new ref counts as a change"
    );
    assert_eq!(changed.len(), 2);
}

/// Undoing a commit puts the branch back and leaves the tree as it was.
#[tokio::test]
async fn undoes_a_commit_by_restoring_refs() {
    let repo = TestRepo::new().write("a.txt", "one\n").commit("first");
    let (runner, loc) = open(&repo).await;
    let before = loc.snapshot_refs(&runner).await.unwrap();

    let repo = repo.write("a.txt", "two\n");
    loc.stage(&runner, &["a.txt"]).await.unwrap();
    loc.commit(
        &runner,
        &CommitOpts {
            message: "second".into(),
            ..CommitOpts::default()
        },
    )
    .await
    .unwrap();
    let after = loc.snapshot_refs(&runner).await.unwrap();
    assert_eq!(repo.git(["rev-list", "--count", "HEAD"]), "2");

    loc.restore_refs(&runner, &before, &after, Restore::Worktree, "undo")
        .await
        .unwrap();
    assert_eq!(repo.git(["rev-list", "--count", "HEAD"]), "1");
    assert_eq!(repo.git(["rev-parse", "HEAD"]), before.head_oid.unwrap());
}

#[tokio::test]
async fn undoes_a_branch_deletion_by_recreating_the_ref() {
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    repo.git(["branch", "doomed"]);
    let (runner, loc) = open(&repo).await;
    let before = loc.snapshot_refs(&runner).await.unwrap();

    loc.branch_delete(&runner, "doomed", true).await.unwrap();
    let output = repo.git(["branch", "--list", "doomed"]);
    assert!(output.is_empty(), "{output:?}");
    let after = loc.snapshot_refs(&runner).await.unwrap();

    loc.restore_refs(&runner, &before, &after, Restore::Worktree, "undo")
        .await
        .unwrap();
    assert!(
        repo.git(["branch", "--list", "doomed"]).contains("doomed"),
        "the branch is back"
    );
}

#[tokio::test]
async fn undoes_a_hard_reset() {
    let repo = TestRepo::new().write("a.txt", "one\n").commit("first");
    let repo = repo.write("a.txt", "two\n").commit("second");
    let (runner, loc) = open(&repo).await;
    let before = loc.snapshot_refs(&runner).await.unwrap();

    loc.reset(&runner, "HEAD~1", ResetMode::Hard).await.unwrap();
    assert_eq!(repo.git(["rev-list", "--count", "HEAD"]), "1");
    let after = loc.snapshot_refs(&runner).await.unwrap();

    loc.restore_refs(&runner, &before, &after, Restore::Worktree, "undo")
        .await
        .unwrap();
    assert_eq!(repo.git(["rev-list", "--count", "HEAD"]), "2");
    assert_eq!(
        std::fs::read_to_string(repo.path().join("a.txt")).unwrap(),
        "two\n"
    );
}

/// Moving refs underneath uncommitted work silently changes what that work means, so undo
/// refuses rather than doing it.
#[tokio::test]
async fn refuses_to_undo_when_the_worktree_is_dirty() {
    let repo = TestRepo::new().write("a.txt", "one\n").commit("first");
    let (runner, loc) = open(&repo).await;
    let before = loc.snapshot_refs(&runner).await.unwrap();
    let repo = repo.write("a.txt", "two\n").commit("second");
    let after = loc.snapshot_refs(&runner).await.unwrap();

    std::fs::write(repo.path().join("a.txt"), "uncommitted work\n").unwrap();
    let err = loc
        .restore_refs(&runner, &before, &after, Restore::Worktree, "undo")
        .await
        .unwrap_err();

    assert_eq!(err.code(), "refused");
    assert_eq!(
        repo.git(["rev-list", "--count", "HEAD"]),
        "2",
        "nothing was moved"
    );
}

#[test]
fn the_journal_tracks_what_can_be_undone_and_redone() {
    let mut j = Journal::default();
    assert!(j.undoable().is_none());
    assert!(j.redoable().is_none());

    j.record(entry(
        "first",
        RefSnapshot::default(),
        RefSnapshot::default(),
    ));
    j.record(entry(
        "second",
        RefSnapshot::default(),
        RefSnapshot::default(),
    ));

    assert_eq!(j.undoable().unwrap().label, "second");
    j.undone += 1;
    assert_eq!(j.undoable().unwrap().label, "first");
    assert_eq!(j.redoable().unwrap().label, "second");

    j.undone += 1;
    assert!(j.undoable().is_none(), "nothing left to undo");
    assert_eq!(j.redoable().unwrap().label, "first");
}

/// Doing something new after an undo abandons the redo stack, as every editor does.
#[test]
fn recording_after_an_undo_discards_the_redo_stack() {
    let mut j = Journal::default();
    j.record(entry("a", RefSnapshot::default(), RefSnapshot::default()));
    j.record(entry("b", RefSnapshot::default(), RefSnapshot::default()));
    j.undone = 1;

    j.record(entry("c", RefSnapshot::default(), RefSnapshot::default()));

    assert_eq!(j.undone, 0);
    assert_eq!(j.entries.len(), 2);
    assert_eq!(j.entries[1].label, "c", "b was abandoned");
    assert!(j.redoable().is_none());
}

#[test]
fn the_journal_is_bounded() {
    let mut j = Journal::default();
    for i in 0..60 {
        j.record(entry(
            &format!("op {i}"),
            RefSnapshot::default(),
            RefSnapshot::default(),
        ));
    }
    assert_eq!(j.entries.len(), 50);
    assert_eq!(
        j.entries[0].label, "op 10",
        "the oldest entries were dropped"
    );
}

#[tokio::test]
async fn the_journal_round_trips_through_the_git_dir() {
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    let (runner, loc) = open(&repo).await;

    let mut j = Journal::default();
    let snap = loc.snapshot_refs(&runner).await.unwrap();
    j.record(entry("commit", snap.clone(), snap));
    j.save(&loc).unwrap();

    let loaded = Journal::load(&loc);
    assert_eq!(loaded.entries.len(), 1);
    assert_eq!(loaded.entries[0].label, "commit");
    // It lives in the git dir, so it is never committed.
    assert!(Journal::path(&loc).starts_with(&loc.git_dir));
}

/// A corrupt undo stack must never stop a repository from opening.
#[tokio::test]
async fn a_corrupt_journal_loads_as_empty() {
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    let (_, loc) = open(&repo).await;

    let path = Journal::path(&loc);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, b"{ not json at all").unwrap();

    let entries = Journal::load(&loc).entries;
    assert!(entries.is_empty(), "{entries:?}");
}

/// A ref that moved outside Coral makes the step unsafe, and saying so is the whole point.
///
/// `update-ref` catches this too, and refuses with "cannot lock ref 'refs/heads/main': is at
/// <sha> but expected <sha>" — which is git explaining itself to somebody who pressed Undo.
#[tokio::test]
async fn undo_refuses_plainly_once_a_ref_has_moved_underneath_it() {
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    let (runner, loc) = open(&repo).await;

    let before = loc.snapshot_refs(&runner).await.unwrap();
    let repo = repo.write("a.txt", "2\n").commit("second");
    let after = loc.snapshot_refs(&runner).await.unwrap();
    let mut journal = Journal::load(&loc);
    journal.record(entry("second commit", before, after));
    journal.save(&loc).unwrap();

    // Somebody commits in a terminal beside the window.
    let repo = repo.write("a.txt", "3\n").commit("third");

    let refused = loc.undo_step(&runner, true).await.unwrap_err();
    let said = refused.to_string();
    assert!(said.contains("refs/heads/main"), "names the ref: {said}");
    assert!(said.contains("moved since"), "says what happened: {said}");
    assert!(!said.contains("cannot lock"), "not git's words: {said}");
    // And nothing was touched on the way to refusing.
    assert_eq!(
        repo.git(["rev-parse", "HEAD"]),
        repo.git(["rev-parse", "main"])
    );
    assert_eq!(repo.git(["log", "--oneline", "-1", "--format=%s"]), "third");
}

/// The one action people most want back used to be the one that could never be taken back.
///
/// A soft or a mixed reset leaves the worktree dirty by construction, and undo refused on a
/// dirty worktree, so undoing a reset was refused every single time.
#[tokio::test]
async fn undoes_a_soft_reset_even_though_it_leaves_the_worktree_dirty() {
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    let repo = repo.write("a.txt", "2\n").commit("second");
    let (runner, loc) = open(&repo).await;
    let at_second = repo.git(["rev-parse", "HEAD"]);

    let before = loc.snapshot_refs(&runner).await.unwrap();
    loc.reset(&runner, "HEAD~1", ResetMode::Soft).await.unwrap();
    let after = loc.snapshot_refs(&runner).await.unwrap();
    let mut journal = Journal::load(&loc);
    journal.record(entry("reset to HEAD~1", before, after));
    journal.save(&loc).unwrap();

    // The reset left its own output staged, which is what the refusal used to catch.
    assert!(!loc.status(&runner).await.unwrap().is_clean());

    let said = loc.undo_step(&runner, true).await.expect("undo applies");
    assert_eq!(said, "undid reset to HEAD~1");
    assert_eq!(repo.git(["rev-parse", "HEAD"]), at_second);
    assert_eq!(
        std::fs::read_to_string(repo.path().join("a.txt")).unwrap(),
        "2\n"
    );
}

/// A redo that the same guard stops says so in its own words.
#[tokio::test]
async fn a_redo_the_worktree_blocks_is_refused_as_a_redo() {
    // The guard lives in `restore_refs`, which serves both directions and labelled every
    // refusal "undo". Pressing Redo and being told "cannot undo" names the wrong button.
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    let repo = repo.write("a.txt", "2\n").commit("second");
    let (runner, loc) = open(&repo).await;

    let before = loc.snapshot_refs(&runner).await.unwrap();
    loc.reset(&runner, "HEAD~1", ResetMode::Hard).await.unwrap();
    let after = loc.snapshot_refs(&runner).await.unwrap();
    let mut journal = Journal::load(&loc);
    journal.record(entry("reset to HEAD~1", before, after));
    journal.save(&loc).unwrap();

    loc.undo_step(&runner, true).await.unwrap();
    std::fs::write(repo.path().join("a.txt"), "written by hand\n").unwrap();

    let refused = loc.undo_step(&runner, false).await.unwrap_err();
    assert_eq!(refused.code(), "refused", "{refused}");
    assert!(refused.to_string().contains("redo"), "{refused}");
    assert!(!refused.to_string().contains("undo"), "{refused}");
}

/// Work written over what a soft reset left is not in the way of undoing it: the index already
/// holds the commit that comes back, so no file is written and the work stays where it was.
/// Work a step would overwrite still refuses it, above and below.
#[tokio::test]
async fn work_written_after_a_soft_reset_stays_when_the_reset_is_undone() {
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    let repo = repo.write("a.txt", "2\n").commit("second");
    let (runner, loc) = open(&repo).await;

    let before = loc.snapshot_refs(&runner).await.unwrap();
    loc.reset(&runner, "HEAD~1", ResetMode::Soft).await.unwrap();
    let after = loc.snapshot_refs(&runner).await.unwrap();
    let mut journal = Journal::load(&loc);
    journal.record(entry("reset to HEAD~1", before, after));
    journal.save(&loc).unwrap();

    // Now something that is not the reset's own output.
    std::fs::write(repo.path().join("a.txt"), "written by hand\n").unwrap();

    loc.undo_step(&runner, true).await.unwrap();
    assert_eq!(repo.git(["rev-list", "--count", "HEAD"]), "2");
    assert_eq!(
        std::fs::read_to_string(repo.path().join("a.txt")).unwrap(),
        "written by hand\n"
    );
    assert_eq!(repo.git(["diff", "--cached", "--name-only"]), "");
    assert_eq!(repo.git(["diff", "--name-only"]), "a.txt");
}

/// Work that exists only in the index, which the worktree comparison cannot see.
#[tokio::test]
async fn refuses_when_the_only_copy_of_the_work_is_staged() {
    let repo = TestRepo::new().write("f.txt", "one\n").commit("base");
    let repo = repo.write("f.txt", "two\n").commit("second");
    let (runner, loc) = open(&repo).await;

    let before = loc.snapshot_refs(&runner).await.unwrap();
    loc.reset(&runner, "HEAD~1", ResetMode::Soft).await.unwrap();
    let after = loc.snapshot_refs(&runner).await.unwrap();
    let mut journal = Journal::load(&loc);
    journal.record(entry("reset to HEAD~1", before, after));
    journal.save(&loc).unwrap();

    // Author something, stage it, then put the file back to what the undo target holds. The
    // staged blob is now the only copy of it anywhere.
    std::fs::write(repo.path().join("f.txt"), "PRECIOUS WORK\n").unwrap();
    repo.git(["add", "f.txt"]);
    std::fs::write(repo.path().join("f.txt"), "two\n").unwrap();
    assert_eq!(repo.git(["show", ":f.txt"]), "PRECIOUS WORK");

    let stepped = loc.undo_step(&runner, true).await;
    assert_eq!(
        repo.git(["show", ":f.txt"]),
        "PRECIOUS WORK",
        "the staged work survived; step said {stepped:?}"
    );
}

/// A mixed reset, whose index holds the tree of the commit HEAD is on now.
///
/// That is the one difference from the target the guard allows, because it is a commit that
/// still exists: nothing in the index is the only copy of anything.
#[tokio::test]
async fn undoes_a_mixed_reset_whose_index_holds_a_commit_that_still_exists() {
    let repo = TestRepo::new().write("f.txt", "one\n").commit("base");
    let repo = repo.write("f.txt", "two\n").commit("second");
    let (runner, loc) = open(&repo).await;
    let at_second = repo.git(["rev-parse", "HEAD"]);

    let before = loc.snapshot_refs(&runner).await.unwrap();
    loc.reset(&runner, "HEAD~1", ResetMode::Mixed)
        .await
        .unwrap();
    let after = loc.snapshot_refs(&runner).await.unwrap();
    let mut journal = Journal::load(&loc);
    journal.record(entry("reset to HEAD~1", before, after));
    journal.save(&loc).unwrap();

    assert!(!loc.status(&runner).await.unwrap().is_clean());
    assert_eq!(
        repo.git(["show", ":f.txt"]),
        "one",
        "the index went back with HEAD"
    );

    loc.undo_step(&runner, true).await.expect("undo applies");
    assert_eq!(repo.git(["rev-parse", "HEAD"]), at_second);
    assert_eq!(
        std::fs::read_to_string(repo.path().join("f.txt")).unwrap(),
        "two\n"
    );
}

#[tokio::test]
async fn undoing_a_commit_gives_the_work_back_rather_than_destroying_it() {
    // The reason `Restore` exists. Reversing a merge means the files must match the commit
    // that comes back, and doing that to a commit would delete exactly what the user was
    // trying to recover. This is the assertion that stands between the two.
    let repo = TestRepo::new().write("a.txt", "one\n").commit("base");
    let (runner, loc) = open(&repo).await;
    let base = repo.git(["rev-parse", "HEAD"]);

    std::fs::write(repo.path().join("a.txt"), "one\ntwo\n").unwrap();
    std::fs::write(repo.path().join("new.txt"), "brand new\n").unwrap();
    repo.git(["add", "-A"]);

    let before = loc.snapshot_refs(&runner).await.unwrap();
    loc.commit(
        &runner,
        &CommitOpts {
            message: "the commit being undone".to_owned(),
            ..CommitOpts::default()
        },
    )
    .await
    .unwrap();
    let after = loc.snapshot_refs(&runner).await.unwrap();

    loc.restore_refs(&runner, &before, &after, Restore::KeepChanges, "undo")
        .await
        .unwrap();

    assert_eq!(
        repo.git(["rev-parse", "HEAD"]),
        base,
        "the branch stepped back"
    );
    // The whole point: the work is still on disk and still staged, exactly as it was a moment
    // before the commit.
    assert_eq!(
        std::fs::read_to_string(repo.path().join("a.txt")).unwrap(),
        "one\ntwo\n"
    );
    assert!(
        repo.path().join("new.txt").exists(),
        "the new file survived"
    );
    let staged = repo.git(["diff", "--cached", "--name-only"]);
    assert!(staged.contains("a.txt"), "{staged}");
    assert!(staged.contains("new.txt"), "{staged}");
}

#[tokio::test]
async fn undoing_a_commit_is_allowed_over_later_edits() {
    // A soft reset overwrites nothing, so the guard that protects a hard one would only ever
    // refuse the case where undoing is always safe.
    let repo = TestRepo::new().write("a.txt", "one\n").commit("base");
    let (runner, loc) = open(&repo).await;

    std::fs::write(repo.path().join("a.txt"), "one\ntwo\n").unwrap();
    repo.git(["add", "-A"]);
    let before = loc.snapshot_refs(&runner).await.unwrap();
    loc.commit(
        &runner,
        &CommitOpts {
            message: "committed".to_owned(),
            ..CommitOpts::default()
        },
    )
    .await
    .unwrap();
    let after = loc.snapshot_refs(&runner).await.unwrap();

    // Carrying on working after committing, which is the normal thing to do.
    std::fs::write(repo.path().join("later.txt"), "written afterwards\n").unwrap();

    loc.restore_refs(&runner, &before, &after, Restore::KeepChanges, "undo")
        .await
        .unwrap();

    assert!(
        repo.path().join("later.txt").exists(),
        "work done after the commit must survive undoing it"
    );
}

#[tokio::test]
async fn a_file_git_does_not_track_does_not_stand_in_the_way_of_an_undo() {
    // A scratch note nobody added was enough to refuse undoing a merge with "the worktree has
    // changes", although `reset --hard` never touches a file git does not track.
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    let trunk = repo.git(["rev-parse", "--abbrev-ref", "HEAD"]);
    repo.git(["checkout", "-q", "-b", "side"]);
    std::fs::write(repo.path().join("a.txt"), "2\n").unwrap();
    repo.git(["commit", "-qam", "change a on the side"]);
    repo.git(["checkout", "-q", &trunk]);
    std::fs::write(repo.path().join("notes.txt"), "my own notes\n").unwrap();

    let (runner, loc) = open(&repo).await;
    let before = loc.snapshot_refs(&runner).await.unwrap();
    repo.git(["merge", "-q", "--ff-only", "side"]);
    let after = loc.snapshot_refs(&runner).await.unwrap();

    loc.restore_refs(&runner, &before, &after, Restore::Worktree, "undo")
        .await
        .unwrap();

    assert_eq!(
        std::fs::read_to_string(repo.path().join("a.txt")).unwrap(),
        "1\n"
    );
    assert_eq!(
        std::fs::read_to_string(repo.path().join("notes.txt")).unwrap(),
        "my own notes\n",
        "the untracked file is left as it was"
    );
}

#[tokio::test]
async fn an_untracked_file_where_the_undo_puts_a_tracked_one_still_refuses() {
    // `reset --hard` writes over an untracked file that the commit it lands on tracks, and that
    // file's only copy is on disk.
    let repo = TestRepo::new()
        .write("a.txt", "1\n")
        .write("gone.txt", "tracked\n")
        .commit("base");
    let (runner, loc) = open(&repo).await;
    let before = loc.snapshot_refs(&runner).await.unwrap();
    repo.git(["rm", "-q", "gone.txt"]);
    repo.git(["commit", "-qm", "drop gone.txt"]);
    let after = loc.snapshot_refs(&runner).await.unwrap();
    std::fs::write(repo.path().join("gone.txt"), "written since, by hand\n").unwrap();

    let err = loc
        .restore_refs(&runner, &before, &after, Restore::Worktree, "undo")
        .await
        .unwrap_err();

    assert_eq!(err.code(), "refused");
    assert_eq!(
        std::fs::read_to_string(repo.path().join("gone.txt")).unwrap(),
        "written since, by hand\n"
    );
}

/// Undoes a commit that took `tracked` away, after `make` has put untracked work in its
/// place, and says whether the undo went ahead.
async fn undo_over(tracked: &str, make: impl FnOnce(&std::path::Path)) -> (TestRepo, bool) {
    let repo = TestRepo::new()
        .write("a.txt", "1\n")
        .write(tracked, "tracked\n")
        .commit("base");
    let (runner, loc) = open(&repo).await;
    let before = loc.snapshot_refs(&runner).await.unwrap();
    repo.git(["rm", "-q", "-r", tracked]);
    repo.git(["commit", "-qm", "take it away"]);
    let after = loc.snapshot_refs(&runner).await.unwrap();
    make(repo.path());

    let went = loc
        .restore_refs(&runner, &before, &after, Restore::Worktree, "undo")
        .await;
    if let Err(e) = &went {
        assert_eq!(e.code(), "refused", "{e}");
    }
    (repo, went.is_ok())
}

#[tokio::test]
async fn an_untracked_folder_where_the_undo_puts_a_file_refuses() {
    // `reset --hard` writes the file `notes` over the folder, and the files in it are gone.
    let (repo, went) = undo_over("notes", |root| {
        std::fs::remove_file(root.join("notes")).ok();
        std::fs::create_dir(root.join("notes")).unwrap();
        std::fs::write(root.join("notes/todo.txt"), "mine\n").unwrap();
    })
    .await;
    assert!(!went, "refused");
    assert_eq!(
        std::fs::read_to_string(repo.path().join("notes/todo.txt")).unwrap(),
        "mine\n"
    );
}

#[tokio::test]
async fn an_untracked_file_where_the_undo_puts_a_folder_refuses() {
    let (repo, went) = undo_over("docs/guide.md", |root| {
        std::fs::write(root.join("docs"), "a file of my own\n").unwrap();
    })
    .await;
    assert!(!went, "refused");
    assert_eq!(
        std::fs::read_to_string(repo.path().join("docs")).unwrap(),
        "a file of my own\n"
    );
}

#[tokio::test]
async fn an_untracked_file_inside_where_the_undo_puts_a_file_refuses() {
    // An untracked file in a folder whose name the commit gives to a file.
    let (repo, went) = undo_over("build", |root| {
        std::fs::create_dir_all(root.join("build/out")).unwrap();
        std::fs::write(root.join("build/out/app"), "built\n").unwrap();
    })
    .await;
    assert!(!went, "refused");
    assert!(repo.path().join("build/out/app").is_file());
}

#[tokio::test]
async fn on_a_disk_that_ignores_case_a_name_differing_only_in_case_refuses() {
    let (repo, went) = undo_over("README.md", |root| {
        std::process::Command::new("git")
            .args(["config", "core.ignorecase", "true"])
            .current_dir(root)
            .output()
            .unwrap();
        std::fs::write(root.join("README.MD"), "mine\n").unwrap();
    })
    .await;
    assert!(!went, "refused, as git would write README.md over it there");
    assert!(repo.path().join("README.MD").is_file());
}

#[tokio::test]
async fn an_untracked_file_beside_where_the_undo_puts_one_does_not_refuse() {
    // `notes.txt` is not inside `notes`, nor `notes` inside it.
    let (repo, went) = undo_over("notes", |root| {
        std::fs::write(root.join("notes.txt"), "mine\n").unwrap();
        std::fs::create_dir(root.join("notes-old")).unwrap();
        std::fs::write(root.join("notes-old/a"), "mine\n").unwrap();
    })
    .await;
    assert!(went, "nothing of mine is in the way");
    assert_eq!(
        std::fs::read_to_string(repo.path().join("notes")).unwrap(),
        "tracked\n"
    );
    assert!(repo.path().join("notes.txt").is_file());
}

#[tokio::test]
async fn undoing_a_merge_still_matches_the_files_to_the_commit() {
    // The other half of the same decision. Nothing here may be softened by the change above:
    // a merge leaves files on disk that belong to the merge, and they have to go with it.
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    // Whatever the fixture's first branch is called; `init.defaultBranch` is the user's to set.
    let trunk = repo.git(["rev-parse", "--abbrev-ref", "HEAD"]);
    repo.git(["checkout", "-q", "-b", "side"]);
    std::fs::write(repo.path().join("only-on-side.txt"), "side\n").unwrap();
    repo.git(["add", "-A"]);
    repo.git(["commit", "-qm", "a commit only on the side branch"]);
    repo.git(["checkout", "-q", &trunk]);

    let (runner, loc) = open(&repo).await;
    let before = loc.snapshot_refs(&runner).await.unwrap();
    repo.git(["merge", "-q", "--no-ff", "-m", "merge the side", "side"]);
    let after = loc.snapshot_refs(&runner).await.unwrap();
    assert!(repo.path().join("only-on-side.txt").exists());

    loc.restore_refs(&runner, &before, &after, Restore::Worktree, "undo")
        .await
        .unwrap();

    assert!(
        !repo.path().join("only-on-side.txt").exists(),
        "a file the merge brought in must go back with it"
    );
}

/// A merge undone while other files had changes was refused with "commit or stash them first",
/// though it writes none of them: the files go back the way `git checkout` carries changes.
#[tokio::test]
async fn a_merge_undone_beside_other_work_takes_its_files_and_leaves_the_work() {
    let repo = TestRepo::new()
        .write("a.txt", "1\n")
        .write("w.txt", "w\n")
        .write("s.txt", "s\n")
        .commit("base");
    let trunk = repo.git(["rev-parse", "--abbrev-ref", "HEAD"]);
    repo.git(["checkout", "-q", "-b", "side"]);
    std::fs::write(repo.path().join("only-on-side.txt"), "side\n").unwrap();
    std::fs::write(repo.path().join("a.txt"), "1 from the side\n").unwrap();
    repo.git(["add", "-A"]);
    repo.git(["commit", "-qm", "a commit only on the side branch"]);
    repo.git(["checkout", "-q", &trunk]);

    let (runner, loc) = open(&repo).await;
    let before = loc.snapshot_refs(&runner).await.unwrap();
    repo.git(["merge", "-q", "--no-ff", "-m", "merge the side", "side"]);
    let after = loc.snapshot_refs(&runner).await.unwrap();

    std::fs::write(repo.path().join("w.txt"), "w edited\n").unwrap();
    std::fs::write(repo.path().join("s.txt"), "s staged\n").unwrap();
    repo.git(["add", "s.txt"]);
    std::fs::write(repo.path().join("s.txt"), "s edited again\n").unwrap();
    let work = |repo: &TestRepo| {
        (
            std::fs::read_to_string(repo.path().join("w.txt")).unwrap(),
            std::fs::read_to_string(repo.path().join("s.txt")).unwrap(),
            repo.git(["show", ":s.txt"]),
        )
    };
    let left = work(&repo);

    loc.restore_refs(&runner, &before, &after, Restore::Worktree, "undo")
        .await
        .unwrap();
    assert_eq!(repo.git(["rev-list", "--count", "HEAD"]), "1");
    assert!(!repo.path().join("only-on-side.txt").exists());
    assert_eq!(
        std::fs::read_to_string(repo.path().join("a.txt")).unwrap(),
        "1\n"
    );
    assert_eq!(
        work(&repo),
        left,
        "the work is where it was, staged part too"
    );

    loc.restore_refs(&runner, &after, &before, Restore::Worktree, "redo")
        .await
        .unwrap();
    assert_eq!(repo.git(["rev-list", "--count", "HEAD"]), "3");
    assert!(repo.path().join("only-on-side.txt").exists());
    assert_eq!(work(&repo), left);
}

#[test]
fn a_journal_written_before_this_existed_still_loads() {
    // Every entry already on disk wants the old behaviour, which is the default, so an upgrade
    // must not turn an existing undo stack into an error.
    let old = r#"{"entries":[{"label":"Merge","before":{"refs":{},"headBranch":null,
        "headOid":null},"after":{"refs":{},"headBranch":null,"headOid":null},"at":0}],
        "undone":0}"#;
    let journal: Journal = serde_json::from_str(old).expect("an older journal still parses");
    assert_eq!(journal.entries[0].restore, Restore::Worktree);
    assert_eq!(journal.entries[0].redo, Restore::Worktree);
}

/// Redone, a reset leaves the files as the reset itself did. Redo synced the worktree to the
/// commit whatever the reset had been, so a soft reset came back as a hard one: what it had
/// left staged was gone from the files, and on a branch of its own, from every ref.
#[tokio::test]
async fn redoing_a_soft_reset_leaves_its_changes_staged() {
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    let repo = repo.write("a.txt", "2\n").commit("second");
    let (runner, loc) = open(&repo).await;
    let at_base = repo.git(["rev-parse", "HEAD~1"]);

    let before = loc.snapshot_refs(&runner).await.unwrap();
    loc.reset(&runner, "HEAD~1", ResetMode::Soft).await.unwrap();
    let after = loc.snapshot_refs(&runner).await.unwrap();
    loc.journal_reset("reset to HEAD~1", before, after, ResetMode::Soft)
        .unwrap();

    loc.undo_step(&runner, true).await.unwrap();
    assert_eq!(
        loc.undo_step(&runner, false).await.unwrap(),
        "redid reset to HEAD~1"
    );

    assert_eq!(repo.git(["rev-parse", "HEAD"]), at_base);
    assert_eq!(repo.git(["diff", "--cached", "--name-only"]), "a.txt");
    assert_eq!(
        std::fs::read_to_string(repo.path().join("a.txt")).unwrap(),
        "2\n"
    );
}

#[tokio::test]
async fn redoing_a_mixed_reset_leaves_its_changes_unstaged() {
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    let repo = repo.write("a.txt", "2\n").commit("second");
    let (runner, loc) = open(&repo).await;

    let before = loc.snapshot_refs(&runner).await.unwrap();
    loc.reset(&runner, "HEAD~1", ResetMode::Mixed)
        .await
        .unwrap();
    let after = loc.snapshot_refs(&runner).await.unwrap();
    loc.journal_reset("reset to HEAD~1", before, after, ResetMode::Mixed)
        .unwrap();

    loc.undo_step(&runner, true).await.unwrap();
    loc.undo_step(&runner, false).await.unwrap();

    assert_eq!(repo.git(["diff", "--cached", "--name-only"]), "");
    assert_eq!(repo.git(["diff", "--name-only"]), "a.txt");
    assert_eq!(
        std::fs::read_to_string(repo.path().join("a.txt")).unwrap(),
        "2\n"
    );
}

/// A pull moves the branch and what the remote has; a fetch on the timer, ten minutes later,
/// moves what the remote has again. Undoing the pull refused over that, every time.
#[tokio::test]
async fn a_pull_can_be_undone_after_a_later_fetch_moved_what_the_remote_has() {
    let upstream = TestRepo::new().write("a.txt", "1\n").commit("base");
    let holder = tempfile::tempdir().unwrap();
    let clone = holder.path().join("clone");
    upstream.git(["clone", "--quiet", ".", clone.to_str().unwrap()]);
    let here = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(&clone)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    };
    let start = here(&["rev-parse", "HEAD"]);
    let upstream = upstream.write("a.txt", "2\n").commit("pulled");
    let runner = GitRunner::discover().await.unwrap();
    let loc = RepoLocation::discover(&runner, &clone).await.unwrap();

    let before = loc.snapshot_refs(&runner).await.unwrap();
    here(&["pull", "--quiet", "--ff-only"]);
    let after = loc.snapshot_refs(&runner).await.unwrap();
    loc.journal_change("pull", before, after, Restore::Worktree)
        .unwrap();

    let _upstream = upstream.write("a.txt", "3\n").commit("fetched later");
    here(&["fetch", "--quiet"]);
    let fetched = here(&["rev-parse", "origin/main"]);

    loc.undo_step(&runner, true).await.unwrap();
    assert_eq!(here(&["rev-parse", "main"]), start, "the branch is back");
    assert_eq!(
        here(&["rev-parse", "origin/main"]),
        fetched,
        "and what the remote has is left as the last fetch found it"
    );
}

/// Clean up branches says one undo brings them all back. The refs came back and what each
/// followed did not: a branch that tracked origin/feature came back tracking nothing.
#[tokio::test]
async fn an_undone_branch_deletion_brings_back_what_the_branch_followed() {
    let upstream = TestRepo::new().write("a.txt", "1\n").commit("base");
    upstream.git(["branch", "feature"]);
    let holder = tempfile::tempdir().unwrap();
    let clone = holder.path().join("clone");
    upstream.git(["clone", "--quiet", ".", clone.to_str().unwrap()]);
    let here = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(&clone)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    };
    here(&["branch", "--quiet", "--track", "feature", "origin/feature"]);
    let runner = GitRunner::discover().await.unwrap();
    let loc = RepoLocation::discover(&runner, &clone).await.unwrap();

    let before = loc.snapshot_refs(&runner).await.unwrap();
    loc.branch_delete(&runner, "feature", true).await.unwrap();
    let after = loc.snapshot_refs(&runner).await.unwrap();
    loc.journal_change("delete feature", before, after, Restore::Worktree)
        .unwrap();

    loc.undo_step(&runner, true).await.unwrap();
    assert_eq!(
        here(&["rev-parse", "--abbrev-ref", "feature@{upstream}"]),
        "origin/feature"
    );

    loc.undo_step(&runner, false).await.unwrap();
    assert_eq!(here(&["branch", "--list", "feature"]), "");
    assert_eq!(
        here(&["config", "--get", "branch.feature.merge"]),
        "",
        "deleted again, it leaves no setting behind for the next branch of that name"
    );
}

/// What a branch followed is not all a branch carries. Where it pushes, whether it pulls by
/// rebasing and what it is for live in the same section, and an undone deletion dropped them.
#[tokio::test]
async fn an_undone_branch_deletion_brings_back_every_setting_of_the_branch() {
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    repo.git(["branch", "feature"]);
    repo.git(["config", "branch.feature.remote", "origin"]);
    repo.git(["config", "branch.feature.merge", "refs/heads/feature"]);
    repo.git(["config", "branch.feature.pushRemote", "fork"]);
    repo.git(["config", "branch.feature.rebase", "true"]);
    repo.git(["config", "branch.feature.description", "the lanes, again"]);
    let (runner, loc) = open(&repo).await;

    let before = loc.snapshot_refs(&runner).await.unwrap();
    loc.branch_delete(&runner, "feature", true).await.unwrap();
    let after = loc.snapshot_refs(&runner).await.unwrap();
    loc.journal_change("delete feature", before, after, Restore::Worktree)
        .unwrap();
    let gone = repo
        .command(["config", "--get-regexp", "^branch\\.feature\\."])
        .output()
        .unwrap();
    assert!(
        gone.stdout.is_empty(),
        "deleting the branch took its settings"
    );

    loc.undo_step(&runner, true).await.unwrap();
    assert_eq!(
        repo.git(["config", "--get-regexp", "^branch\\.feature\\."]),
        "branch.feature.remote origin\n\
         branch.feature.merge refs/heads/feature\n\
         branch.feature.pushremote fork\n\
         branch.feature.rebase true\n\
         branch.feature.description the lanes, again"
    );
}

/// A branch deleted here and made again by hand at the same commit is where the undo puts it,
/// but not as it was: the undo said it was done, and what it followed stayed lost.
#[tokio::test]
async fn a_deleted_branch_made_again_by_hand_is_not_taken_for_one_brought_back() {
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    repo.git(["branch", "feature"]);
    repo.git(["config", "branch.feature.remote", "origin"]);
    repo.git(["config", "branch.feature.merge", "refs/heads/feature"]);
    let (runner, loc) = open(&repo).await;
    let before = loc.snapshot_refs(&runner).await.unwrap();
    loc.branch_delete(&runner, "feature", true).await.unwrap();
    let after = loc.snapshot_refs(&runner).await.unwrap();
    loc.journal_change("delete feature", before, after, Restore::Worktree)
        .unwrap();
    repo.git(["branch", "feature"]);

    assert!(loc.undo_step(&runner, true).await.is_err());

    let settings = repo
        .command(["config", "--get-regexp", "^branch\\.feature\\."])
        .output()
        .unwrap();
    assert!(settings.stdout.is_empty(), "nothing was put back by halves");
}

/// Adding a working tree on a new branch is journalled as that branch appearing, so undoing it
/// deleted the branch with `update-ref -d`, which, unlike `git branch -d`, does not ask whether
/// a working tree has it checked out. The other tree was left on a branch that no longer was.
#[tokio::test]
async fn undo_refuses_to_take_away_a_branch_checked_out_in_another_working_tree() {
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    let (runner, loc) = open(&repo).await;
    let holder = tempfile::tempdir().unwrap();
    let tree = holder.path().join("spike");

    let before = loc.snapshot_refs(&runner).await.unwrap();
    loc.worktree_add(&runner, &tree, "HEAD", Some("spike"))
        .await
        .unwrap();
    let after = loc.snapshot_refs(&runner).await.unwrap();
    loc.journal_change("add a working tree", before, after, Restore::Worktree)
        .unwrap();

    let refused = loc.undo_step(&runner, true).await.unwrap_err().to_string();
    assert!(
        refused.contains("spike") && refused.contains("checked out"),
        "says which branch and why: {refused}"
    );
    let branch = [
        "for-each-ref",
        "--format=%(refname:short)",
        "refs/heads/spike",
    ];
    assert_eq!(repo.git(branch), "spike");

    loc.worktree_remove(&runner, &tree, false).await.unwrap();
    loc.undo_step(&runner, true).await.unwrap();
    assert_eq!(repo.git(branch), "", "once the tree is gone, it goes");
}

/// Moving a branch another working tree has checked out moves that tree's HEAD under its
/// index and files, which then describe a commit that is no longer checked out.
#[tokio::test]
async fn undo_refuses_to_move_a_branch_checked_out_in_another_working_tree() {
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    repo.git(["branch", "spike"]);
    let (runner, loc) = open(&repo).await;
    let before = loc.snapshot_refs(&runner).await.unwrap();
    let repo = repo.write("a.txt", "2\n").commit("on main");
    repo.git(["branch", "--force", "spike", "HEAD"]);
    let after = loc.snapshot_refs(&runner).await.unwrap();
    loc.journal_change("move spike", before, after, Restore::Worktree)
        .unwrap();
    let holder = tempfile::tempdir().unwrap();
    let tree = holder.path().join("spike");
    repo.git([
        "worktree",
        "add",
        "--quiet",
        tree.to_str().unwrap(),
        "spike",
    ]);

    let refused = loc.undo_step(&runner, true).await.unwrap_err().to_string();
    assert!(refused.contains("spike"), "{refused}");
    assert_eq!(
        repo.git(["rev-parse", "spike"]),
        repo.git(["rev-parse", "HEAD"]),
        "spike stays where the other tree has it"
    );
}

/// A mixed reset over a commit that added a file leaves that file untracked, with the very
/// content the commit has. Undoing it was refused for a dirty worktree, though putting the
/// commit back loses nothing.
#[tokio::test]
async fn undoes_a_mixed_reset_over_a_commit_that_added_a_file() {
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    let repo = repo
        .write("a.txt", "2\n")
        .write("new.txt", "added\n")
        .commit("adds a file");
    let (runner, loc) = open(&repo).await;
    let tip = repo.git(["rev-parse", "HEAD"]);

    let before = loc.snapshot_refs(&runner).await.unwrap();
    loc.reset(&runner, "HEAD~1", ResetMode::Mixed)
        .await
        .unwrap();
    let after = loc.snapshot_refs(&runner).await.unwrap();
    loc.journal_reset("reset to HEAD~1", before, after, ResetMode::Mixed)
        .unwrap();
    assert_eq!(repo.git(["status", "--porcelain"]), "M a.txt\n?? new.txt");

    loc.undo_step(&runner, true).await.unwrap();
    assert_eq!(repo.git(["rev-parse", "HEAD"]), tip);
    assert_eq!(repo.git(["status", "--porcelain"]), "");
}

/// A fetch on the timer can land while a commit is being made. The commit's entry then carried
/// the fetch with it, and undoing the commit put the remote's branches back where they were
/// before it, as though the server had gone backwards.
#[tokio::test]
async fn undoing_a_commit_leaves_what_a_fetch_during_it_brought() {
    let upstream = TestRepo::new().write("a.txt", "1\n").commit("base");
    let holder = tempfile::tempdir().unwrap();
    let clone = holder.path().join("clone");
    upstream.git(["clone", "--quiet", ".", clone.to_str().unwrap()]);
    let here = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(&clone)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    };
    let start = here(&["rev-parse", "HEAD"]);
    let _upstream = upstream.write("b.txt", "theirs\n").commit("theirs");
    let runner = GitRunner::discover().await.unwrap();
    let loc = RepoLocation::discover(&runner, &clone).await.unwrap();

    let before = loc.snapshot_refs(&runner).await.unwrap();
    here(&["fetch", "--quiet"]);
    let fetched = here(&["rev-parse", "origin/main"]);
    std::fs::write(clone.join("a.txt"), "mine\n").unwrap();
    here(&[
        "-c",
        "user.name=T",
        "-c",
        "user.email=t@example.invalid",
        "commit",
        "-qam",
        "mine",
    ]);
    let after = loc.snapshot_refs(&runner).await.unwrap();
    loc.journal_change(
        "commit",
        before.without_remote_tracking(),
        after.without_remote_tracking(),
        Restore::KeepChanges,
    )
    .unwrap();

    loc.undo_step(&runner, true).await.unwrap();
    assert_eq!(here(&["rev-parse", "main"]), start, "the commit is undone");
    assert_eq!(
        here(&["rev-parse", "origin/main"]),
        fetched,
        "and the remote's branch stays where the fetch put it"
    );
}

#[tokio::test]
async fn a_snapshot_without_remote_tracking_keeps_the_rest() {
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    repo.git(["branch", "feature"]);
    repo.git(["tag", "v1"]);
    repo.git(["update-ref", "refs/remotes/origin/main", "HEAD"]);
    let (runner, loc) = open(&repo).await;

    let all = loc.snapshot_refs(&runner).await.unwrap();
    let local = all.clone().without_remote_tracking();

    let names: Vec<&str> = local.refs.keys().map(String::as_str).collect();
    assert_eq!(
        names,
        ["refs/heads/feature", "refs/heads/main", "refs/tags/v1"]
    );
    assert_eq!(local.head_branch, all.head_branch);
    assert_eq!(local.head_oid, all.head_oid);
}

/// A clone has `refs/remotes/origin/HEAD`, a symbolic ref to `origin/main`. Read through, it
/// moves whenever `origin/main` does, and putting it back wrote through to `origin/main`.
#[tokio::test]
async fn a_pull_can_be_undone_straight_after_it() {
    let upstream = TestRepo::new().write("a.txt", "1\n").commit("base");
    let holder = tempfile::tempdir().unwrap();
    let clone = holder.path().join("clone");
    upstream.git(["clone", "--quiet", ".", clone.to_str().unwrap()]);
    let here = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(&clone)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    };
    assert_eq!(
        here(&["symbolic-ref", "refs/remotes/origin/HEAD"]),
        "refs/remotes/origin/main",
        "the clone has the symbolic ref this is about"
    );
    let start = here(&["rev-parse", "HEAD"]);
    let _upstream = upstream.write("a.txt", "2\n").commit("pulled");
    let runner = GitRunner::discover().await.unwrap();
    let loc = RepoLocation::discover(&runner, &clone).await.unwrap();

    let before = loc.snapshot_refs(&runner).await.unwrap();
    here(&["pull", "--quiet", "--ff-only"]);
    let after = loc.snapshot_refs(&runner).await.unwrap();
    loc.journal_change("pull", before, after, Restore::Worktree)
        .unwrap();

    loc.undo_step(&runner, true).await.unwrap();
    assert_eq!(here(&["rev-parse", "main"]), start, "the branch is back");
    assert_eq!(
        here(&["rev-parse", "origin/main"]),
        start,
        "and so is the remote's"
    );
    assert_eq!(
        here(&["symbolic-ref", "refs/remotes/origin/HEAD"]),
        "refs/remotes/origin/main",
        "which is still a symbolic ref"
    );
}

/// Journals written before snapshots left symbolic refs out still carry `origin/HEAD`.
#[tokio::test]
async fn a_pull_journalled_with_the_symbolic_ref_in_it_can_still_be_undone() {
    let upstream = TestRepo::new().write("a.txt", "1\n").commit("base");
    let holder = tempfile::tempdir().unwrap();
    let clone = holder.path().join("clone");
    upstream.git(["clone", "--quiet", ".", clone.to_str().unwrap()]);
    let here = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(&clone)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    };
    let start = here(&["rev-parse", "HEAD"]);
    let _upstream = upstream.write("a.txt", "2\n").commit("pulled");
    let runner = GitRunner::discover().await.unwrap();
    let loc = RepoLocation::discover(&runner, &clone).await.unwrap();

    let mut before = loc.snapshot_refs(&runner).await.unwrap();
    here(&["pull", "--quiet", "--ff-only"]);
    let mut after = loc.snapshot_refs(&runner).await.unwrap();
    for snapshot in [&mut before, &mut after] {
        let main = snapshot.refs["refs/remotes/origin/main"].clone();
        snapshot
            .refs
            .insert("refs/remotes/origin/HEAD".into(), main);
    }
    loc.journal_change("pull", before, after, Restore::Worktree)
        .unwrap();

    loc.undo_step(&runner, true).await.unwrap();
    assert_eq!(here(&["rev-parse", "main"]), start);
    assert_eq!(here(&["rev-parse", "origin/main"]), start);
}

/// A local symbolic ref, `master` kept as another name for `main`, in a journal written before
/// snapshots left them out. Read through, it moved with `main`; now it is not in a snapshot at
/// all, and the undo was refused as though it had moved since.
#[tokio::test]
async fn an_old_entry_holding_a_symbolic_branch_can_still_be_undone() {
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    let trunk = repo
        .git(["rev-parse", "--abbrev-ref", "HEAD"])
        .trim()
        .to_owned();
    let alias = if trunk == "master" { "main" } else { "master" };
    repo.git([
        "symbolic-ref",
        &format!("refs/heads/{alias}"),
        &format!("refs/heads/{trunk}"),
    ]);
    let (runner, loc) = open(&repo).await;
    let start = repo.git(["rev-parse", "HEAD"]).trim().to_owned();

    let mut before = loc.snapshot_refs(&runner).await.unwrap();
    let repo = repo.write("a.txt", "2\n").commit("second");
    let mut after = loc.snapshot_refs(&runner).await.unwrap();
    for snapshot in [&mut before, &mut after] {
        let at = snapshot.refs[&format!("refs/heads/{trunk}")].clone();
        snapshot.refs.insert(format!("refs/heads/{alias}"), at);
    }
    loc.journal_change("commit", before, after, Restore::KeepChanges)
        .unwrap();

    loc.undo_step(&runner, true).await.unwrap();
    assert_eq!(repo.git(["rev-parse", "HEAD"]).trim(), start);
    assert_eq!(
        repo.git(["symbolic-ref", &format!("refs/heads/{alias}")])
            .trim(),
        format!("refs/heads/{trunk}"),
        "and the alias is still an alias"
    );
}

/// A feature branch whose one commit and the trunk's both rewrite `a.txt`, checked out, so a
/// rebase of it onto the trunk stops on the conflict. Returns the trunk's name and the tip.
fn rebase_that_stops() -> (TestRepo, String, String) {
    let repo = TestRepo::new().write("a.txt", "base\n").commit("base");
    let trunk = repo
        .git(["rev-parse", "--abbrev-ref", "HEAD"])
        .trim()
        .to_owned();
    repo.git(["checkout", "-q", "-b", "feature"]);
    let repo = repo.write("a.txt", "feature\n").commit("the feature's a");
    let tip = repo.git(["rev-parse", "HEAD"]).trim().to_owned();
    repo.git(["checkout", "-q", &trunk]);
    let repo = repo.write("a.txt", "trunk\n").commit("the trunk's a");
    repo.git(["checkout", "-q", "feature"]);
    (repo, trunk, tip)
}

/// Starts the rebase and journals it the way the window journals an action.
async fn start_rebase(repo: &TestRepo, loc: &RepoLocation, runner: &GitRunner, trunk: &str) {
    let before = loc.snapshot_refs(runner).await.unwrap();
    let started = repo.command(["rebase", trunk]).output().unwrap();
    assert!(
        !started.status.success(),
        "the rebase stops on the conflict"
    );
    let after = loc.snapshot_refs(runner).await.unwrap();
    loc.journal_change(
        &format!("rebase onto {trunk}"),
        before,
        after,
        Restore::Worktree,
    )
    .unwrap();
}

/// Takes one step of the operation and journals it the way the conflict tool does.
async fn step(repo: &TestRepo, loc: &RepoLocation, runner: &GitRunner, label: &str, args: &[&str]) {
    let before = loc
        .snapshot_refs(runner)
        .await
        .unwrap()
        .without_remote_tracking();
    repo.git(args);
    let after = loc
        .snapshot_refs(runner)
        .await
        .unwrap()
        .without_remote_tracking();
    loc.journal_change(label, before, after, Restore::Worktree)
        .unwrap();
}

/// A rebase that stops is journaled as its start, whatever is done at the stop, and the
/// Continue that finishes it. Undo stepped back through those one at a time, and the first
/// step put the branch back while leaving HEAD detached on the rewritten commit with no rebase
/// in progress — a state nobody had been in, two more undos away from the one they had.
#[tokio::test]
async fn undoing_a_rebase_that_stopped_puts_the_branch_back_in_one_step() {
    let (repo, trunk, tip) = rebase_that_stops();
    let (runner, loc) = open(&repo).await;
    start_rebase(&repo, &loc, &runner, &trunk).await;
    std::fs::write(repo.path().join("a.txt"), "both\n").unwrap();
    repo.git(["add", "a.txt"]);
    step(
        &repo,
        &loc,
        &runner,
        "finish the rebase",
        &["-c", "core.editor=true", "rebase", "--continue"],
    )
    .await;
    let rebased = repo.git(["rev-parse", "HEAD"]).trim().to_owned();

    let said = loc.undo_step(&runner, true).await.unwrap();

    assert_eq!(said, format!("undid rebase onto {trunk}"));
    assert_eq!(
        repo.git(["symbolic-ref", "--short", "HEAD"]).trim(),
        "feature"
    );
    assert_eq!(repo.git(["rev-parse", "HEAD"]).trim(), tip);
    assert_eq!(loc.op_state(), OpState::Clean);

    loc.undo_step(&runner, false).await.unwrap();
    assert_eq!(
        repo.git(["symbolic-ref", "--short", "HEAD"]).trim(),
        "feature"
    );
    assert_eq!(
        repo.git(["rev-parse", "HEAD"]).trim(),
        rebased,
        "and redo brings it back"
    );
}

/// An abort puts everything back, so nothing of the operation is left to undo: undoing the
/// abort put back the middle of a rebase that no longer existed.
#[tokio::test]
async fn an_aborted_rebase_leaves_nothing_of_itself_to_undo() {
    let (repo, trunk, _) = rebase_that_stops();
    let (runner, loc) = open(&repo).await;
    start_rebase(&repo, &loc, &runner, &trunk).await;
    step(
        &repo,
        &loc,
        &runner,
        "abort the rebase",
        &["rebase", "--abort"],
    )
    .await;

    let journal = Journal::load(&loc);
    let labels: Vec<&str> = journal.entries.iter().map(|e| e.label.as_str()).collect();
    assert!(labels.is_empty(), "{labels:?}");
}

/// Only what carries on from where the operation stopped is part of it. A rebase finished in
/// a terminal leaves the window's start of it behind, and the next thing done here is not a
/// step of that rebase.
#[tokio::test]
async fn a_rebase_finished_elsewhere_is_not_folded_into_what_comes_next() {
    let (repo, trunk, _) = rebase_that_stops();
    let (runner, loc) = open(&repo).await;
    start_rebase(&repo, &loc, &runner, &trunk).await;
    repo.git(["rebase", "--abort"]);
    let before = loc.snapshot_refs(&runner).await.unwrap();
    let repo = repo.write("b.txt", "b\n").commit("an unrelated commit");
    let after = loc.snapshot_refs(&runner).await.unwrap();
    loc.journal_change("commit", before, after, Restore::KeepChanges)
        .unwrap();

    let journal = Journal::load(&loc);
    let labels: Vec<&str> = journal.entries.iter().map(|e| e.label.as_str()).collect();
    assert_eq!(labels, [format!("rebase onto {trunk}").as_str(), "commit"]);
    drop(repo);
}

/// A pull whose merge stops is journaled (it moved the remote's branch) and left open.
/// Aborting it moves no local ref, so the abort is never journaled and the pull stays open;
/// the next thing done here must not be folded into it.
#[tokio::test]
async fn a_commit_after_an_aborted_pull_is_its_own_undo() {
    let repo = TestRepo::new().write("a.txt", "base\n").commit("base");
    repo.git(["checkout", "-q", "-b", "theirs"]);
    let repo = repo.write("a.txt", "theirs\n").commit("their a");
    let theirs = repo.git(["rev-parse", "HEAD"]).trim().to_owned();
    repo.git(["checkout", "-q", "main"]);
    repo.git(["branch", "-D", "theirs"]);
    let repo = repo.write("a.txt", "mine\n").commit("my a");
    let (runner, loc) = open(&repo).await;

    // The pull: the fetch moves origin/main, the merge stops on the conflict.
    let before = loc.snapshot_refs(&runner).await.unwrap();
    repo.git(["update-ref", "refs/remotes/origin/main", &theirs]);
    let merged = repo
        .command(["merge", "refs/remotes/origin/main"])
        .output()
        .unwrap();
    assert!(!merged.status.success(), "the merge stops");
    let after = loc.snapshot_refs(&runner).await.unwrap();
    loc.journal_change("pull", before, after, Restore::Worktree)
        .unwrap();
    assert_eq!(loc.op_state(), OpState::Merge);

    // Aborted from the conflict tool, journaled the way it journals a step.
    step(
        &repo,
        &loc,
        &runner,
        "abort the merge",
        &["merge", "--abort"],
    )
    .await;
    assert_eq!(loc.op_state(), OpState::Clean);

    // Then an ordinary commit, journaled the way the commit box journals one.
    let repo = repo.write("b.txt", "work\n");
    repo.git(["add", "b.txt"]);
    let before = loc
        .snapshot_refs(&runner)
        .await
        .unwrap()
        .without_remote_tracking();
    repo.git(["commit", "-q", "-m", "my work"]);
    let after = loc
        .snapshot_refs(&runner)
        .await
        .unwrap()
        .without_remote_tracking();
    loc.journal_change("commit", before, after, Restore::KeepChanges)
        .unwrap();

    let said = loc.undo_step(&runner, true).await.unwrap();
    let staged = repo.git(["diff", "--cached", "--name-only"]);
    assert_eq!(said, "undid commit");
    assert_eq!(staged, "b.txt", "undoing a commit leaves its change staged");
}

/// A stash made at an edit stop is not part of the rebase, and undoing the rebase must not
/// delete it.
#[tokio::test]
async fn undoing_a_rebase_keeps_a_stash_made_at_its_stop() {
    let repo = TestRepo::new().write("a.txt", "base\n").commit("base");
    repo.git(["checkout", "-q", "-b", "feature"]);
    let repo = repo.write("f.txt", "feature\n").commit("the feature");
    repo.git(["checkout", "-q", "main"]);
    let repo = repo.write("t.txt", "trunk\n").commit("the trunk");
    repo.git(["checkout", "-q", "feature"]);
    let (runner, loc) = open(&repo).await;

    let before = loc.snapshot_refs(&runner).await.unwrap();
    let started = repo
        .command(["rebase", "-i", "main"])
        .env("GIT_SEQUENCE_EDITOR", "sed -i -e s/^pick/edit/")
        .output()
        .unwrap();
    assert!(
        started.status.success(),
        "{}",
        String::from_utf8_lossy(&started.stderr)
    );
    assert_eq!(loc.op_state(), OpState::Rebase, "stopped at the edit");
    let after = loc.snapshot_refs(&runner).await.unwrap();
    loc.journal_change("rebase onto main", before, after, Restore::Worktree)
        .unwrap();

    // Some unrelated work in progress, put away at the stop.
    std::fs::write(repo.path().join("a.txt"), "wip\n").unwrap();
    let before = loc.snapshot_refs(&runner).await.unwrap();
    repo.git(["stash", "push", "-m", "my wip"]);
    let after = loc.snapshot_refs(&runner).await.unwrap();
    loc.journal_change("stash", before, after, Restore::Worktree)
        .unwrap();
    let stash = repo.git(["rev-parse", "refs/stash"]);

    step(
        &repo,
        &loc,
        &runner,
        "finish the rebase",
        &["-c", "core.editor=true", "rebase", "--continue"],
    )
    .await;
    assert_eq!(loc.op_state(), OpState::Clean);

    loc.undo_step(&runner, true).await.unwrap();
    assert_eq!(
        repo.git(["rev-parse", "refs/stash"]),
        stash,
        "the stash made at the stop is still there"
    );
}

/// A merge that stops moves no ref and is never journaled, so a branch made at its stop must
/// not become a start the merge commit is folded into.
#[tokio::test]
async fn a_merge_commit_is_not_folded_into_a_branch_made_at_the_stop() {
    let repo = TestRepo::new().write("a.txt", "base\n").commit("base");
    repo.git(["checkout", "-q", "-b", "side"]);
    let repo = repo.write("a.txt", "side\n").commit("side a");
    repo.git(["checkout", "-q", "main"]);
    let repo = repo.write("a.txt", "main\n").commit("main a");
    let (runner, loc) = open(&repo).await;

    let before = loc.snapshot_refs(&runner).await.unwrap();
    let merged = repo.command(["merge", "side"]).output().unwrap();
    assert!(!merged.status.success());
    let after = loc.snapshot_refs(&runner).await.unwrap();
    loc.journal_change("merge side", before, after, Restore::Worktree)
        .unwrap();

    let before = loc.snapshot_refs(&runner).await.unwrap();
    repo.git(["branch", "keep"]);
    let after = loc.snapshot_refs(&runner).await.unwrap();
    loc.journal_change("create branch keep", before, after, Restore::Worktree)
        .unwrap();

    std::fs::write(repo.path().join("a.txt"), "both\n").unwrap();
    repo.git(["add", "a.txt"]);
    let before = loc
        .snapshot_refs(&runner)
        .await
        .unwrap()
        .without_remote_tracking();
    repo.git(["commit", "-q", "--no-edit"]);
    let after = loc
        .snapshot_refs(&runner)
        .await
        .unwrap()
        .without_remote_tracking();
    loc.journal_change("commit", before, after, Restore::KeepChanges)
        .unwrap();

    let journal = Journal::load(&loc);
    let labels: Vec<&str> = journal.entries.iter().map(|e| e.label.as_str()).collect();
    assert_eq!(labels, ["create branch keep", "commit"]);
}

/// The rebase this was written for: stopped at an `edit`, the commit amended there, then
/// continued. One undo puts the branch back where it was, on the branch.
#[tokio::test]
async fn undoing_a_rebase_amended_at_an_edit_stop_is_one_step() {
    let repo = TestRepo::new().write("a.txt", "base\n").commit("base");
    repo.git(["checkout", "-q", "-b", "feature"]);
    let repo = repo.write("f.txt", "feature\n").commit("the feature");
    let tip = repo.git(["rev-parse", "HEAD"]).trim().to_owned();
    repo.git(["checkout", "-q", "main"]);
    let repo = repo.write("t.txt", "trunk\n").commit("the trunk");
    repo.git(["checkout", "-q", "feature"]);
    let (runner, loc) = open(&repo).await;

    let before = loc.snapshot_refs(&runner).await.unwrap();
    let started = repo
        .command(["rebase", "-i", "main"])
        .env("GIT_SEQUENCE_EDITOR", "sed -i -e s/^pick/edit/")
        .output()
        .unwrap();
    assert!(started.status.success());
    let after = loc.snapshot_refs(&runner).await.unwrap();
    loc.journal_change("rebase onto main", before, after, Restore::Worktree)
        .unwrap();
    let repo = repo.write("f.txt", "feature, amended\n");
    repo.git(["add", "f.txt"]);
    step(
        &repo,
        &loc,
        &runner,
        "amend the commit",
        &["commit", "-q", "--amend", "--no-edit"],
    )
    .await;
    step(
        &repo,
        &loc,
        &runner,
        "finish the rebase",
        &["-c", "core.editor=true", "rebase", "--continue"],
    )
    .await;
    assert_eq!(loc.op_state(), OpState::Clean);

    let said = loc.undo_step(&runner, true).await.unwrap();

    assert_eq!(said, "undid rebase onto main");
    assert_eq!(
        repo.git(["symbolic-ref", "--short", "HEAD"]).trim(),
        "feature"
    );
    assert_eq!(repo.git(["rev-parse", "HEAD"]).trim(), tip);
}

/// With `rebase.updateRefs` set (or the CLI's `--update-refs`), a branch pointing inside the
/// rebased range moves with it when the rebase finishes. That move is the rebase's own, and one
/// undo puts both back.
#[tokio::test]
async fn undoing_a_rebase_puts_back_the_branches_it_carried_along() {
    let (repo, trunk, tip) = rebase_that_stops();
    repo.git(["branch", "stacked", "HEAD"]);
    let (runner, loc) = open(&repo).await;
    let before = loc.snapshot_refs(&runner).await.unwrap();
    let started = repo
        .command(["rebase", "--update-refs", &trunk])
        .output()
        .unwrap();
    assert!(
        !started.status.success(),
        "the rebase stops on the conflict"
    );
    let after = loc.snapshot_refs(&runner).await.unwrap();
    loc.journal_change(
        &format!("rebase onto {trunk}"),
        before,
        after,
        Restore::Worktree,
    )
    .unwrap();
    std::fs::write(repo.path().join("a.txt"), "both\n").unwrap();
    repo.git(["add", "a.txt"]);
    step(
        &repo,
        &loc,
        &runner,
        "finish the rebase",
        &["-c", "core.editor=true", "rebase", "--continue"],
    )
    .await;
    assert_ne!(
        repo.git(["rev-parse", "stacked"]).trim(),
        tip,
        "carried along"
    );

    let said = loc.undo_step(&runner, true).await.unwrap();

    assert_eq!(said, format!("undid rebase onto {trunk}"));
    assert_eq!(
        repo.git(["symbolic-ref", "--short", "HEAD"]).trim(),
        "feature"
    );
    assert_eq!(repo.git(["rev-parse", "feature"]).trim(), tip);
    assert_eq!(repo.git(["rev-parse", "stacked"]).trim(), tip);
}

/// The same with the carried branch half way down the range, and the stop a conflict: the undo
/// is one clean step, on the branch, at its old tip.
#[tokio::test]
async fn undoing_an_update_refs_rebase_that_stopped_is_one_clean_step() {
    let repo = TestRepo::new().write("a.txt", "base\n").commit("base");
    repo.git(["checkout", "-q", "-b", "feature"]);
    let repo = repo.write("p.txt", "part\n").commit("part one");
    repo.git(["branch", "part1"]);
    let repo = repo.write("a.txt", "feature\n").commit("the feature's a");
    let tip = repo.git(["rev-parse", "HEAD"]);
    repo.git(["checkout", "-q", "main"]);
    let repo = repo.write("a.txt", "trunk\n").commit("the trunk's a");
    repo.git(["checkout", "-q", "feature"]);
    let (runner, loc) = open(&repo).await;
    let before = loc.snapshot_refs(&runner).await.unwrap();
    let started = repo
        .command(["rebase", "--update-refs", "main"])
        .output()
        .unwrap();
    assert!(!started.status.success(), "stops on the conflict");
    let after = loc.snapshot_refs(&runner).await.unwrap();
    loc.journal_change("rebase onto main", before, after, Restore::Worktree)
        .unwrap();
    std::fs::write(repo.path().join("a.txt"), "both\n").unwrap();
    repo.git(["add", "a.txt"]);
    step(
        &repo,
        &loc,
        &runner,
        "finish the rebase",
        &["-c", "core.editor=true", "rebase", "--continue"],
    )
    .await;

    loc.undo_step(&runner, true).await.unwrap();

    assert_eq!(repo.git(["rev-parse", "HEAD"]), tip);
    assert_eq!(
        repo.git(["symbolic-ref", "--short", "HEAD"]).trim(),
        "feature"
    );
    assert_eq!(repo.git(["status", "--short"]), "");
}

/// Commits `a.txt` alone with `b.txt` edited beside it, journaled as the window journals a
/// commit. Returns the base and the commit.
async fn commit_beside_other_work(
    repo: &TestRepo,
    runner: &GitRunner,
    loc: &RepoLocation,
) -> (String, String) {
    let base = repo.git(["rev-parse", "HEAD"]);
    std::fs::write(repo.path().join("a.txt"), "committed\n").unwrap();
    std::fs::write(repo.path().join("b.txt"), "still being written\n").unwrap();
    repo.git(["add", "a.txt"]);
    let before = loc.snapshot_refs(runner).await.unwrap();
    repo.git(["commit", "--quiet", "-m", "a alone"]);
    let after = loc.snapshot_refs(runner).await.unwrap();
    loc.journal_change("commit", before, after, Restore::KeepChanges)
        .unwrap();
    (base, repo.git(["rev-parse", "HEAD"]))
}

/// A commit made with other work about, undone and redone. Undoing it left that work alone,
/// and redoing it was refused over the same work: a hard reset would have written over it.
#[tokio::test]
async fn a_commit_undone_beside_other_work_is_redone_and_the_work_is_left() {
    let repo = TestRepo::new()
        .write("a.txt", "1\n")
        .write("b.txt", "1\n")
        .commit("base");
    let (runner, loc) = open(&repo).await;
    let (base, commit) = commit_beside_other_work(&repo, &runner, &loc).await;

    loc.undo_step(&runner, true).await.expect("undo applies");
    assert_eq!(repo.git(["rev-parse", "HEAD"]), base);
    assert_eq!(repo.git(["status", "--porcelain"]), "M  a.txt\n M b.txt");

    let said = loc.undo_step(&runner, false).await.expect("redo applies");
    assert!(said.contains("redid"), "{said}");
    assert_eq!(repo.git(["rev-parse", "HEAD"]), commit);
    assert_eq!(repo.git(["status", "--porcelain"]), "M b.txt");
    assert_eq!(
        std::fs::read_to_string(repo.path().join("b.txt")).unwrap(),
        "still being written\n"
    );
}

/// Unstaged after the undo, the commit's change is on disk and nowhere in the index. Redone,
/// it is the commit again and nothing is left over, staged or not.
#[tokio::test]
async fn a_commit_undone_and_unstaged_is_redone_clean() {
    let repo = TestRepo::new()
        .write("a.txt", "1\n")
        .write("b.txt", "1\n")
        .commit("base");
    let (runner, loc) = open(&repo).await;
    std::fs::write(repo.path().join("a.txt"), "committed\n").unwrap();
    let before = loc.snapshot_refs(&runner).await.unwrap();
    repo.git(["commit", "--quiet", "-am", "a"]);
    let after = loc.snapshot_refs(&runner).await.unwrap();
    loc.journal_change("commit", before, after, Restore::KeepChanges)
        .unwrap();
    let commit = repo.git(["rev-parse", "HEAD"]);

    loc.undo_step(&runner, true).await.unwrap();
    repo.git(["reset", "--quiet"]);
    loc.undo_step(&runner, false).await.expect("redo applies");

    assert_eq!(repo.git(["rev-parse", "HEAD"]), commit);
    assert_eq!(repo.git(["status", "--porcelain"]), "");
}

/// Undoing a deleted branch that nothing has checked out puts a ref back and touches no file,
/// so work in the worktree has nothing to fear from it. It was refused over that work, and the
/// cleanup sheet's undo with it.
#[tokio::test]
async fn a_deleted_branch_comes_back_beside_work_in_the_worktree() {
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    repo.git(["branch", "doomed"]);
    let (runner, loc) = open(&repo).await;
    let head = repo.git(["rev-parse", "HEAD"]);
    let before = loc.snapshot_refs(&runner).await.unwrap();
    loc.branch_delete(&runner, "doomed", true).await.unwrap();
    let after = loc.snapshot_refs(&runner).await.unwrap();
    loc.journal_change("delete doomed", before, after, Restore::Worktree)
        .unwrap();
    std::fs::write(repo.path().join("a.txt"), "being written\n").unwrap();

    loc.undo_step(&runner, true).await.expect("undo applies");
    assert_eq!(repo.git(["rev-parse", "doomed"]), head);
    loc.undo_step(&runner, false).await.expect("redo applies");
    assert_eq!(repo.git(["branch", "--list", "doomed"]), "");

    assert_eq!(repo.git(["rev-parse", "HEAD"]), head);
    assert_eq!(
        std::fs::read_to_string(repo.path().join("a.txt")).unwrap(),
        "being written\n"
    );
}

/// HEAD staying put is not enough while a merge is under way: its conflicts are in the
/// worktree, and undoing the pull that started it is still refused over them.
#[tokio::test]
async fn a_pull_stopped_on_a_conflict_is_still_refused_over_its_conflicts() {
    let repo = TestRepo::new().write("a.txt", "base\n").commit("base");
    repo.git(["checkout", "-q", "-b", "theirs"]);
    let repo = repo.write("a.txt", "theirs\n").commit("their a");
    let theirs = repo.git(["rev-parse", "HEAD"]);
    repo.git(["checkout", "-q", "main"]);
    repo.git(["branch", "-D", "theirs"]);
    let repo = repo.write("a.txt", "mine\n").commit("my a");
    let (runner, loc) = open(&repo).await;
    let before = loc.snapshot_refs(&runner).await.unwrap();
    repo.git(["update-ref", "refs/remotes/origin/main", &theirs]);
    let merged = repo
        .command(["merge", "refs/remotes/origin/main"])
        .output()
        .unwrap();
    assert!(!merged.status.success(), "the merge stops");
    let after = loc.snapshot_refs(&runner).await.unwrap();
    loc.journal_change("pull", before, after, Restore::Worktree)
        .unwrap();

    let refused = loc.undo_step(&runner, true).await.unwrap_err();
    assert_eq!(refused.code(), "refused", "{refused}");
    assert_eq!(repo.git(["rev-parse", "refs/remotes/origin/main"]), theirs);
}

// Before the first commit HEAD names a branch with nothing in it, and there is no checking
// out a branch that does not exist: undo answered "pathspec 'main' did not match any file(s)
// known to git". With a file staged it said "commit or stash them first" instead, though it
// writes no file, and git stashes nothing before a first commit.
#[tokio::test]
async fn a_branch_named_before_the_first_commit_can_be_undone_and_redone() {
    let repo = TestRepo::new();
    std::fs::write(repo.path().join("a.txt"), "one\n").unwrap();
    repo.git(["add", "a.txt"]);
    std::fs::write(repo.path().join("b.txt"), "two\n").unwrap();
    let (runner, loc) = open(&repo).await;
    let before = loc.snapshot_refs(&runner).await.unwrap();
    repo.git(["checkout", "--quiet", "-b", "dev"]);
    let after = loc.snapshot_refs(&runner).await.unwrap();
    loc.journal_change("create branch dev", before, after, Restore::Worktree)
        .unwrap();

    let said = loc.undo_step(&runner, true).await.unwrap();
    assert_eq!(said, "undid create branch dev");
    assert_eq!(repo.git(["symbolic-ref", "HEAD"]), "refs/heads/main");
    assert_eq!(repo.git(["diff", "--cached", "--name-only"]), "a.txt");
    assert!(repo.path().join("b.txt").exists());

    loc.undo_step(&runner, false).await.unwrap();
    assert_eq!(repo.git(["symbolic-ref", "HEAD"]), "refs/heads/dev");
    assert_eq!(repo.git(["diff", "--cached", "--name-only"]), "a.txt");
}

/// A pull into a new repository undone left HEAD on the unborn branch with every file it
/// brought still staged, for the next commit to take.
#[tokio::test]
async fn a_pull_into_a_new_repository_undone_takes_its_files_away() {
    let theirs = TestRepo::new().write("t.txt", "theirs\n").commit("theirs");
    let repo = TestRepo::new();
    let (runner, loc) = open(&repo).await;
    let before = loc.snapshot_refs(&runner).await.unwrap();
    repo.git(["pull", "-q", theirs.path().to_str().unwrap(), "main"]);
    let after = loc.snapshot_refs(&runner).await.unwrap();
    loc.journal_change("pull", before, after, Restore::Worktree)
        .unwrap();

    loc.undo_step(&runner, true).await.unwrap();

    assert_eq!(repo.git(["symbolic-ref", "HEAD"]), "refs/heads/main");
    assert_eq!(repo.git(["ls-files"]), "", "nothing staged");
    assert!(!repo.path().join("t.txt").exists());

    loc.undo_step(&runner, false).await.unwrap();
    assert_eq!(repo.git(["log", "--format=%s"]), "theirs");
    assert_eq!(repo.git(["status", "--porcelain"]), "", "redone whole");
}

/// Checking a branch out from an orphan one and undoing it left the branch's files staged on
/// the orphan beside the one file that had been staged there.
#[tokio::test]
async fn a_checkout_from_an_orphan_branch_undone_keeps_only_what_was_staged_there() {
    let repo = TestRepo::new().write("m.txt", "main\n").commit("main");
    repo.git(["checkout", "-q", "--orphan", "lone"]);
    repo.git(["rm", "-rq", "--cached", "."]);
    std::fs::remove_file(repo.path().join("m.txt")).unwrap();
    std::fs::write(repo.path().join("o.txt"), "mine\n").unwrap();
    repo.git(["add", "o.txt"]);
    let (runner, loc) = open(&repo).await;
    step(
        &repo,
        &loc,
        &runner,
        "checkout main",
        &["checkout", "-q", "main"],
    )
    .await;

    loc.undo_step(&runner, true).await.unwrap();

    assert_eq!(repo.git(["symbolic-ref", "HEAD"]), "refs/heads/lone");
    assert_eq!(repo.git(["ls-files"]), "o.txt");
    assert!(!repo.path().join("m.txt").exists());
    assert!(repo.path().join("o.txt").exists());
}

/// What was staged on the branch with no commit is what an undo back to it leaves: files the
/// step's commit holds too, staged there before it, are not the step's to take away. git's
/// own `checkout --orphan` keeps every file staged, and undoing the checkout of main from
/// there took them all off the disk.
#[tokio::test]
async fn a_checkout_from_a_fresh_orphan_branch_undone_keeps_every_file_it_had_staged() {
    let repo = TestRepo::new()
        .write("m.txt", "main\n")
        .write("d/x", "x\n")
        .commit("main");
    repo.git(["checkout", "-q", "--orphan", "lone"]);
    let (runner, loc) = open(&repo).await;
    step(
        &repo,
        &loc,
        &runner,
        "checkout main",
        &["checkout", "-q", "main"],
    )
    .await;

    loc.undo_step(&runner, true).await.unwrap();

    assert_eq!(repo.git(["symbolic-ref", "HEAD"]), "refs/heads/lone");
    assert_eq!(repo.git(["ls-files"]), "d/x\nm.txt");
    assert!(repo.path().join("m.txt").exists());
    assert!(repo.path().join("d/x").exists());
}

/// A soft reset from a branch with no commit to one that holds some of what was staged: the
/// undo took those off the disk and out of the index, keeping only what the commit lacked.
#[tokio::test]
async fn a_soft_reset_from_a_branch_with_no_commit_undone_keeps_what_was_staged() {
    let repo = TestRepo::new()
        .write("b", "b\n")
        .write("d/a", "a\n")
        .commit("main");
    repo.git(["checkout", "-q", "--orphan", "fresh"]);
    std::fs::write(repo.path().join("e"), "e\n").unwrap();
    repo.git(["add", "e"]);
    let (runner, loc) = open(&repo).await;
    step(
        &repo,
        &loc,
        &runner,
        "reset fresh to main",
        &["reset", "-q", "--soft", "main"],
    )
    .await;

    loc.undo_step(&runner, true).await.unwrap();

    assert_eq!(repo.git(["symbolic-ref", "HEAD"]), "refs/heads/fresh");
    assert_eq!(repo.git(["ls-files"]), "b\nd/a\ne");
    for file in ["b", "d/a", "e"] {
        assert!(repo.path().join(file).exists(), "{file}");
    }
}

/// Back to a branch with no commit, the undo writes what was staged there, and an ignored file
/// standing where one of those goes is the only copy of what it holds: it was written over.
#[tokio::test]
async fn an_undo_onto_a_branch_with_no_commit_does_not_write_over_an_ignored_file() {
    let repo = TestRepo::new().write("base.txt", "base\n").commit("base");
    repo.git(["checkout", "-q", "--orphan", "fresh"]);
    repo.git(["rm", "-rq", "--cached", "."]);
    std::fs::remove_file(repo.path().join("base.txt")).unwrap();
    std::fs::write(repo.path().join("notes.txt"), "mine\n").unwrap();
    repo.git(["add", "notes.txt"]);
    let (runner, loc) = open(&repo).await;
    step(
        &repo,
        &loc,
        &runner,
        "reset fresh to main",
        &["reset", "-q", "--hard", "main"],
    )
    .await;
    std::fs::write(repo.path().join(".git/info/exclude"), "notes.txt\n").unwrap();
    std::fs::write(repo.path().join("notes.txt"), "precious\n").unwrap();

    assert!(loc.undo_step(&runner, true).await.is_err());

    assert_eq!(read(&repo, "notes.txt"), "precious\n");
    assert_eq!(
        repo.git(["rev-parse", "HEAD"]),
        repo.git(["rev-parse", "main"])
    );
}

/// Nor where a submodule is checked out: the file it puts there took the folder, and every
/// edit in it, as an undo onto a commit is refused for.
#[tokio::test]
async fn an_undo_onto_a_branch_with_no_commit_does_not_take_a_submodule_s_folder() {
    let module = TestRepo::new().write("s.txt", "s\n").commit("module");
    let repo = TestRepo::new().write("base.txt", "base\n").commit("base");
    repo.git([
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "add",
        "-q",
        module.path().to_str().unwrap(),
        "sub",
    ]);
    let repo = repo.commit("adds sub");
    repo.git(["checkout", "-q", "--orphan", "fresh"]);
    repo.git(["rm", "-rq", "--cached", "."]);
    std::fs::remove_dir_all(repo.path().join("sub")).unwrap();
    std::fs::remove_file(repo.path().join(".gitmodules")).unwrap();
    std::fs::remove_file(repo.path().join("base.txt")).unwrap();
    std::fs::write(repo.path().join("sub"), "a plain file\n").unwrap();
    repo.git(["add", "sub"]);
    let (runner, loc) = open(&repo).await;
    step(
        &repo,
        &loc,
        &runner,
        "reset fresh to main",
        &["reset", "-q", "--hard", "main"],
    )
    .await;
    repo.git([
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "update",
        "-q",
        "--init",
    ]);
    std::fs::write(repo.path().join("sub/s.txt"), "s, edited\n").unwrap();

    assert!(loc.undo_step(&runner, true).await.is_err());

    assert_eq!(read(&repo, "sub/s.txt"), "s, edited\n");
}

/// Taking those files away loses an edit made to one since, so the undo is refused then,
/// with nothing moved.
#[tokio::test]
async fn a_pull_into_a_new_repository_is_not_undone_over_an_edit_to_what_it_brought() {
    let theirs = TestRepo::new().write("t.txt", "theirs\n").commit("theirs");
    let repo = TestRepo::new();
    let (runner, loc) = open(&repo).await;
    let before = loc.snapshot_refs(&runner).await.unwrap();
    repo.git(["pull", "-q", theirs.path().to_str().unwrap(), "main"]);
    let after = loc.snapshot_refs(&runner).await.unwrap();
    loc.journal_change("pull", before, after, Restore::Worktree)
        .unwrap();
    let tip = repo.git(["rev-parse", "HEAD"]);
    std::fs::write(repo.path().join("t.txt"), "edited\n").unwrap();

    assert!(loc.undo_step(&runner, true).await.is_err());

    assert_eq!(repo.git(["rev-parse", "HEAD"]), tip);
    assert_eq!(
        std::fs::read_to_string(repo.path().join("t.txt")).unwrap(),
        "edited\n"
    );
}

#[tokio::test]
async fn the_first_commit_can_be_undone_and_its_files_stay_staged() {
    let repo = TestRepo::new();
    std::fs::write(repo.path().join("a.txt"), "one\n").unwrap();
    repo.git(["add", "a.txt"]);
    let (runner, loc) = open(&repo).await;
    let before = loc.snapshot_refs(&runner).await.unwrap();
    loc.commit(
        &runner,
        &CommitOpts {
            message: "first".to_owned(),
            ..CommitOpts::default()
        },
    )
    .await
    .unwrap();
    let after = loc.snapshot_refs(&runner).await.unwrap();
    loc.journal_change("commit", before, after, Restore::KeepChanges)
        .unwrap();

    let said = loc.undo_step(&runner, true).await.unwrap();

    assert_eq!(said, "undid commit");
    assert_eq!(repo.git(["symbolic-ref", "HEAD"]), "refs/heads/main");
    let born = repo
        .command(["rev-parse", "--verify", "--quiet", "HEAD"])
        .status()
        .unwrap();
    assert!(!born.success(), "main has no commit again");
    assert_eq!(repo.git(["diff", "--cached", "--name-only"]), "a.txt");
    assert_eq!(
        std::fs::read_to_string(repo.path().join("a.txt")).unwrap(),
        "one\n"
    );

    loc.undo_step(&runner, false).await.unwrap();
    assert_eq!(repo.git(["log", "--format=%s"]), "first");
    assert_eq!(repo.git(["status", "--porcelain"]), "");
}

/// A journal written before the stash was left out of snapshots still names `refs/stash` in
/// a pull's entry, where git's autostash left it. Undoing the pull takes the branch back and
/// leaves the stash, which holds work that is nowhere else.
#[tokio::test]
async fn an_older_entry_that_names_the_stash_leaves_the_stash_alone() {
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    let base = repo.git(["rev-parse", "HEAD"]);
    let (runner, loc) = open(&repo).await;
    let before = loc.snapshot_refs(&runner).await.unwrap();
    let repo = repo.write("a.txt", "2\n").commit("pulled");
    std::fs::write(repo.path().join("b.txt"), "kept aside\n").unwrap();
    repo.git(["stash", "push", "--include-untracked"]);
    let mut after = loc.snapshot_refs(&runner).await.unwrap();
    after.refs.insert(
        "refs/stash".to_owned(),
        repo.git(["rev-parse", "refs/stash"]),
    );
    loc.journal_change("pull", before, after, Restore::Worktree)
        .unwrap();

    loc.undo_step(&runner, true).await.expect("undo applies");

    assert_eq!(repo.git(["rev-parse", "HEAD"]), base);
    assert_eq!(repo.git(["stash", "list"]).lines().count(), 1);
}

/// Discarded after the undo, the commit's change is in neither the index nor the files, which
/// hold the commit before it again. Redone, the commit came back with its own change staged in
/// reverse, and the next commit would have quietly taken it out. Its files come back with it,
/// and work in the others stays as it was, staged and not.
#[tokio::test]
async fn a_commit_undone_and_discarded_is_redone_with_its_files() {
    let repo = TestRepo::new()
        .write("a.txt", "1\n")
        .write("b.txt", "1\n")
        .commit("base");
    let (runner, loc) = open(&repo).await;
    std::fs::write(repo.path().join("a.txt"), "committed\n").unwrap();
    let before = loc.snapshot_refs(&runner).await.unwrap();
    repo.git(["commit", "--quiet", "-am", "a"]);
    let after = loc.snapshot_refs(&runner).await.unwrap();
    loc.journal_change("commit", before, after, Restore::KeepChanges)
        .unwrap();
    let commit = repo.git(["rev-parse", "HEAD"]);

    loc.undo_step(&runner, true).await.unwrap();
    repo.git(["checkout", "HEAD", "--", "a.txt"]);
    std::fs::write(repo.path().join("b.txt"), "b staged\n").unwrap();
    repo.git(["add", "b.txt"]);
    std::fs::write(repo.path().join("b.txt"), "b edited\n").unwrap();
    loc.undo_step(&runner, false).await.expect("redo applies");

    assert_eq!(repo.git(["rev-parse", "HEAD"]), commit);
    assert_eq!(repo.git(["status", "--porcelain"]), "MM b.txt");
    assert_eq!(
        std::fs::read_to_string(repo.path().join("a.txt")).unwrap(),
        "committed\n"
    );
    assert_eq!(repo.git(["show", ":b.txt"]), "b staged");
    assert_eq!(
        std::fs::read_to_string(repo.path().join("b.txt")).unwrap(),
        "b edited\n"
    );
}

/// Asking whether the files can be carried takes the index lock as writing them does, and a
/// `git status` from the window's watcher holds it for a moment. That moment was read as work
/// in the way, and the undo was refused with "commit or stash them first".
#[tokio::test]
async fn an_index_held_for_a_moment_does_not_refuse_the_carry() {
    let repo = TestRepo::new()
        .write("a.txt", "1\n")
        .write("w.txt", "w\n")
        .commit("base");
    let trunk = repo.git(["rev-parse", "--abbrev-ref", "HEAD"]);
    repo.git(["checkout", "-q", "-b", "side"]);
    let repo = repo.write("a.txt", "1 from the side\n").commit("side");
    repo.git(["checkout", "-q", &trunk]);
    let (runner, loc) = open(&repo).await;
    let before = loc.snapshot_refs(&runner).await.unwrap();
    repo.git(["merge", "-q", "--no-ff", "-m", "merge the side", "side"]);
    let after = loc.snapshot_refs(&runner).await.unwrap();
    std::fs::write(repo.path().join("w.txt"), "w edited\n").unwrap();

    let lock = repo.path().join(".git/index.lock");
    std::fs::write(&lock, "").unwrap();
    let held = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(60));
        std::fs::remove_file(lock).unwrap();
    });
    let undone = loc
        .restore_refs(&runner, &before, &after, Restore::Worktree, "undo")
        .await;
    held.join().unwrap();

    undone.expect("the undo waits out the lock");
    assert_eq!(
        std::fs::read_to_string(repo.path().join("a.txt")).unwrap(),
        "1\n"
    );
    assert_eq!(
        std::fs::read_to_string(repo.path().join("w.txt")).unwrap(),
        "w edited\n"
    );
}

/// A clone of an empty repository already follows the remote's branch before it has a commit:
/// git writes `branch.main.remote` and `.merge` for it. Undoing the first commit deleted the
/// ref and every setting with it, so the next push answered "has no upstream branch". Redone,
/// the settings are the ones it had, once each.
#[tokio::test]
async fn the_first_commit_undone_in_a_clone_still_follows_the_remote() {
    let repo = TestRepo::new();
    repo.git(["config", "branch.main.remote", "origin"]);
    repo.git(["config", "branch.main.merge", "refs/heads/main"]);
    std::fs::write(repo.path().join("a.txt"), "one\n").unwrap();
    repo.git(["add", "a.txt"]);
    let (runner, loc) = open(&repo).await;
    let before = loc.snapshot_refs(&runner).await.unwrap();
    repo.git(["commit", "--quiet", "-m", "first"]);
    let after = loc.snapshot_refs(&runner).await.unwrap();
    loc.journal_change("commit", before, after, Restore::KeepChanges)
        .unwrap();
    let settings = |repo: &TestRepo| repo.git(["config", "--get-regexp", r"^branch\.main\."]);
    let followed = settings(&repo);

    loc.undo_step(&runner, true).await.expect("undo applies");
    assert_eq!(settings(&repo), followed);
    loc.undo_step(&runner, false).await.expect("redo applies");
    assert_eq!(settings(&repo), followed);
}

/// A working tree rebasing a branch shows as detached in `git worktree list`, but the branch is
/// its: `rebase --continue` writes it at the end. Undo deleted it from under the rebase, which
/// then failed on the ref and left its commits on a detached HEAD. git's own `branch -f`
/// refuses the same move.
#[tokio::test]
async fn undo_refuses_to_take_away_a_branch_another_working_tree_is_rebasing() {
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    repo.git(["checkout", "-q", "-b", "scratch"]);
    let repo = repo.write("a.txt", "on spike\n").commit("spike");
    let spike = repo.git(["rev-parse", "HEAD"]);
    repo.git(["checkout", "-q", "main"]);
    repo.git(["branch", "-D", "scratch"]);
    let repo = repo.write("a.txt", "on main\n").commit("main");
    let (runner, loc) = open(&repo).await;
    let before = loc.snapshot_refs(&runner).await.unwrap();
    repo.git(["branch", "spike", &spike]);
    let after = loc.snapshot_refs(&runner).await.unwrap();
    loc.journal_change("create branch spike", before, after, Restore::Worktree)
        .unwrap();
    let holder = tempfile::tempdir().unwrap();
    let tree = holder.path().join("spike");
    repo.git(["worktree", "add", "-q", tree.to_str().unwrap(), "spike"]);
    let stopped = repo
        .command(["-C", tree.to_str().unwrap(), "rebase", "main"])
        .output()
        .unwrap();
    assert!(
        !stopped.status.success(),
        "the rebase stops on its conflict"
    );

    let refused = loc.undo_step(&runner, true).await.unwrap_err().to_string();

    assert!(refused.contains("spike"), "says which branch: {refused}");
    assert_eq!(repo.git(["rev-parse", "spike"]), spike);
}

/// Another program can write a branch's settings while a rebase is stopped, as an editor
/// remembering what the branch was based on does. The stop and the Continue no longer met,
/// and Undo stepped back through the rebase one half at a time again.
#[tokio::test]
async fn a_setting_written_at_the_stop_still_undoes_the_rebase_in_one_step() {
    let (repo, trunk, tip) = rebase_that_stops();
    let (runner, loc) = open(&repo).await;
    start_rebase(&repo, &loc, &runner, &trunk).await;
    repo.git(["config", "branch.feature.vscode-merge-base", &trunk]);
    std::fs::write(repo.path().join("a.txt"), "both\n").unwrap();
    repo.git(["add", "a.txt"]);
    step(
        &repo,
        &loc,
        &runner,
        "finish the rebase",
        &["-c", "core.editor=true", "rebase", "--continue"],
    )
    .await;

    let said = loc.undo_step(&runner, true).await.unwrap();

    assert_eq!(said, format!("undid rebase onto {trunk}"));
    assert_eq!(repo.git(["rev-parse", "HEAD"]).trim(), tip);
}

/// A stash popped into a conflict leaves unmerged files and no operation under way. Bringing
/// back a deleted branch touches none of them, and comes back without asking for them to be
/// resolved first.
#[tokio::test]
async fn a_deleted_branch_comes_back_beside_a_stash_that_stopped_on_a_conflict() {
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    repo.git(["branch", "doomed"]);
    let doomed = repo.git(["rev-parse", "doomed"]);
    std::fs::write(repo.path().join("a.txt"), "stashed\n").unwrap();
    repo.git(["stash", "push", "--quiet"]);
    let repo = repo.write("a.txt", "committed\n").commit("meanwhile");
    let popped = repo.command(["stash", "pop"]).output().unwrap();
    assert!(!popped.status.success(), "the pop stops on its conflict");
    let (runner, loc) = open(&repo).await;
    let before = loc.snapshot_refs(&runner).await.unwrap();
    loc.branch_delete(&runner, "doomed", true).await.unwrap();
    let after = loc.snapshot_refs(&runner).await.unwrap();
    loc.journal_change("delete doomed", before, after, Restore::Worktree)
        .unwrap();
    let conflicted = repo.git(["status", "--porcelain"]);

    loc.undo_step(&runner, true).await.expect("undo applies");

    assert_eq!(repo.git(["rev-parse", "doomed"]), doomed);
    assert_eq!(repo.git(["status", "--porcelain"]), conflicted);
}

/// Commits `files` as the commit box does, journaled as it journals one.
async fn journaled_commit(
    repo: &TestRepo,
    loc: &RepoLocation,
    runner: &GitRunner,
    files: &[(&str, &str)],
) {
    for (path, text) in files {
        std::fs::write(repo.path().join(path), text).unwrap();
        repo.git(["add", path]);
    }
    let before = loc.snapshot_refs(runner).await.unwrap();
    loc.commit(
        runner,
        &CommitOpts {
            message: "the commit".to_owned(),
            ..CommitOpts::default()
        },
    )
    .await
    .unwrap();
    let after = loc.snapshot_refs(runner).await.unwrap();
    loc.journal_change("commit", before, after, Restore::KeepChanges)
        .unwrap();
}

/// A commit undone, its file then taken out of the index, kept out of commits and edited: the
/// redo wrote the commit's copy over the edit, the only copy there was. Not ignored, it is
/// refused, as `read-tree` turns away an untracked file.
#[tokio::test]
async fn redoing_a_commit_does_not_write_over_an_ignored_file() {
    let repo = TestRepo::new().write("f", "1\n").commit("one");
    let (runner, loc) = open(&repo).await;
    journaled_commit(&repo, &loc, &runner, &[("notes.txt", "committed\n")]).await;
    loc.undo_step(&runner, true).await.unwrap();
    repo.git(["reset", "-q", "notes.txt"]);
    std::fs::write(repo.path().join(".git/info/exclude"), "notes.txt\n").unwrap();
    std::fs::write(repo.path().join("notes.txt"), "mine, newer\n").unwrap();

    assert!(loc.undo_step(&runner, false).await.is_err());

    assert_eq!(read(&repo, "notes.txt"), "mine, newer\n");
}

fn read(repo: &TestRepo, path: &str) -> String {
    std::fs::read_to_string(repo.path().join(path)).unwrap_or_default()
}

/// Undoing a commit while a merge was stopped moved the branch, then failed to check it out
/// over the conflicts: half done, and finishing the merge dropped the commit.
#[tokio::test]
async fn nothing_is_undone_while_a_merge_is_under_way() {
    let repo = TestRepo::new().write("a.txt", "base\n").commit("base");
    repo.git(["checkout", "-q", "-b", "other"]);
    let repo = repo.write("a.txt", "theirs\n").commit("theirs");
    repo.git(["checkout", "-q", "main"]);
    let repo = repo.write("a.txt", "mine\n").commit("mine");
    let (runner, loc) = open(&repo).await;
    journaled_commit(&repo, &loc, &runner, &[("b.txt", "b\n")]).await;
    let tip = repo.git(["rev-parse", "HEAD"]);
    let merged = repo.command(["merge", "other"]).output().unwrap();
    assert!(!merged.status.success(), "the merge stops");

    let refused = loc.undo_step(&runner, true).await.unwrap_err();

    assert_eq!(refused.code(), "refused", "{refused}");
    assert!(refused.to_string().contains("merge"), "{refused}");
    assert_eq!(repo.git(["rev-parse", "HEAD"]), tip);
    assert_eq!(loc.op_state(), OpState::Merge);
}

/// Undone at an edit stop, the rebase's start put the branch back and left the rebase's
/// state behind, so git went on with a rebase of a branch that had already been put back.
#[tokio::test]
async fn nothing_is_undone_at_a_rebase_stop() {
    let repo = TestRepo::new().write("a.txt", "base\n").commit("base");
    repo.git(["checkout", "-q", "-b", "feature"]);
    let repo = repo.write("f.txt", "feature\n").commit("the feature");
    repo.git(["checkout", "-q", "main"]);
    let repo = repo.write("t.txt", "trunk\n").commit("the trunk");
    repo.git(["checkout", "-q", "feature"]);
    let (runner, loc) = open(&repo).await;
    let before = loc.snapshot_refs(&runner).await.unwrap();
    let started = repo
        .command(["rebase", "-i", "main"])
        .env("GIT_SEQUENCE_EDITOR", "sed -i -e s/^pick/edit/")
        .output()
        .unwrap();
    assert!(started.status.success(), "{started:?}");
    let after = loc.snapshot_refs(&runner).await.unwrap();
    loc.journal_change("rebase onto main", before, after, Restore::Worktree)
        .unwrap();
    let at = repo.git(["rev-parse", "HEAD"]);

    let refused = loc.undo_step(&runner, true).await.unwrap_err();

    assert_eq!(refused.code(), "refused", "{refused}");
    assert!(refused.to_string().contains("rebase"), "{refused}");
    assert_eq!(repo.git(["rev-parse", "HEAD"]), at);
    assert_eq!(loc.op_state(), OpState::Rebase);
}

/// A branch made here and then checked out in a terminal was deleted from under HEAD by the
/// undo of its making, which left HEAD naming a branch that did not exist.
#[tokio::test]
async fn the_branch_checked_out_since_is_not_undone_from_under_it() {
    let repo = TestRepo::new().write("a.txt", "one\n").commit("one");
    let (runner, loc) = open(&repo).await;
    step(&repo, &loc, &runner, "create branch x", &["branch", "x"]).await;
    repo.git(["switch", "-q", "x"]);

    let refused = loc.undo_step(&runner, true).await.unwrap_err();

    assert_eq!(refused.code(), "refused", "{refused}");
    assert_eq!(repo.git(["symbolic-ref", "HEAD"]), "refs/heads/x");
    assert_eq!(
        repo.git(["rev-parse", "x"]),
        repo.git(["rev-parse", "main"])
    );
}

/// Moving HEAD elsewhere in a terminal does not stand in the way of a step that moves neither
/// HEAD nor the branch it is on.
#[tokio::test]
async fn a_tag_made_before_a_checkout_elsewhere_is_still_undone() {
    let repo = TestRepo::new().write("a.txt", "one\n").commit("one");
    repo.git(["branch", "side"]);
    let (runner, loc) = open(&repo).await;
    step(&repo, &loc, &runner, "tag v1", &["tag", "v1"]).await;
    repo.git(["switch", "-q", "side"]);

    loc.undo_step(&runner, true).await.expect("undo applies");

    assert_eq!(repo.git(["tag", "--list", "v1"]), "");
    assert_eq!(repo.git(["symbolic-ref", "HEAD"]), "refs/heads/side");
}

/// A commit undone with HEAD detached checked out its parent, which took the change out of
/// the index and the files: the one thing undoing a commit is for is to give it back.
#[tokio::test]
async fn undoing_a_commit_on_a_detached_head_gives_the_work_back() {
    let repo = TestRepo::new()
        .write("a.txt", "a\n")
        .write("other.txt", "o\n")
        .commit("parent");
    let parent = repo.git(["rev-parse", "HEAD"]);
    repo.git(["switch", "-q", "--detach"]);
    let (runner, loc) = open(&repo).await;
    journaled_commit(&repo, &loc, &runner, &[("a.txt", "mine\n")]).await;
    std::fs::write(repo.path().join("other.txt"), "o\nwip\n").unwrap();

    loc.undo_step(&runner, true).await.expect("undo applies");

    assert_eq!(repo.git(["rev-parse", "HEAD"]), parent);
    let symbolic = repo
        .command(["symbolic-ref", "-q", "HEAD"])
        .status()
        .unwrap();
    assert_eq!(symbolic.code(), Some(1), "HEAD stays detached");
    assert_eq!(read(&repo, "a.txt"), "mine\n");
    assert_eq!(repo.git(["diff", "--cached", "--name-only"]), "a.txt");
    assert_eq!(read(&repo, "other.txt"), "o\nwip\n");
}

/// git takes a 40-hex name for the branch of that name before the commit, and such branches are
/// made by mistake: an undo back to a detached HEAD landed on a branch named for its commit,
/// at that branch's commit, with that commit's files.
#[tokio::test]
async fn undoing_back_to_a_detached_head_lands_on_the_commit_not_a_branch_named_for_it() {
    let repo = TestRepo::new()
        .write("a.txt", "a\n")
        .commit("A")
        .write("a.txt", "b\n")
        .commit("B");
    let a = repo.git(["rev-parse", "HEAD~1"]);
    repo.git(["switch", "-q", "--detach", &a]);
    let (runner, loc) = open(&repo).await;
    step(
        &repo,
        &loc,
        &runner,
        "checkout main",
        &["switch", "-q", "main"],
    )
    .await;
    repo.git(["branch", &a, "main"]);

    loc.undo_step(&runner, true).await.expect("undo applies");

    let symbolic = repo
        .command(["symbolic-ref", "-q", "HEAD"])
        .status()
        .unwrap();
    assert_eq!(symbolic.code(), Some(1), "HEAD detached");
    assert_eq!(repo.git(["rev-parse", "HEAD"]), a);
    assert_eq!(read(&repo, "a.txt"), "a\n");
}

/// A file at the top named for the commit an undo goes back to made git's reset read the name
/// as both, after the files had been carried: the refs were put back and the files were not.
#[tokio::test]
async fn an_undo_carries_its_files_back_beside_a_file_named_for_its_commit() {
    let repo = TestRepo::new()
        .write("a", "a\n")
        .write("other", "o\n")
        .commit("A")
        .write("a", "b\n")
        .commit("B");
    let b = repo.git(["rev-parse", "HEAD"]);
    let (runner, loc) = open(&repo).await;
    step(
        &repo,
        &loc,
        &runner,
        "reset to A",
        &["reset", "-q", "--hard", "HEAD~1"],
    )
    .await;
    std::fs::write(repo.path().join("other"), "my edit\n").unwrap();
    std::fs::write(repo.path().join(&b), "note\n").unwrap();

    loc.undo_step(&runner, true).await.expect("undo applies");

    assert_eq!(repo.git(["rev-parse", "HEAD"]), b);
    assert_eq!(read(&repo, "a"), "b\n");
    assert_eq!(read(&repo, "other"), "my edit\n");
    assert_eq!(read(&repo, &b), "note\n");
}

/// A commit redone where its files could not be carried fell back to a soft reset, which left
/// the change discarded since staged in reverse, for the next commit to take back out.
#[tokio::test]
async fn a_commit_that_cannot_be_carried_back_is_not_redone_in_reverse() {
    let repo = TestRepo::new()
        .write("a.txt", "a\n")
        .write("b.txt", "b\n")
        .commit("parent");
    let (runner, loc) = open(&repo).await;
    journaled_commit(
        &repo,
        &loc,
        &runner,
        &[("a.txt", "A2\n"), ("b.txt", "B2\n")],
    )
    .await;
    loc.undo_step(&runner, true).await.expect("undo applies");
    repo.git(["restore", "--staged", "--worktree", "a.txt"]);
    std::fs::write(repo.path().join("b.txt"), "B3\n").unwrap();
    repo.git(["add", "b.txt"]);
    let parent = repo.git(["rev-parse", "HEAD"]);

    let refused = loc.undo_step(&runner, false).await.unwrap_err();

    assert_eq!(refused.code(), "refused", "{refused}");
    assert_eq!(repo.git(["rev-parse", "HEAD"]), parent);
    assert_eq!(read(&repo, "b.txt"), "B3\n");
    assert_eq!(repo.git(["diff", "--cached", "--name-only"]), "b.txt");
}

/// Redoing the first commit had no commit to carry from and fell back to a soft reset: a file
/// unstaged and deleted since came back staged as deleted.
#[tokio::test]
async fn the_first_commit_redone_brings_its_files_back() {
    let repo = TestRepo::new();
    let (runner, loc) = open(&repo).await;
    journaled_commit(&repo, &loc, &runner, &[("a.txt", "a\n"), ("b.txt", "b\n")]).await;
    let first = repo.git(["rev-parse", "HEAD"]);
    loc.undo_step(&runner, true).await.expect("undo applies");
    repo.git(["rm", "-q", "--cached", "b.txt"]);
    std::fs::remove_file(repo.path().join("b.txt")).unwrap();

    loc.undo_step(&runner, false).await.expect("redo applies");

    assert_eq!(repo.git(["rev-parse", "HEAD"]), first);
    assert_eq!(read(&repo, "b.txt"), "b\n");
    assert_eq!(repo.git(["status", "--porcelain"]), "");
}

/// `foo` renamed to `foo/bar` could not be undone: `foo` was made again while `foo/bar` still
/// stood where its directory had to go.
#[tokio::test]
async fn a_branch_renamed_into_its_own_directory_is_renamed_back() {
    let repo = TestRepo::new().write("a.txt", "one\n").commit("one");
    repo.git(["branch", "foo"]);
    let (runner, loc) = open(&repo).await;
    step(
        &repo,
        &loc,
        &runner,
        "rename foo",
        &["branch", "-m", "foo", "foo/bar"],
    )
    .await;

    loc.undo_step(&runner, true).await.expect("undo applies");

    assert_eq!(
        repo.git([
            "for-each-ref",
            "--format=%(refname)",
            "refs/heads/foo",
            "refs/heads/foo/"
        ]),
        "refs/heads/foo"
    );
}

/// A branch called `tags/v1` beside a tag `v1` is `heads/tags/v1` in git's short form, and
/// HEAD was put back on that, which git reads as the commit: the undo left HEAD detached.
#[tokio::test]
async fn a_branch_whose_short_name_is_ambiguous_keeps_head_on_it() {
    let repo = TestRepo::new().write("a.txt", "one\n").commit("one");
    repo.git(["tag", "v1"]);
    repo.git(["switch", "-q", "-c", "tags/v1"]);
    let (runner, loc) = open(&repo).await;
    journaled_commit(&repo, &loc, &runner, &[("a.txt", "two\n")]).await;

    loc.undo_step(&runner, true).await.expect("undo applies");

    assert_eq!(repo.git(["symbolic-ref", "HEAD"]), "refs/heads/tags/v1");
}

/// Redoing a mixed reset rewrites the index, and a staged version of a file that its working
/// copy has moved on from was in the index alone.
#[tokio::test]
async fn a_mixed_reset_is_not_redone_over_a_staged_version_kept_nowhere_else() {
    let repo = TestRepo::new().write("a.txt", "p\n").commit("p");
    let parent = repo.git(["rev-parse", "HEAD"]);
    let repo = repo.write("a.txt", "c\n").commit("c");
    let (runner, loc) = open(&repo).await;
    let before = loc.snapshot_refs(&runner).await.unwrap();
    repo.git(["reset", "-q", "--mixed", &parent]);
    let after = loc.snapshot_refs(&runner).await.unwrap();
    loc.journal_reset("reset", before, after, ResetMode::Mixed)
        .unwrap();
    loc.undo_step(&runner, true).await.expect("undo applies");
    std::fs::write(repo.path().join("a.txt"), "staged\n").unwrap();
    repo.git(["add", "a.txt"]);
    std::fs::write(repo.path().join("a.txt"), "edited since\n").unwrap();
    let staged = repo.git(["rev-parse", ":a.txt"]);

    let refused = loc.undo_step(&runner, false).await.unwrap_err();

    assert_eq!(refused.code(), "refused", "{refused}");
    assert_eq!(repo.git(["rev-parse", ":a.txt"]), staged);
}

/// A journal edited by hand, or written by a newer version, can say more were undone than it
/// holds; recording the next step panicked on it.
#[test]
fn a_journal_that_claims_more_undone_than_it_holds_still_records() {
    let mut journal = Journal {
        entries: vec![entry("one", RefSnapshot::default(), RefSnapshot::default())],
        undone: 5,
    };
    journal.record(entry("two", RefSnapshot::default(), RefSnapshot::default()));
    assert_eq!(journal.undone, 0);
    assert_eq!(
        journal.entries.last().map(|e| e.label.as_str()),
        Some("two")
    );
}

/// A rebase with `--update-refs` stopped in another working tree moves the branches it
/// lists as it ends, and git's own `branch -f` refuses them meanwhile; undo deleted one.
#[tokio::test]
async fn a_branch_another_tree_s_rebase_will_update_is_not_undone() {
    let repo = TestRepo::new().write("f.txt", "base\n").commit("base");
    repo.git(["switch", "-q", "-c", "stack"]);
    let repo = repo.write("s1.txt", "1\n").commit("s1");
    let (runner, loc) = open(&repo).await;
    step(
        &repo,
        &loc,
        &runner,
        "create branch part1",
        &["branch", "part1"],
    )
    .await;
    let part1 = repo.git(["rev-parse", "part1"]);
    let repo = repo.write("s2.txt", "2\n").commit("s2");
    repo.git(["switch", "-q", "main"]);
    let repo = repo.write("f.txt", "m\n").commit("m");
    repo.git(["switch", "-q", "--detach"]);
    let trees = tempfile::tempdir().unwrap();
    let other = trees.path().join("other");
    let other = other.to_str().unwrap();
    repo.git(["worktree", "add", "-q", other, "stack"]);
    let stopped = repo
        .command([
            "-C",
            other,
            "-c",
            "core.editor=true",
            "rebase",
            "--update-refs",
            "-x",
            "false",
            "main",
        ])
        .output()
        .unwrap();
    assert!(!stopped.status.success(), "the rebase stops at its exec");

    let refused = loc.undo_step(&runner, true).await.unwrap_err();

    assert_eq!(refused.code(), "refused", "{refused}");
    assert!(refused.to_string().contains("part1"), "{refused}");
    assert_eq!(repo.git(["rev-parse", "part1"]), part1);
}

/// Undoing a commit puts HEAD back on its branch; after a switch in a terminal, that took the
/// user off the branch they had gone to, with the commit's change staged over its files.
#[tokio::test]
async fn a_commit_is_not_undone_from_another_branch() {
    let repo = TestRepo::new().write("a.txt", "one\n").commit("one");
    repo.git(["branch", "side"]);
    let (runner, loc) = open(&repo).await;
    journaled_commit(&repo, &loc, &runner, &[("a.txt", "two\n")]).await;
    let tip = repo.git(["rev-parse", "main"]);
    repo.git(["switch", "-q", "side"]);

    let refused = loc.undo_step(&runner, true).await.unwrap_err();

    assert_eq!(refused.code(), "refused", "{refused}");
    assert_eq!(repo.git(["symbolic-ref", "HEAD"]), "refs/heads/side");
    assert_eq!(repo.git(["rev-parse", "main"]), tip);
}

/// A merge fast-forwarded, its undo stopped by a lock another git holds. The branch went back
/// and the files stayed, and every undo after it said the branch had moved.
#[tokio::test]
async fn an_undo_stopped_by_a_lock_changes_nothing_and_can_be_tried_again() {
    let repo = TestRepo::new().write("a.txt", "one\n").commit("one");
    repo.git(["checkout", "-q", "-b", "feat"]);
    let repo = repo.write("b.txt", "b\n").commit("b");
    repo.git(["checkout", "-q", "main"]);
    let (runner, loc) = open(&repo).await;
    step(&repo, &loc, &runner, "merge feat", &["merge", "-q", "feat"]).await;
    let merged = repo.git(["rev-parse", "main"]);
    let lock = repo.path().join(".git/index.lock");
    std::fs::write(&lock, "").unwrap();

    assert!(
        loc.undo_step(&runner, true).await.is_err(),
        "the lock stops it"
    );

    assert_eq!(repo.git(["rev-parse", "main"]), merged, "nothing moved");
    std::fs::remove_file(&lock).unwrap();
    loc.undo_step(&runner, true)
        .await
        .expect("tried again, it applies");
    assert_ne!(repo.git(["rev-parse", "main"]), merged);
    assert_eq!(repo.git(["status", "--porcelain"]), "");
}

/// A `HEAD.lock` a git that died left behind: `checkout` writes the other branch's files and
/// then cannot move HEAD, and the undo put its refs back over those files, staged against the
/// branch it never left.
#[tokio::test]
async fn an_undo_that_switches_branches_under_a_stale_head_lock_changes_nothing() {
    let repo = TestRepo::new().write("a.txt", "base\n").commit("base");
    repo.git(["checkout", "-q", "-b", "feature"]);
    let repo = repo
        .write("a.txt", "feature\n")
        .write("b.txt", "b\n")
        .commit("feature");
    repo.git(["checkout", "-q", "main"]);
    let (runner, loc) = open(&repo).await;
    step(
        &repo,
        &loc,
        &runner,
        "checkout feature",
        &["checkout", "-q", "feature"],
    )
    .await;
    let lock = repo.path().join(".git/HEAD.lock");
    std::fs::write(&lock, "").unwrap();

    assert!(
        loc.undo_step(&runner, true).await.is_err(),
        "the lock stops it"
    );

    assert_eq!(repo.git(["symbolic-ref", "--short", "HEAD"]), "feature");
    assert_eq!(repo.git(["status", "--porcelain"]), "", "nothing changed");
    std::fs::remove_file(&lock).unwrap();
    loc.undo_step(&runner, true)
        .await
        .expect("tried again, it applies");
    assert_eq!(repo.git(["symbolic-ref", "--short", "HEAD"]), "main");
}

/// The same in a reftable repository, where HEAD is locked with every other ref by the
/// table list's lock: the check for `HEAD.lock` saw nothing, and the undo wrote main's files
/// and index under a HEAD left on feature.
#[tokio::test]
async fn an_undo_that_switches_branches_under_a_stale_reftable_lock_changes_nothing() {
    let repo = TestRepo::new().write("a.txt", "base\n").commit("base");
    repo.git(["checkout", "-q", "-b", "feature"]);
    let repo = repo
        .write("a.txt", "feature\n")
        .write("b.txt", "b\n")
        .commit("feature");
    repo.git(["checkout", "-q", "main"]);
    repo.git(["refs", "migrate", "--ref-format=reftable"]);
    let (runner, loc) = open(&repo).await;
    step(
        &repo,
        &loc,
        &runner,
        "checkout feature",
        &["checkout", "-q", "feature"],
    )
    .await;
    let lock = repo.path().join(".git/reftable/tables.list.lock");
    std::fs::write(&lock, "").unwrap();

    assert!(loc.undo_step(&runner, true).await.is_err());

    assert_eq!(repo.git(["symbolic-ref", "--short", "HEAD"]), "feature");
    assert_eq!(repo.git(["status", "--porcelain"]), "", "nothing changed");
}

/// Undoing a branch's deletion under a stale `config.lock` brought the branch back and said
/// so, and what it followed, put back after the ref, stayed lost.
#[tokio::test]
async fn an_undo_that_brings_a_branch_back_under_a_stale_config_lock_changes_nothing() {
    let repo = TestRepo::new().write("a.txt", "base\n").commit("base");
    repo.git(["branch", "feat"]);
    repo.git(["config", "branch.feat.description", "my notes"]);
    let (runner, loc) = open(&repo).await;
    step(
        &repo,
        &loc,
        &runner,
        "delete feat",
        &["branch", "-q", "-D", "feat"],
    )
    .await;
    let lock = repo.path().join(".git/config.lock");
    std::fs::write(&lock, "").unwrap();

    assert!(loc.undo_step(&runner, true).await.is_err());

    assert_eq!(repo.git(["branch", "--list", "feat"]), "");
    std::fs::remove_file(&lock).unwrap();
    loc.undo_step(&runner, true)
        .await
        .expect("tried again, it applies");
    assert_eq!(repo.git(["config", "branch.feat.description"]), "my notes");
}

/// A rebase that stopped and was then aborted in a terminal left HEAD where it was before the
/// step: every undo after said HEAD had moved since, and the steps under it were out of reach.
#[tokio::test]
async fn a_rebase_aborted_in_a_terminal_leaves_the_steps_under_it_undoable() {
    let repo = TestRepo::new().write("f", "1\n").commit("base");
    repo.git(["checkout", "-q", "-b", "topic"]);
    let repo = repo.write("f", "topic\n").commit("topic");
    repo.git(["checkout", "-q", "main"]);
    let repo = repo.write("f", "main\n").commit("main");
    repo.git(["checkout", "-q", "topic"]);
    let (runner, loc) = open(&repo).await;
    step(&repo, &loc, &runner, "create tag early", &["tag", "early"]).await;
    let before = loc.snapshot_refs(&runner).await.unwrap();
    let stopped = repo.command(["rebase", "main"]).output().unwrap();
    assert!(
        !stopped.status.success(),
        "the rebase stops on its conflict"
    );
    let after = loc.snapshot_refs(&runner).await.unwrap();
    loc.journal_change("rebase onto main", before, after, Restore::Worktree)
        .unwrap();
    repo.git(["rebase", "--abort"]);

    loc.undo_step(&runner, true).await.unwrap();
    let said = loc.undo_step(&runner, true).await.unwrap();

    assert_eq!(said, "undid create tag early");
    assert_eq!(repo.git(["tag", "--list", "early"]), "");
    assert_eq!(repo.git(["status", "--porcelain"]), "");
}

/// `git am` stops on its branch rather than off it, so its abort was an entry of its own over
/// the stop, and undoing it brought the first patch's commit back with no `git am` under way.
#[tokio::test]
async fn a_patch_series_that_stopped_and_was_aborted_comes_to_nothing() {
    let repo = TestRepo::new().write("f", "1\n").commit("base");
    let repo = repo.write("g", "g\n").commit("adds g");
    let repo = repo.write("f", "2\n").commit("changes f");
    let patches = tempfile::tempdir().unwrap();
    repo.git([
        "format-patch",
        "-q",
        "-2",
        "-o",
        patches.path().to_str().unwrap(),
    ]);
    repo.git(["reset", "-q", "--hard", "HEAD~2"]);
    let repo = repo.write("f", "x\n").commit("local");
    let (runner, loc) = open(&repo).await;
    step(&repo, &loc, &runner, "create tag early", &["tag", "early"]).await;
    let mut files: Vec<_> = std::fs::read_dir(patches.path())
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    files.sort();
    let before = loc.snapshot_refs(&runner).await.unwrap();
    let mut am = repo.command(["am", "-q"]);
    am.args(&files);
    assert!(
        !am.output().unwrap().status.success(),
        "the second patch stops"
    );
    let after = loc.snapshot_refs(&runner).await.unwrap();
    loc.journal_change("apply 2 patches", before, after, Restore::Worktree)
        .unwrap();
    let before = loc.snapshot_refs(&runner).await.unwrap();
    repo.git(["am", "--abort"]);
    let after = loc.snapshot_refs(&runner).await.unwrap();
    loc.journal_change("abort", before, after, Restore::Worktree)
        .unwrap();

    let said = loc.undo_step(&runner, true).await.unwrap();

    assert_eq!(said, "undid create tag early");
    assert_eq!(repo.git(["log", "-1", "--format=%s"]), "local");
}

/// A series that stopped, was carried on past the stop and stopped again is a chain of entries,
/// each left open: only the last was looked at, so the abort stood as an entry of its own and
/// undoing it brought the patches back with no `git am` under way.
#[tokio::test]
async fn a_patch_series_that_stopped_twice_and_was_aborted_comes_to_nothing() {
    let repo = TestRepo::new().write("f", "1\n").commit("base");
    let repo = repo.write("g", "g\n").commit("adds g");
    let repo = repo.write("f", "2\n").commit("changes f");
    let repo = repo.write("h", "h\n").commit("adds h");
    let repo = repo.write("f", "3\n").commit("changes f again");
    let patches = tempfile::tempdir().unwrap();
    repo.git([
        "format-patch",
        "-q",
        "-4",
        "-o",
        patches.path().to_str().unwrap(),
    ]);
    repo.git(["reset", "-q", "--hard", "HEAD~4"]);
    let repo = repo.write("f", "x\n").commit("local");
    let (runner, loc) = open(&repo).await;
    step(&repo, &loc, &runner, "create tag early", &["tag", "early"]).await;
    let mut files: Vec<_> = std::fs::read_dir(patches.path())
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    files.sort();
    let before = loc.snapshot_refs(&runner).await.unwrap();
    let mut am = repo.command(["am", "-q"]);
    am.args(&files);
    assert!(
        !am.output().unwrap().status.success(),
        "the second patch stops"
    );
    let after = loc.snapshot_refs(&runner).await.unwrap();
    loc.journal_change("apply 4 patches", before, after.clone(), Restore::Worktree)
        .unwrap();
    std::fs::write(repo.path().join("f"), "y\n").unwrap();
    repo.git(["add", "f"]);
    let carried = repo.command(["am", "-q", "--continue"]).output().unwrap();
    assert!(!carried.status.success(), "the fourth patch stops");
    let stopped = loc.snapshot_refs(&runner).await.unwrap();
    loc.journal_change("continue", after, stopped.clone(), Restore::Worktree)
        .unwrap();
    repo.git(["am", "--abort"]);
    let after = loc.snapshot_refs(&runner).await.unwrap();
    loc.journal_change("abort", stopped, after, Restore::Worktree)
        .unwrap();

    let said = loc.undo_step(&runner, true).await.unwrap();

    assert_eq!(said, "undid create tag early");
    assert_eq!(repo.git(["log", "-1", "--format=%s"]), "local");
}

/// Undoing `checkout -b foo` under a stale `packed-refs.lock`, or foo's own lock: HEAD and
/// the files went back to main, then foo could not be deleted, and the step read as undone
/// with foo left standing for good. Under main's, where HEAD goes back to, the reset after the
/// checkout failed on it once the step was done, and the step read as failed.
#[tokio::test]
async fn an_undo_that_deletes_a_branch_under_a_stale_ref_lock_changes_nothing() {
    for lock in [
        "packed-refs.lock",
        "refs/heads/foo.lock",
        "refs/heads/main.lock",
    ] {
        let repo = TestRepo::new()
            .write("f", "one\n")
            .commit("one")
            .write("f", "two\n")
            .commit("two");
        let (runner, loc) = open(&repo).await;
        step(
            &repo,
            &loc,
            &runner,
            "create branch foo",
            &["checkout", "-q", "-b", "foo", "HEAD~1"],
        )
        .await;
        std::fs::write(repo.path().join(".git").join(lock), "").unwrap();

        assert!(loc.undo_step(&runner, true).await.is_err(), "{lock}");

        assert_eq!(
            repo.git(["symbolic-ref", "--short", "HEAD"]),
            "foo",
            "{lock}"
        );
        assert_eq!(
            std::fs::read_to_string(repo.path().join("f")).unwrap(),
            "one\n"
        );
        assert_eq!(repo.git(["status", "--porcelain"]), "", "{lock}");
    }
}

/// A linked working tree of a reftable repository keeps HEAD in a table list of its own,
/// locked by a lock of its own, which went unchecked: the undo wrote main's files and index
/// under a HEAD that stayed where it was.
#[tokio::test]
async fn an_undo_in_a_linked_tree_under_its_own_stale_reftable_lock_changes_nothing() {
    let repo = TestRepo::new()
        .write("f", "one\n")
        .commit("one")
        .write("f", "two\n")
        .commit("two");
    repo.git(["refs", "migrate", "--ref-format=reftable"]);
    let trees = tempfile::tempdir().unwrap();
    let wt = trees.path().join("wt");
    let at = wt.to_str().unwrap();
    repo.git(["worktree", "add", "-q", "-b", "side", at, "main"]);
    let runner = GitRunner::discover().await.unwrap();
    let loc = RepoLocation::discover(&runner, &wt).await.unwrap();
    let before = loc
        .snapshot_refs(&runner)
        .await
        .unwrap()
        .without_remote_tracking();
    repo.git(["-C", at, "checkout", "-q", "-b", "foo", "HEAD~1"]);
    let after = loc
        .snapshot_refs(&runner)
        .await
        .unwrap()
        .without_remote_tracking();
    loc.journal_change("create branch foo", before, after, Restore::Worktree)
        .unwrap();
    let lock = repo
        .path()
        .join(".git/worktrees/wt/reftable/tables.list.lock");
    std::fs::write(&lock, "").unwrap();

    assert!(loc.undo_step(&runner, true).await.is_err());

    assert_eq!(
        repo.git(["-C", at, "symbolic-ref", "--short", "HEAD"]),
        "foo"
    );
    assert_eq!(
        repo.git(["-C", at, "status", "--porcelain"]),
        "",
        "nothing changed"
    );
}

/// Undoing the rename of the branch HEAD is on, under a stale `index.lock`: the renamed branch
/// was deleted and made again before the checkout failed on the lock, and came back with a
/// reflog of one entry.
#[tokio::test]
async fn an_undo_of_a_rename_under_a_stale_index_lock_keeps_the_reflog() {
    let repo = TestRepo::new()
        .write("f", "one\n")
        .commit("one")
        .write("f", "two\n")
        .commit("two");
    let (runner, loc) = open(&repo).await;
    step(
        &repo,
        &loc,
        &runner,
        "rename main",
        &["branch", "-m", "main", "foo/bar"],
    )
    .await;
    let log = repo.git(["reflog", "show", "--format=%gs", "foo/bar"]);
    std::fs::write(repo.path().join(".git/index.lock"), "").unwrap();

    assert!(loc.undo_step(&runner, true).await.is_err());

    assert_eq!(repo.git(["reflog", "show", "--format=%gs", "foo/bar"]), log);
    assert_eq!(repo.git(["symbolic-ref", "--short", "HEAD"]), "foo/bar");
}

/// Undoing `checkout -b foo` deleted foo, then could not check main out, which another
/// working tree had: HEAD was left on a branch that no longer existed.
#[tokio::test]
async fn a_branch_made_and_checked_out_is_not_undone_onto_one_another_tree_has() {
    let repo = TestRepo::new().write("a.txt", "one\n").commit("one");
    let (runner, loc) = open(&repo).await;
    step(
        &repo,
        &loc,
        &runner,
        "branch foo",
        &["checkout", "-q", "-b", "foo"],
    )
    .await;
    let elsewhere = tempfile::tempdir().unwrap();
    let tree = elsewhere.path().join("wt");
    repo.git(["worktree", "add", "-q", tree.to_str().unwrap(), "main"]);

    let refused = loc.undo_step(&runner, true).await.unwrap_err();

    assert!(
        refused.to_string().contains("main is checked out"),
        "{refused}"
    );

    assert_eq!(repo.git(["symbolic-ref", "HEAD"]), "refs/heads/foo");
    assert_eq!(
        repo.git(["rev-parse", "foo"]),
        repo.git(["rev-parse", "main"])
    );
}

/// Undoing a rename of foo to bar deleted bar, then could not make foo beside a foo/x made
/// since: neither branch was left, and the commit only bar had was unreachable.
#[tokio::test]
async fn a_rename_that_cannot_be_put_back_leaves_the_branch_it_made() {
    let repo = TestRepo::new().write("a.txt", "one\n").commit("one");
    repo.git(["checkout", "-q", "-b", "foo"]);
    let repo = repo.write("a.txt", "only on foo\n").commit("foo's own");
    repo.git(["checkout", "-q", "main"]);
    let (runner, loc) = open(&repo).await;
    step(
        &repo,
        &loc,
        &runner,
        "rename foo",
        &["branch", "-m", "foo", "bar"],
    )
    .await;
    let tip = repo.git(["rev-parse", "bar"]);
    let log = repo.git(["reflog", "show", "--format=%gs", "bar"]);
    repo.git(["branch", "foo/x"]);

    let refused = loc.undo_step(&runner, true).await.unwrap_err();

    assert!(
        refused.to_string().contains("refs/heads/foo/x"),
        "{refused}"
    );
    assert_eq!(repo.git(["rev-parse", "bar"]), tip);
    // Deleted and made again before the refusal, it had lost every entry.
    assert_eq!(repo.git(["reflog", "show", "--format=%gs", "bar"]), log);
}

/// The other way round: a `foo` made since stands where the folder of the `foo/bar` to come
/// back has to go.
#[tokio::test]
async fn a_branch_made_where_the_undo_needs_a_folder_refuses_and_keeps_every_reflog() {
    let repo = TestRepo::new().write("a.txt", "one\n").commit("one");
    repo.git(["branch", "foo/bar"]);
    let (runner, loc) = open(&repo).await;
    step(
        &repo,
        &loc,
        &runner,
        "rename foo/bar",
        &["branch", "-m", "foo/bar", "baz"],
    )
    .await;
    let log = repo.git(["reflog", "show", "--format=%gs", "baz"]);
    repo.git(["branch", "foo"]);

    let refused = loc.undo_step(&runner, true).await.unwrap_err();

    assert!(
        refused.to_string().contains("refs/heads/foo stands"),
        "{refused}"
    );
    assert_eq!(repo.git(["reflog", "show", "--format=%gs", "baz"]), log);
}

/// Undoing a rename of `foo/bar` to `foo` deletes `foo`, then makes `foo/bar`: should git turn
/// that away, and putting `foo` back too, the error was git's alone, naming neither the branch
/// gone nor its commit. A lock left behind is refused before anything moves now, so a hook
/// turns the two away here.
#[cfg(unix)]
#[tokio::test]
async fn a_branch_that_cannot_be_put_back_is_named_with_its_commit() {
    let repo = TestRepo::new().write("a.txt", "one\n").commit("one");
    let repo = repo.write("x.txt", "x\n").commit("only on foo/bar");
    repo.git(["branch", "foo/bar"]);
    repo.git(["reset", "-q", "--hard", "HEAD~1"]);
    let (runner, loc) = open(&repo).await;
    step(
        &repo,
        &loc,
        &runner,
        "rename foo/bar",
        &["branch", "-m", "foo/bar", "foo"],
    )
    .await;
    let tip = repo.git(["rev-parse", "foo"]);
    coral_core::testutil::executable(
        &repo.path().join(".git/hooks/reference-transaction"),
        "#!/bin/sh\n[ \"$1\" = prepared ] || exit 0\nwhile read -r old new ref; do\n  case \"$ref:$new\" in\n    refs/heads/foo/bar:*) exit 1 ;;\n    refs/heads/foo:*[!0]*) exit 1 ;;\n  esac\ndone\n",
    );

    let failed = loc.undo_step(&runner, true).await.unwrap_err();

    assert!(failed.to_string().contains("refs/heads/foo "), "{failed}");
    assert!(failed.to_string().contains(&tip), "{failed}");
}

/// With `status.showUntrackedFiles=no` the guard saw no untracked file, and the undo wrote
/// the commit's copy over the user's only one.
#[tokio::test]
async fn an_untracked_file_is_seen_whatever_status_is_set_to_show() {
    let repo = TestRepo::new()
        .write("notes.txt", "old notes\n")
        .write("dir/n.txt", "old\n")
        .commit("one");
    repo.git(["checkout", "-q", "-b", "feat"]);
    repo.git(["rm", "-q", "notes.txt", "dir/n.txt"]);
    repo.git(["commit", "-q", "-m", "gone"]);
    repo.git(["checkout", "-q", "main"]);
    let (runner, loc) = open(&repo).await;
    step(&repo, &loc, &runner, "merge feat", &["merge", "-q", "feat"]).await;
    std::fs::write(repo.path().join("notes.txt"), "precious\n").unwrap();
    std::fs::create_dir(repo.path().join("dir")).unwrap();
    std::fs::write(repo.path().join("dir/n.txt"), "precious too\n").unwrap();
    repo.git(["config", "status.showUntrackedFiles", "no"]);

    assert!(loc.undo_step(&runner, true).await.is_err());

    assert_eq!(read(&repo, "notes.txt"), "precious\n");
    assert_eq!(read(&repo, "dir/n.txt"), "precious too\n");
}

/// A commit's change put back by hand in the file, unstaged: the undo took the files as
/// already holding the parent and reset hard, and the change was left only in the commit.
#[tokio::test]
async fn undoing_a_commit_keeps_its_change_staged_when_the_file_was_put_back() {
    let repo = TestRepo::new().write("f.txt", "one\n").commit("one");
    let (runner, loc) = open(&repo).await;
    journaled_commit(&repo, &loc, &runner, &[("f.txt", "two\n")]).await;
    std::fs::write(repo.path().join("f.txt"), "one\n").unwrap();

    loc.undo_step(&runner, true).await.expect("undo applies");

    assert_eq!(repo.git(["show", ":f.txt"]), "two");
    assert_eq!(read(&repo, "f.txt"), "one\n");
}

/// A mixed reset, then `chmod +x`: the file's content was the commit's, so the undo took it
/// as already there and reset hard over the mode.
#[cfg(unix)]
#[tokio::test]
async fn undoing_a_reset_keeps_a_file_made_executable_since() {
    use std::os::unix::fs::PermissionsExt as _;
    let repo = TestRepo::new()
        .write("run.sh", "echo hi\n")
        .commit("one")
        .write("a.txt", "a\n")
        .commit("two");
    let (runner, loc) = open(&repo).await;
    let before = loc.snapshot_refs(&runner).await.unwrap();
    repo.git(["reset", "-q", "--mixed", "HEAD~1"]);
    let after = loc.snapshot_refs(&runner).await.unwrap();
    loc.journal_reset("reset", before, after, ResetMode::Mixed)
        .unwrap();
    let script = repo.path().join("run.sh");
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();

    let _ = loc.undo_step(&runner, true).await;

    let mode = std::fs::metadata(&script).unwrap().permissions().mode();
    assert_eq!(mode & 0o111, 0o111, "still executable");
}

/// main at one commit and feature at another, with HEAD on main, and a commit `elsewhere`
/// on a branch of its own that main can be moved to from outside the step.
fn two_branches_and_a_commit_elsewhere() -> (TestRepo, String) {
    let repo = TestRepo::new().write("a.txt", "base\n").commit("base");
    repo.git(["checkout", "-q", "-b", "feature"]);
    let repo = repo.write("f.txt", "feature\n").commit("the feature");
    repo.git(["checkout", "-q", "-b", "elsewhere", "main"]);
    let repo = repo
        .write("e.txt", "fetched\n")
        .commit("what a fetch brought");
    let elsewhere = repo.git(["rev-parse", "HEAD"]).trim().to_owned();
    repo.git(["checkout", "-q", "main"]);
    repo.git(["branch", "-q", "-D", "elsewhere"]);
    (repo, elsewhere)
}

/// Undoing a checkout goes back to the branch, not to the commit it was on then: moving it
/// back there left what it had gained since on no branch at all.
#[tokio::test]
async fn undoing_a_checkout_leaves_a_branch_that_moved_since_where_it_is() {
    let (repo, elsewhere) = two_branches_and_a_commit_elsewhere();
    let (runner, loc) = open(&repo).await;
    step(
        &repo,
        &loc,
        &runner,
        "checkout feature",
        &["checkout", "-q", "feature"],
    )
    .await;
    repo.git(["update-ref", "refs/heads/main", &elsewhere]);

    let refused = loc.undo_step(&runner, true).await.unwrap_err();

    assert!(refused.to_string().contains("main has moved"), "{refused}");
    assert_eq!(repo.git(["rev-parse", "main"]).trim(), elsewhere);
    assert_eq!(
        repo.git(["symbolic-ref", "--short", "HEAD"]).trim(),
        "feature"
    );
}

/// The same going forwards: redoing the checkout once the branch has moved.
#[tokio::test]
async fn redoing_a_checkout_leaves_a_branch_that_moved_since_where_it_is() {
    let (repo, elsewhere) = two_branches_and_a_commit_elsewhere();
    let (runner, loc) = open(&repo).await;
    repo.git(["checkout", "-q", "feature"]);
    step(
        &repo,
        &loc,
        &runner,
        "checkout main",
        &["checkout", "-q", "main"],
    )
    .await;
    loc.undo_step(&runner, true).await.unwrap();
    repo.git(["update-ref", "refs/heads/main", &elsewhere]);

    let refused = loc.undo_step(&runner, false).await.unwrap_err();

    assert!(refused.to_string().contains("main has moved"), "{refused}");
    assert_eq!(repo.git(["rev-parse", "main"]).trim(), elsewhere);
    assert_eq!(
        repo.git(["symbolic-ref", "--short", "HEAD"]).trim(),
        "feature"
    );
}

/// A branch named like an option, which only plumbing makes: `git checkout -f --` read it as
/// a forced checkout of the branch HEAD was on, and the reset after it moved that branch to
/// the other's commit.
#[tokio::test]
async fn undoing_a_checkout_from_a_branch_named_like_an_option_moves_only_head() {
    let repo = TestRepo::new().write("a.txt", "base\n").commit("base");
    let base = repo.git(["rev-parse", "HEAD"]).trim().to_owned();
    let repo = repo.write("b.txt", "main\n").commit("on main");
    let main = repo.git(["rev-parse", "HEAD"]).trim().to_owned();
    repo.git(["update-ref", "refs/heads/-f", &base]);
    repo.git(["symbolic-ref", "HEAD", "refs/heads/-f"]);
    repo.git(["reset", "-q", "--hard"]);
    let (runner, loc) = open(&repo).await;
    step(
        &repo,
        &loc,
        &runner,
        "checkout main",
        &["checkout", "-q", "main"],
    )
    .await;

    loc.undo_step(&runner, true).await.unwrap();

    assert_eq!(repo.git(["symbolic-ref", "HEAD"]).trim(), "refs/heads/-f");
    assert_eq!(repo.git(["rev-parse", "refs/heads/main"]).trim(), main);
    assert_eq!(repo.git(["rev-parse", "refs/heads/-f"]).trim(), base);
}

/// A branch named `@`, which `git branch @` makes: `git checkout @` is HEAD whatever comes
/// before it, so going back stayed on main, and the reset after it moved main to `@`'s commit,
/// dropping its own.
#[tokio::test]
async fn undoing_a_checkout_from_a_branch_named_at_is_refused() {
    let repo = TestRepo::new().write("a.txt", "base\n").commit("base");
    repo.git(["branch", "@"]);
    let repo = repo.write("b.txt", "main\n").commit("on main");
    let main = repo.git(["rev-parse", "HEAD"]).trim().to_owned();
    repo.git(["symbolic-ref", "HEAD", "refs/heads/@"]);
    repo.git(["reset", "-q", "--hard"]);
    let (runner, loc) = open(&repo).await;
    step(
        &repo,
        &loc,
        &runner,
        "checkout main",
        &["checkout", "-q", "main"],
    )
    .await;

    let refused = loc.undo_step(&runner, true).await.unwrap_err();

    assert!(refused.to_string().contains('@'), "{refused}");
    assert_eq!(repo.git(["symbolic-ref", "HEAD"]).trim(), "refs/heads/main");
    assert_eq!(repo.git(["rev-parse", "refs/heads/main"]).trim(), main);
    assert!(repo.path().join("b.txt").exists());
}

/// A step that leaves HEAD on a branch named `@` checks nothing out going back, and is undone.
#[tokio::test]
async fn undoing_a_commit_on_a_branch_named_at_steps_it_back() {
    let repo = TestRepo::new().write("a.txt", "base\n").commit("base");
    let base = repo.git(["rev-parse", "HEAD"]).trim().to_owned();
    repo.git(["branch", "@"]);
    repo.git(["symbolic-ref", "HEAD", "refs/heads/@"]);
    std::fs::write(repo.path().join("b.txt"), "b\n").unwrap();
    repo.git(["add", "b.txt"]);
    let (runner, loc) = open(&repo).await;
    step(
        &repo,
        &loc,
        &runner,
        "commit",
        &["commit", "-q", "-m", "on @"],
    )
    .await;

    loc.undo_step(&runner, true).await.unwrap();

    assert_eq!(repo.git(["symbolic-ref", "HEAD"]).trim(), "refs/heads/@");
    assert_eq!(repo.git(["rev-parse", "refs/heads/@"]).trim(), base);
}

/// A branch named `-`: `git checkout -` is the branch checked out before whatever comes ahead
/// of it, so the second of two undone checkouts went to `b`, and the reset after it moved `b`
/// to `-`'s commit, dropping its own.
#[tokio::test]
async fn undoing_a_checkout_from_a_branch_named_dash_is_refused() {
    let repo = TestRepo::new().write("a.txt", "base\n").commit("base");
    repo.git(["update-ref", "refs/heads/-", "HEAD"]);
    repo.git(["branch", "a"]);
    let repo = repo.write("b.txt", "b\n").commit("on b");
    repo.git(["branch", "b"]);
    let b = repo.git(["rev-parse", "b"]).trim().to_owned();
    repo.git(["symbolic-ref", "HEAD", "refs/heads/-"]);
    repo.git(["reset", "-q", "--hard", "refs/heads/-"]);
    let (runner, loc) = open(&repo).await;
    step(&repo, &loc, &runner, "checkout a", &["checkout", "-q", "a"]).await;
    step(&repo, &loc, &runner, "checkout b", &["checkout", "-q", "b"]).await;
    loc.undo_step(&runner, true).await.unwrap();

    let refused = loc.undo_step(&runner, true).await.unwrap_err();

    assert!(refused.to_string().contains("named -"), "{refused}");
    assert_eq!(repo.git(["symbolic-ref", "HEAD"]).trim(), "refs/heads/a");
    assert_eq!(repo.git(["rev-parse", "refs/heads/b"]).trim(), b);
}

/// A branch deleted since, with a folder of the same name: `git checkout docs` read the name
/// as the folder, stayed on feature, and the reset after it moved feature back instead.
#[tokio::test]
async fn undoing_a_checkout_of_a_branch_deleted_since_moves_nothing() {
    let repo = TestRepo::new()
        .write("docs/index.md", "docs\n")
        .commit("base");
    repo.git(["branch", "docs"]);
    repo.git(["checkout", "-q", "docs"]);
    repo.git(["checkout", "-q", "-b", "feature"]);
    let repo = repo.write("f.txt", "feature\n").commit("the feature");
    let tip = repo.git(["rev-parse", "HEAD"]).trim().to_owned();
    repo.git(["checkout", "-q", "docs"]);
    let (runner, loc) = open(&repo).await;
    step(
        &repo,
        &loc,
        &runner,
        "checkout feature",
        &["checkout", "-q", "feature"],
    )
    .await;
    repo.git(["branch", "-q", "-D", "docs"]);

    assert!(loc.undo_step(&runner, true).await.is_err());

    assert_eq!(repo.git(["rev-parse", "feature"]).trim(), tip);
    assert_eq!(
        repo.git(["symbolic-ref", "--short", "HEAD"]).trim(),
        "feature"
    );
}

/// A step that makes the branch it checks out moves that branch itself: redoing it is not
/// going back to a branch that has moved, though the branch is not there to compare.
#[tokio::test]
async fn redoing_a_branch_made_and_checked_out_makes_it_again() {
    let repo = TestRepo::new().write("a.txt", "base\n").commit("base");
    let (runner, loc) = open(&repo).await;
    step(
        &repo,
        &loc,
        &runner,
        "create branch topic",
        &["checkout", "-q", "-b", "topic"],
    )
    .await;
    loc.undo_step(&runner, true).await.unwrap();

    loc.undo_step(&runner, false).await.unwrap();

    assert_eq!(
        repo.git(["symbolic-ref", "--short", "HEAD"]).trim(),
        "topic"
    );
}

/// A file git ignores is still the only copy of what is in it. `status` lists none of them, so
/// the guard saw nothing where the undo put a tracked file back, and wrote over it.
#[tokio::test]
async fn an_ignored_file_where_the_undo_puts_a_tracked_one_refuses() {
    let repo = TestRepo::new()
        .write("local.cfg", "default=1\n")
        .commit("base");
    repo.git(["rm", "-q", "local.cfg"]);
    let repo = repo.write(".gitignore", "local.cfg\n");
    repo.git(["add", ".gitignore"]);
    let (runner, loc) = open(&repo).await;
    step(
        &repo,
        &loc,
        &runner,
        "commit",
        &["commit", "-q", "-m", "stop tracking local.cfg"],
    )
    .await;
    let repo = repo.write("local.cfg", "my secret settings\n");

    let refused = loc.undo_step(&runner, true).await.unwrap_err();

    assert!(refused.to_string().contains("does not track"), "{refused}");
    let kept = std::fs::read_to_string(repo.path().join("local.cfg")).unwrap();
    assert_eq!(kept, "my secret settings\n");
}

/// The same for an ignored file where the undo puts back a folder.
#[tokio::test]
async fn an_ignored_file_where_the_undo_puts_a_folder_refuses() {
    let repo = TestRepo::new()
        .write("build/keep.txt", "kept\n")
        .commit("base");
    repo.git(["rm", "-q", "-r", "build"]);
    let repo = repo.write(".gitignore", "build\n");
    repo.git(["add", ".gitignore"]);
    let (runner, loc) = open(&repo).await;
    step(
        &repo,
        &loc,
        &runner,
        "commit",
        &["commit", "-q", "-m", "stop tracking build"],
    )
    .await;
    let repo = repo.write("build", "a log\n");

    assert!(loc.undo_step(&runner, true).await.is_err());

    let kept = std::fs::read_to_string(repo.path().join("build")).unwrap();
    assert_eq!(kept, "a log\n");
}

/// A folder in the index marked skip-worktree, gone from the disk with an ignored file of its
/// name standing there: `ls-files` named the folder's files for that name, so the file read as
/// the step's own, and `reset --hard` deleted it to make the folder.
#[tokio::test]
async fn an_ignored_file_where_a_skipped_folder_of_its_name_was_refuses() {
    let repo = TestRepo::new().write("d/x", "x\n").commit("one");
    let repo = repo.write("d/y", "y\n").commit("two");
    let (runner, loc) = open(&repo).await;
    step(
        &repo,
        &loc,
        &runner,
        "reset",
        &["reset", "-q", "--hard", "HEAD~1"],
    )
    .await;
    repo.git(["update-index", "--skip-worktree", "d/x"]);
    std::fs::remove_dir_all(repo.path().join("d")).unwrap();
    let repo = repo.write("d", "PRECIOUS\n");
    std::fs::write(repo.path().join(".git/info/exclude"), "d\n").unwrap();

    assert!(loc.undo_step(&runner, true).await.is_err());

    let kept = std::fs::read_to_string(repo.path().join("d")).unwrap();
    assert_eq!(kept, "PRECIOUS\n");
}

/// A cherry-pick of several commits that stopped, concluded with a plain commit: git has no
/// `CHERRY_PICK_HEAD` left but the rest of the run is still under way, and `--continue` picks it
/// onto whatever an undo leaves.
#[tokio::test]
async fn nothing_is_undone_while_the_rest_of_a_cherry_pick_run_waits() {
    let repo = TestRepo::new().write("a.txt", "base\n").commit("base");
    repo.git(["checkout", "-q", "-b", "side"]);
    let repo = repo
        .write("b.txt", "b\n")
        .commit("side b")
        .write("a.txt", "side\n")
        .commit("side a")
        .write("c.txt", "c\n")
        .commit("side c");
    repo.git(["checkout", "-q", "main"]);
    let repo = repo.write("a.txt", "main\n").commit("main a");
    let stopped = repo
        .command(["cherry-pick", "side~2", "side~1", "side"])
        .output()
        .unwrap();
    assert!(!stopped.status.success(), "stops on side a");
    let repo = repo.write("a.txt", "both\n");
    repo.git(["add", "a.txt"]);
    repo.git(["commit", "-q", "--no-edit"]);
    assert!(repo.path().join(".git/sequencer/todo").exists());
    let (runner, loc) = open(&repo).await;
    step(&repo, &loc, &runner, "create tag t", &["tag", "t"]).await;

    let refused = loc.undo_step(&runner, true).await.unwrap_err();

    assert!(
        refused.to_string().contains("cherry-pick is under way"),
        "{refused}"
    );
    assert!(repo.git(["tag", "--list", "t"]).contains('t'));
}

/// A post-checkout hook's exit is checkout's, after the switch: git-lfs's, where git-lfs is
/// not installed, failed an undo that had happened, and every undo after it said HEAD had
/// moved since. See githooks(5), post-checkout.
#[cfg(unix)]
#[tokio::test]
async fn an_undo_whose_checkout_hook_fails_after_switching_is_done() {
    use coral_core::testutil::executable;
    let (repo, _elsewhere) = two_branches_and_a_commit_elsewhere();
    let (runner, loc) = open(&repo).await;
    step(
        &repo,
        &loc,
        &runner,
        "checkout feature",
        &["checkout", "-q", "feature"],
    )
    .await;
    let hook = repo.path().join(".git/hooks/post-checkout");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    executable(
        &hook,
        "#!/bin/sh\necho 'git-lfs was not found' >&2\nexit 2\n",
    );

    loc.undo_step(&runner, true).await.unwrap();

    assert_eq!(repo.git(["symbolic-ref", "--short", "HEAD"]).trim(), "main");
    assert!(!repo.path().join("f.txt").exists());
    loc.undo_step(&runner, false).await.unwrap();
    assert_eq!(
        repo.git(["symbolic-ref", "--short", "HEAD"]).trim(),
        "feature"
    );
}

/// Failing after the switch, on a lock taken between the checkout and the reset after it:
/// reported, and the journal says the step was taken, as HEAD does, so redo puts it back.
#[cfg(unix)]
#[tokio::test]
async fn an_undo_that_fails_after_switching_can_be_redone() {
    use coral_core::testutil::executable;
    let (repo, _elsewhere) = two_branches_and_a_commit_elsewhere();
    let (runner, loc) = open(&repo).await;
    step(
        &repo,
        &loc,
        &runner,
        "checkout feature",
        &["checkout", "-q", "feature"],
    )
    .await;
    let hook = repo.path().join(".git/hooks/post-checkout");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    executable(
        &hook,
        "#!/bin/sh\n: > \"$(git rev-parse --git-dir)/index.lock\"\n",
    );

    loc.undo_step(&runner, true).await.unwrap_err();

    assert_eq!(repo.git(["symbolic-ref", "--short", "HEAD"]).trim(), "main");
    std::fs::remove_file(&hook).unwrap();
    std::fs::remove_file(repo.path().join(".git/index.lock")).unwrap();
    loc.undo_step(&runner, false).await.unwrap();
    assert_eq!(
        repo.git(["symbolic-ref", "--short", "HEAD"]).trim(),
        "feature"
    );
}

/// The same for a branch made and checked out: the switch was taken, and the branch it left,
/// which goes once HEAD is off it, stayed, so the redo said it had moved since, for good.
#[cfg(unix)]
#[tokio::test]
async fn an_undo_of_a_new_branch_that_fails_after_switching_still_deletes_it() {
    use coral_core::testutil::executable;
    let repo = TestRepo::new()
        .write("a.txt", "one\n")
        .commit("one")
        .write("a.txt", "two\n")
        .commit("two");
    let (runner, loc) = open(&repo).await;
    step(
        &repo,
        &loc,
        &runner,
        "create branch x",
        &["checkout", "-q", "-b", "x", "HEAD~1"],
    )
    .await;
    let hook = repo.path().join(".git/hooks/post-checkout");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    executable(
        &hook,
        "#!/bin/sh\n: > \"$(git rev-parse --git-dir)/index.lock\"\n",
    );

    loc.undo_step(&runner, true).await.unwrap_err();

    assert_eq!(repo.git(["symbolic-ref", "--short", "HEAD"]).trim(), "main");
    assert_eq!(repo.git(["branch", "--list", "x"]), "");
    std::fs::remove_file(&hook).unwrap();
    std::fs::remove_file(repo.path().join(".git/index.lock")).unwrap();
    loc.undo_step(&runner, false).await.unwrap();
    assert_eq!(repo.git(["symbolic-ref", "--short", "HEAD"]).trim(), "x");
}

/// The deletion of the branch HEAD left can fail itself, on `packed-refs.lock` held by another
/// git: the step is taken and the branch stays where the step made it. The redo finds it
/// already there, rather than moved, and goes back onto it.
#[cfg(unix)]
#[tokio::test]
async fn a_branch_a_failed_undo_could_not_delete_is_taken_up_by_the_redo() {
    use coral_core::testutil::executable;
    let repo = TestRepo::new()
        .write("a.txt", "one\n")
        .commit("one")
        .write("a.txt", "two\n")
        .commit("two");
    let (runner, loc) = open(&repo).await;
    step(
        &repo,
        &loc,
        &runner,
        "create branch x",
        &["checkout", "-q", "-b", "x", "HEAD~1"],
    )
    .await;
    let made = repo.git(["rev-parse", "x"]);
    let hook = repo.path().join(".git/hooks/post-checkout");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    executable(
        &hook,
        "#!/bin/sh\n: > \"$(git rev-parse --git-common-dir)/packed-refs.lock\"\n",
    );

    loc.undo_step(&runner, true).await.unwrap_err();
    assert_eq!(repo.git(["rev-parse", "x"]), made);
    std::fs::remove_file(&hook).unwrap();
    std::fs::remove_file(repo.path().join(".git/packed-refs.lock")).unwrap();

    loc.undo_step(&runner, false).await.unwrap();
    assert_eq!(repo.git(["symbolic-ref", "--short", "HEAD"]).trim(), "x");
    assert_eq!(repo.git(["rev-parse", "x"]), made);
}

/// A merge on `main`, with `config.ini` edited here and marked `--assume-unchanged`, as a
/// local setting kept out of commits is. `edited` leaves the file as committed instead.
fn merged_beside_a_file_taken_on_trust(edited: bool) -> TestRepo {
    let repo = TestRepo::new()
        .write("a.txt", "base\n")
        .write("config.ini", "secret=default\n")
        .commit("base");
    repo.git(["checkout", "-q", "-b", "feat"]);
    let repo = repo.write("b.txt", "feat\n").commit("feat");
    repo.git(["checkout", "-q", "main"]);
    let repo = repo.write("a.txt", "base\nmain\n").commit("main");
    repo.git(["update-index", "--assume-unchanged", "config.ini"]);
    if edited {
        std::fs::write(repo.path().join("config.ini"), "secret=MINE\n").unwrap();
    }
    repo
}

/// `status` and `diff` take a file marked `--assume-unchanged` on trust, and `reset --hard`
/// writes over it all the same: undoing a merge took the local edit kept out of commits.
#[tokio::test]
async fn undoing_a_merge_keeps_an_edit_to_a_file_marked_assume_unchanged() {
    let repo = merged_beside_a_file_taken_on_trust(true);
    let (runner, loc) = open(&repo).await;
    step(
        &repo,
        &loc,
        &runner,
        "merge feat",
        &["merge", "-q", "--no-ff", "-m", "merge feat", "feat"],
    )
    .await;

    let _ = loc.undo_step(&runner, true).await;

    assert_eq!(
        std::fs::read_to_string(repo.path().join("config.ini")).unwrap(),
        "secret=MINE\n"
    );
}

/// Marked but not edited, the file is no reason to refuse.
#[tokio::test]
async fn a_file_marked_assume_unchanged_and_left_alone_does_not_stop_an_undo() {
    let repo = merged_beside_a_file_taken_on_trust(false);
    let (runner, loc) = open(&repo).await;
    step(
        &repo,
        &loc,
        &runner,
        "merge feat",
        &["merge", "-q", "--no-ff", "-m", "merge feat", "feat"],
    )
    .await;

    loc.undo_step(&runner, true).await.unwrap();

    assert!(!repo.path().join("b.txt").exists());
}

/// The same for a file whose name is not UTF-8. Read as text, the name came back as another
/// one, which was not on disk, and the file under the real one was written over.
// Not on macOS, whose file system refuses a name that is not UTF-8.
#[cfg(all(unix, not(target_os = "macos")))]
#[tokio::test]
async fn an_ignored_file_with_a_name_that_is_not_utf8_where_the_undo_puts_one_refuses() {
    use std::os::unix::ffi::OsStrExt;
    let name = std::ffi::OsStr::from_bytes(b"local-\xff.cfg");
    let repo = TestRepo::new().write("a.txt", "a\n").commit("base");
    std::fs::write(repo.path().join(name), "default=1\n").unwrap();
    repo.git([std::ffi::OsStr::new("add"), name]);
    repo.git(["commit", "-q", "-m", "track the settings"]);
    repo.git([std::ffi::OsStr::new("rm"), std::ffi::OsStr::new("-q"), name]);
    let repo = repo.write(".gitignore", "local-*.cfg\n");
    repo.git(["add", ".gitignore"]);
    let (runner, loc) = open(&repo).await;
    step(
        &repo,
        &loc,
        &runner,
        "commit",
        &["commit", "-q", "-m", "stop tracking the settings"],
    )
    .await;
    std::fs::write(repo.path().join(name), "my secret settings\n").unwrap();

    let _ = loc.undo_step(&runner, true).await;

    let kept = std::fs::read_to_string(repo.path().join(name)).unwrap();
    assert_eq!(kept, "my secret settings\n");
}

// A repository whose `main` holds `before` and whose `other` holds `after`, with `main` checked
// out and merged up to `other` as one journaled step. `.gitignore` ignores `*.log` throughout.
async fn merged_into(
    before: &[(&str, &str)],
    after: &[(&str, &str)],
) -> (TestRepo, GitRunner, RepoLocation) {
    let mut repo = TestRepo::new().write(".gitignore", "*.log\n");
    for (path, text) in before {
        repo = repo.write(path, text);
    }
    let repo = repo.commit("main");
    repo.git(["checkout", "-q", "-b", "other"]);
    repo.git(["rm", "-q", "-r", "--cached", "."]);
    for (path, _) in before {
        let gone = repo.path().join(path.split('/').next().unwrap_or(path));
        if gone.is_dir() {
            std::fs::remove_dir_all(gone).unwrap();
        } else if gone.exists() {
            std::fs::remove_file(gone).unwrap();
        }
    }
    let mut repo = repo.write(".gitignore", "*.log\n");
    for (path, text) in after {
        repo = repo.write(path, text);
    }
    repo.git(["add", "-A"]);
    let repo = repo.commit("other");
    repo.git(["checkout", "-q", "main"]);
    let (runner, loc) = open(&repo).await;
    step(
        &repo,
        &loc,
        &runner,
        "merge other",
        &["merge", "-q", "--ff-only", "other"],
    )
    .await;
    (repo, runner, loc)
}

/// A tracked folder that the step made a tracked file is not something git does not track:
/// the guard for ignored files refused every such undo, with advice that could not help.
#[tokio::test]
async fn undoing_a_step_that_made_a_tracked_folder_a_file_puts_the_folder_back() {
    let (repo, runner, loc) = merged_into(&[("d/x", "x\n")], &[("d", "f\n")]).await;

    loc.undo_step(&runner, true).await.unwrap();

    assert_eq!(
        std::fs::read_to_string(repo.path().join("d/x")).unwrap(),
        "x\n"
    );
}

/// The same the other way about: a tracked file the step made a tracked folder.
#[tokio::test]
async fn undoing_a_step_that_made_a_tracked_file_a_folder_puts_the_file_back() {
    let (repo, runner, loc) = merged_into(&[("d", "f\n")], &[("d/x", "x\n")]).await;

    loc.undo_step(&runner, true).await.unwrap();

    assert_eq!(
        std::fs::read_to_string(repo.path().join("d")).unwrap(),
        "f\n"
    );
}

/// A tracked folder going back to being a file takes everything in it, and an ignored file in
/// it is the only copy of what it holds.
#[tokio::test]
async fn an_ignored_file_in_a_tracked_folder_the_undo_makes_a_file_refuses() {
    let (repo, runner, loc) = merged_into(&[("d", "f\n")], &[("d/x", "x\n")]).await;
    std::fs::write(repo.path().join("d/run.log"), "a log\n").unwrap();

    assert!(loc.undo_step(&runner, true).await.is_err());

    assert_eq!(
        std::fs::read_to_string(repo.path().join("d/run.log")).unwrap(),
        "a log\n"
    );
}

/// An ignored file standing where a folder goes back is in the way even under a tracked one.
#[tokio::test]
async fn an_ignored_file_where_the_undo_puts_a_folder_inside_a_tracked_one_refuses() {
    let (repo, runner, loc) =
        merged_into(&[("d/x", "x\n"), ("d/e/y", "y\n")], &[("d/x", "x\n")]).await;
    std::fs::write(repo.path().join("d/e"), "").unwrap();
    std::fs::write(repo.path().join(".git/info/exclude"), "d/e\n").unwrap();
    assert_eq!(repo.git(["status", "--porcelain"]), "");

    assert!(loc.undo_step(&runner, true).await.is_err());

    assert!(repo.path().join("d/e").is_file());
}

/// The branch HEAD is on went first, and the checkout back started from a HEAD naming nothing,
/// where git reads every file the index holds as a change of the user's: undoing a branch made
/// at another commit and checked out was refused, every time, over changes nobody had.
#[tokio::test]
async fn undoing_a_branch_made_at_another_commit_and_checked_out_goes_back() {
    let repo = TestRepo::new()
        .write("a.txt", "one\n")
        .commit("one")
        .write("a.txt", "two\n")
        .commit("two");
    let (runner, loc) = open(&repo).await;
    step(
        &repo,
        &loc,
        &runner,
        "create branch topic",
        &["checkout", "-q", "-b", "topic", "HEAD~1"],
    )
    .await;

    loc.undo_step(&runner, true).await.unwrap();

    assert_eq!(repo.git(["symbolic-ref", "--short", "HEAD"]).trim(), "main");
    assert_eq!(repo.git(["branch", "--list", "topic"]).trim(), "");
    assert_eq!(
        std::fs::read_to_string(repo.path().join("a.txt")).unwrap(),
        "two\n"
    );
    assert_eq!(repo.git(["status", "--porcelain"]), "");
}

/// And the redo that follows makes it and checks it out again.
#[tokio::test]
async fn redoing_a_branch_made_at_another_commit_and_checked_out_makes_it_again() {
    let repo = TestRepo::new()
        .write("a.txt", "one\n")
        .commit("one")
        .write("a.txt", "two\n")
        .commit("two");
    let (runner, loc) = open(&repo).await;
    step(
        &repo,
        &loc,
        &runner,
        "create branch topic",
        &["checkout", "-q", "-b", "topic", "HEAD~1"],
    )
    .await;
    loc.undo_step(&runner, true).await.unwrap();

    loc.undo_step(&runner, false).await.unwrap();

    assert_eq!(
        repo.git(["symbolic-ref", "--short", "HEAD"]).trim(),
        "topic"
    );
    assert_eq!(
        std::fs::read_to_string(repo.path().join("a.txt")).unwrap(),
        "one\n"
    );
}

/// The same with the branch checked out: the old name is made while the new one still stands
/// in its way unless the new one goes first.
#[tokio::test]
async fn the_branch_checked_out_renamed_into_its_own_directory_is_renamed_back() {
    let repo = TestRepo::new().write("a.txt", "one\n").commit("one");
    repo.git(["checkout", "-q", "-b", "foo"]);
    let (runner, loc) = open(&repo).await;
    step(
        &repo,
        &loc,
        &runner,
        "rename foo",
        &["branch", "-m", "foo", "foo/bar"],
    )
    .await;

    loc.undo_step(&runner, true).await.expect("undo applies");

    assert_eq!(repo.git(["symbolic-ref", "--short", "HEAD"]).trim(), "foo");
}

// A branch made as a journaled step, then rebased in another working tree at `tree` until the
// rebase stops; the tree is then wherever `settle` leaves it.
async fn being_rebased_at(
    tree: &std::path::Path,
    settle: impl FnOnce(&std::path::Path),
) -> (TestRepo, GitRunner, RepoLocation, String) {
    let repo = TestRepo::new()
        .write("a.txt", "1\n")
        .commit("one")
        .write("b.txt", "2\n")
        .commit("two");
    let (runner, loc) = open(&repo).await;
    step(
        &repo,
        &loc,
        &runner,
        "create branch feature",
        &["branch", "feature", "HEAD~1"],
    )
    .await;
    let feature = repo.git(["rev-parse", "feature"]);
    let added = repo
        .command([
            "worktree".as_ref(),
            "add".as_ref(),
            "-q".as_ref(),
            tree.as_os_str(),
            "feature".as_ref(),
        ])
        .output()
        .unwrap();
    assert!(
        added.status.success(),
        "{}",
        String::from_utf8_lossy(&added.stderr)
    );
    // Stopped at a `break` before anything is picked, as at an edit stop. Prepended by the shell:
    // macOS's sed has no one-line insert.
    repo.command([
        "-C".as_ref(),
        tree.as_os_str(),
        "rebase".as_ref(),
        "-i".as_ref(),
        "main".as_ref(),
    ])
    .env(
        "GIT_SEQUENCE_EDITOR",
        r#"f() { { echo break; cat "$1"; } > "$1.new" && mv "$1.new" "$1"; }; f"#,
    )
    .output()
    .unwrap();
    let attached = repo
        .command([
            "-C".as_ref(),
            tree.as_os_str(),
            "symbolic-ref".as_ref(),
            "-q".as_ref(),
            "HEAD".as_ref(),
        ])
        .output()
        .unwrap();
    assert!(
        !attached.status.success(),
        "the rebase has stopped with HEAD detached"
    );
    settle(tree);
    (repo, runner, loc, feature)
}

/// A tree moved with `mv` still works, and git lists it at the path it had. Undo looked for
/// its rebase there, found nothing, and deleted the branch it was part way through.
#[tokio::test]
async fn a_branch_rebased_in_a_tree_moved_since_is_not_undone() {
    let trees = tempfile::tempdir().unwrap();
    let (repo, runner, loc, feature) = being_rebased_at(&trees.path().join("other"), |tree| {
        std::fs::rename(tree, tree.with_extension("moved")).unwrap();
    })
    .await;

    let refused = loc.undo_step(&runner, true).await.unwrap_err();

    assert_eq!(refused.code(), "refused", "{refused}");
    assert!(refused.to_string().contains("feature"), "{refused}");
    assert_eq!(repo.git(["rev-parse", "feature"]), feature);
}

/// And one whose path is not UTF-8, which read as text named a folder that is not there.
// Not on macOS, whose file system refuses a name that is not UTF-8.
#[cfg(all(unix, not(target_os = "macos")))]
#[tokio::test]
async fn a_branch_rebased_in_a_tree_whose_path_is_not_utf8_is_not_undone() {
    use std::os::unix::ffi::OsStrExt;
    let trees = tempfile::tempdir().unwrap();
    let tree = trees.path().join(std::ffi::OsStr::from_bytes(b"caf\xe9"));
    let (repo, runner, loc, feature) = being_rebased_at(&tree, |_| {}).await;

    let refused = loc.undo_step(&runner, true).await.unwrap_err();

    assert_eq!(refused.code(), "refused", "{refused}");
    assert_eq!(repo.git(["rev-parse", "feature"]), feature);
}

/// The tree in its place is still refused, as before.
#[tokio::test]
async fn a_branch_rebased_in_another_tree_is_not_undone() {
    let trees = tempfile::tempdir().unwrap();
    let (repo, runner, loc, feature) = being_rebased_at(&trees.path().join("other"), |_| {}).await;

    let refused = loc.undo_step(&runner, true).await.unwrap_err();

    assert!(refused.to_string().contains("other"), "{refused}");
    assert_eq!(repo.git(["rev-parse", "feature"]), feature);
}

const MODULE: &[(&str, &str)] = &[("a.c", "a\n"), ("b.c", "b\n")];

// `main`, with a file at `file` if given, fast-forwarded to `other`, which has a submodule at
// `at` holding `files`, populated as `submodule update --init` leaves it.
async fn merged_into_a_submodule(
    file: Option<&str>,
    at: &str,
    files: &[(&str, &str)],
) -> (TestRepo, TestRepo, GitRunner, RepoLocation) {
    let module = files
        .iter()
        .fold(TestRepo::new(), |module, (path, text)| {
            module.write(path, text)
        })
        .commit("module");
    let mut repo = TestRepo::new().write("keep.txt", "k\n");
    if let Some(file) = file {
        repo = repo.write(file, "a file\n");
    }
    let repo = repo.commit("main");
    repo.git(["checkout", "-q", "-b", "other"]);
    if let Some(file) = file {
        repo.git(["rm", "-q", file]);
    }
    let module_path = module.path().to_str().unwrap().to_owned();
    repo.git([
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "add",
        "-q",
        &module_path,
        at,
    ]);
    let repo = repo.commit("other");
    repo.git(["submodule", "deinit", "-q", "-f", at]);
    repo.git(["checkout", "-q", "main"]);
    let (runner, loc) = open(&repo).await;
    step(
        &repo,
        &loc,
        &runner,
        "merge other",
        &["merge", "-q", "--ff-only", "other"],
    )
    .await;
    repo.git([
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "update",
        "-q",
        "--init",
        at,
    ]);
    (repo, module, runner, loc)
}

/// A submodule the undo puts a file back in place of goes with its folder, and with it every
/// edit and untracked file of its own, which exist nowhere else.
#[tokio::test]
async fn a_submodule_with_work_of_its_own_where_the_undo_puts_a_file_refuses() {
    let (repo, _module, runner, loc) = merged_into_a_submodule(Some("lib"), "lib", MODULE).await;
    std::fs::write(repo.path().join("lib/b.c"), "b, edited\n").unwrap();
    std::fs::write(repo.path().join("lib/notes.txt"), "mine\n").unwrap();

    let refused = loc.undo_step(&runner, true).await.unwrap_err();

    assert!(
        matches!(&refused, coral_core::CoralError::Refused { detail, .. }
            if detail == "this puts a file where the submodule lib is checked out, and its folder \
                would go with everything in it; run git submodule deinit lib first"),
        "{refused:?}"
    );
    assert_eq!(
        std::fs::read_to_string(repo.path().join("lib/b.c")).unwrap(),
        "b, edited\n"
    );
    assert!(repo.path().join("lib/notes.txt").is_file());
}

/// A file where the index has a submodule, put there in place of its emptied folder, is no
/// file git tracks: `read-tree` lets a gitlink's path be written over, and the undo put the
/// commit's copy where the only copy of the user's had been.
#[tokio::test]
async fn a_file_standing_where_the_index_has_a_submodule_refuses_the_undo() {
    let (repo, _module, runner, loc) = merged_into_a_submodule(Some("lib"), "lib", MODULE).await;
    repo.git(["submodule", "deinit", "-q", "-f", "lib"]);
    std::fs::remove_dir(repo.path().join("lib")).unwrap();
    std::fs::write(repo.path().join("lib"), "precious work\n").unwrap();

    let refused = loc.undo_step(&runner, true).await.unwrap_err();

    assert!(
        matches!(&refused, coral_core::CoralError::Refused { detail, .. }
            if detail.contains("lib")),
        "{refused:?}"
    );
    assert_eq!(
        std::fs::read_to_string(repo.path().join("lib")).unwrap(),
        "precious work\n"
    );
}

/// The same where the file goes back at a folder above it.
#[tokio::test]
async fn a_submodule_with_work_of_its_own_under_where_the_undo_puts_a_file_refuses() {
    let (repo, _module, runner, loc) = merged_into_a_submodule(Some("d"), "d/sub", MODULE).await;
    std::fs::write(repo.path().join("d/sub/notes.txt"), "mine\n").unwrap();

    assert!(loc.undo_step(&runner, true).await.is_err());

    assert!(repo.path().join("d/sub/notes.txt").is_file());
}

/// The same when the submodule is set to keep its edits out of `git status`, where the files
/// read as untouched and were written over without a look.
#[tokio::test]
async fn a_submodule_whose_edits_status_is_told_to_ignore_still_refuses() {
    let (repo, _module, runner, loc) = merged_into_a_submodule(Some("lib"), "lib", MODULE).await;
    repo.git(["config", "submodule.lib.ignore", "dirty"]);
    std::fs::write(repo.path().join("lib/b.c"), "b, edited\n").unwrap();

    assert!(loc.undo_step(&runner, true).await.is_err());

    assert_eq!(
        std::fs::read_to_string(repo.path().join("lib/b.c")).unwrap(),
        "b, edited\n"
    );
}

/// A submodule not checked out, its folder empty, is put back as the file it was: its commits
/// are kept in `.git/modules`.
#[tokio::test]
async fn a_submodule_not_checked_out_gives_way_to_the_file() {
    let (repo, _module, runner, loc) = merged_into_a_submodule(Some("lib"), "lib", MODULE).await;
    repo.git(["submodule", "deinit", "-q", "lib"]);

    loc.undo_step(&runner, true).await.unwrap();

    assert_eq!(
        std::fs::read_to_string(repo.path().join("lib")).unwrap(),
        "a file\n"
    );
}

/// A submodule the undo only takes out of the index is left where it is, with its work.
#[tokio::test]
async fn a_submodule_the_undo_takes_away_keeps_its_work() {
    let (repo, _module, runner, loc) = merged_into_a_submodule(None, "lib", MODULE).await;
    std::fs::write(repo.path().join("lib/b.c"), "b, edited\n").unwrap();

    loc.undo_step(&runner, true).await.unwrap();

    assert_eq!(
        std::fs::read_to_string(repo.path().join("lib/b.c")).unwrap(),
        "b, edited\n"
    );
}

/// A checked-out submodule is never taken on what its own status shows: an edit marked
/// `--assume-unchanged` there, an ignored file in a submodule of its own, or a repository
/// cloned inside it with commits nowhere else all read as nothing, and went with the folder.
#[tokio::test]
async fn a_submodule_whose_edit_its_status_does_not_show_still_refuses() {
    let (repo, _module, runner, loc) = merged_into_a_submodule(Some("lib"), "lib", MODULE).await;
    repo.git(["-C", "lib", "update-index", "--assume-unchanged", "b.c"]);
    std::fs::write(repo.path().join("lib/b.c"), "b, edited\n").unwrap();

    assert!(loc.undo_step(&runner, true).await.is_err());

    assert_eq!(
        std::fs::read_to_string(repo.path().join("lib/b.c")).unwrap(),
        "b, edited\n"
    );
}

/// A file put back inside where a submodule is, `lib/src` where the submodule has a folder
/// `src`: git took that folder, and the superproject's own view of untracked files never looks
/// inside a submodule.
#[tokio::test]
async fn a_submodule_around_where_the_undo_puts_a_file_refuses() {
    let (repo, _module, runner, loc) =
        merged_into_a_submodule(Some("lib/src"), "lib", &[("src/x.c", "x\n")]).await;
    std::fs::write(repo.path().join("lib/src/x.c"), "x, edited\n").unwrap();

    assert!(loc.undo_step(&runner, true).await.is_err());

    assert_eq!(
        std::fs::read_to_string(repo.path().join("lib/src/x.c")).unwrap(),
        "x, edited\n"
    );
}

/// Redoing a commit that made a submodule a file carries the files forward, and that wrote
/// the file over the submodule checked out there since, with its edits.
#[tokio::test]
async fn redoing_a_commit_that_puts_a_file_over_a_checked_out_submodule_refuses() {
    let (repo, _module, runner, loc) = merged_into_a_submodule(None, "lib", MODULE).await;
    let before = loc.snapshot_refs(&runner).await.unwrap();
    repo.git(["rm", "-q", "lib"]);
    let repo = repo.write("lib", "a file\n").commit("lib is a file");
    let after = loc.snapshot_refs(&runner).await.unwrap();
    loc.journal_change("commit", before, after, Restore::KeepChanges)
        .unwrap();
    loc.undo_step(&runner, true).await.unwrap();
    repo.git(["reset", "-q"]);
    std::fs::remove_file(repo.path().join("lib")).unwrap();
    repo.git(["checkout", "-q", "--", ".gitmodules"]);
    repo.git([
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "update",
        "-q",
        "--init",
        "lib",
    ]);
    std::fs::write(repo.path().join("lib/b.c"), "b, edited\n").unwrap();

    assert!(loc.undo_step(&runner, false).await.is_err());

    assert_eq!(
        std::fs::read_to_string(repo.path().join("lib/b.c")).unwrap(),
        "b, edited\n"
    );
}

/// With `submodule.recurse` set, git's own checkout, `read-tree` and reset go into each
/// submodule and write its files over whatever is there: undoing a merge that moved a
/// submodule took the edits in it. The undo moves the submodule's commit alone, as it does
/// without the setting.
#[tokio::test]
async fn an_undo_leaves_a_submodule_s_edits_whatever_submodule_recurse_says() {
    let module = TestRepo::new()
        .write("a.c", "a\n")
        .write("b.c", "b\n")
        .commit("M1");
    let module_path = module.path().to_str().unwrap().to_owned();
    let repo = TestRepo::new().write("keep.txt", "k\n").commit("base");
    repo.git([
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "add",
        "-q",
        &module_path,
        "lib",
    ]);
    let repo = repo.commit("add lib");
    let _module = module.write("a.c", "a2\n").commit("M2");
    repo.git(["checkout", "-q", "-b", "other"]);
    repo.git(["-C", "lib", "fetch", "-q", "origin"]);
    repo.git(["-C", "lib", "checkout", "-q", "origin/main"]);
    let repo = repo.commit("bump lib");
    repo.git(["-C", "lib", "checkout", "-q", "HEAD~1"]);
    repo.git(["checkout", "-q", "main"]);
    let (runner, loc) = open(&repo).await;
    step(
        &repo,
        &loc,
        &runner,
        "merge other",
        &["merge", "-q", "--ff-only", "other"],
    )
    .await;
    let bumped = repo.git(["rev-parse", "HEAD:lib"]);
    repo.git(["-C", "lib", "checkout", "-q", &bumped]);
    repo.git(["config", "submodule.recurse", "true"]);
    std::fs::write(repo.path().join("lib/b.c"), "b, edited\n").unwrap();

    let _ = loc.undo_step(&runner, true).await;

    assert_eq!(
        std::fs::read_to_string(repo.path().join("lib/b.c")).unwrap(),
        "b, edited\n"
    );
}

/// Puts `text` at `path` and stages it, a folder made for it where it needs one.
fn stage_new(repo: &TestRepo, path: &str, text: &str) {
    let full = repo.path().join(path);
    std::fs::create_dir_all(full.parent().unwrap()).unwrap();
    std::fs::write(full, text).unwrap();
    repo.git(["add", path]);
}

/// A file staged and in no commit, inside a folder where the step puts a file of the folder's
/// name or takes one away, or where it puts a folder: `read-tree` dropped it or swapped it for
/// the step's without a word, as `git checkout` does, and with it went its only copies.
#[tokio::test]
async fn undoing_a_reset_keeps_a_staged_file_where_it_puts_a_folder_or_a_file() {
    // What the commit the reset took away had at `e` and the one before did not, or the other
    // way about, and what is staged once it is gone.
    for (before, after, staged) in [
        (None, Some("e"), "e/z"),
        (None, Some("e/z"), "e"),
        (Some("e"), None, "e/z"),
    ] {
        let mut repo = TestRepo::new().write("a", "a\n");
        if let Some(path) = before {
            repo = repo.write(path, "file\n");
        }
        let repo = repo.commit("c0");
        repo.git(["rm", "-rq", "--ignore-unmatch", "e"]);
        let mut repo = repo.write("a", "changed\n");
        if let Some(path) = after {
            repo = repo.write(path, "file\n");
        }
        let repo = repo.commit("c1");
        let (runner, loc) = open(&repo).await;
        step(
            &repo,
            &loc,
            &runner,
            "reset",
            &["reset", "-q", "--hard", "HEAD~1"],
        )
        .await;
        repo.git(["rm", "-rq", "--ignore-unmatch", "e"]);
        stage_new(&repo, staged, "precious\n");
        if staged == "e" {
            // Its working copy gone, the staged version is the only one.
            std::fs::remove_file(repo.path().join("e")).unwrap();
        }

        assert!(loc.undo_step(&runner, true).await.is_err(), "{staged}");

        assert_eq!(repo.git(["show", &format!(":{staged}")]), "precious");
        assert_eq!(
            repo.git(["rev-parse", "HEAD"]),
            repo.git(["rev-parse", "main"])
        );
        if staged == "e/z" {
            assert_eq!(read(&repo, "e/z"), "precious\n");
        }
    }
}

/// A staged edit, not only a staged file, is in no commit: inside the folder `lib` where the
/// undone reset puts the file `lib` back, `read-tree` dropped it without a word, whether its
/// working copy matched it or was gone.
#[tokio::test]
async fn undoing_a_reset_keeps_a_staged_edit_in_a_folder_where_it_puts_a_file() {
    for copy_kept in [true, false] {
        let repo = TestRepo::new()
            .write("a", "a\n")
            .write("lib/x", "x\n")
            .commit("c0");
        repo.git(["rm", "-rq", "lib"]);
        let repo = repo.write("lib", "file\n").commit("c1");
        let (runner, loc) = open(&repo).await;
        step(
            &repo,
            &loc,
            &runner,
            "reset",
            &["reset", "-q", "--hard", "HEAD~1"],
        )
        .await;
        stage_new(&repo, "lib/x", "my edit\n");
        if !copy_kept {
            std::fs::remove_file(repo.path().join("lib/x")).unwrap();
        }

        assert!(loc.undo_step(&runner, true).await.is_err(), "{copy_kept}");

        assert_eq!(repo.git(["show", ":lib/x"]), "my edit");
    }
}

/// The commit a soft reset took away turned the file `d` into the folder `d`, so `d/x` stays
/// staged and in no commit; undoing the reset puts back that very file, which `read-tree`
/// keeps as it is. Refused as a staged file in the way, with an edit elsewhere to carry.
#[tokio::test]
async fn undoing_a_soft_reset_carries_a_staged_file_the_step_puts_back_as_it_is() {
    let repo = TestRepo::new()
        .write("a", "a\n")
        .write("d", "file\n")
        .commit("c0");
    repo.git(["rm", "-q", "d"]);
    let repo = repo.write("d/x", "x\n").commit("c1");
    let c1 = repo.git(["rev-parse", "HEAD"]);
    let (runner, loc) = open(&repo).await;
    step(
        &repo,
        &loc,
        &runner,
        "reset",
        &["reset", "-q", "--soft", "HEAD~1"],
    )
    .await;
    std::fs::write(repo.path().join("a"), "a\nedit\n").unwrap();

    loc.undo_step(&runner, true).await.unwrap();

    assert_eq!(repo.git(["rev-parse", "HEAD"]), c1);
    assert_eq!(repo.git(["show", ":d/x"]), "x");
    assert_eq!(read(&repo, "a"), "a\nedit\n");
}

#[tokio::test]
async fn redoing_a_commit_keeps_a_staged_file_in_a_folder_where_it_puts_a_file() {
    let repo = TestRepo::new().write("a", "a\n").commit("c0");
    let (runner, loc) = open(&repo).await;
    journaled_commit(&repo, &loc, &runner, &[("e", "file\n")]).await;
    loc.undo_step(&runner, true).await.unwrap();
    repo.git(["rm", "-q", "--cached", "e"]);
    std::fs::remove_file(repo.path().join("e")).unwrap();
    stage_new(&repo, "e/z", "precious\n");

    assert!(loc.undo_step(&runner, false).await.is_err());

    assert_eq!(read(&repo, "e/z"), "precious\n");
    assert_eq!(repo.git(["show", ":e/z"]), "precious");
}

#[tokio::test]
async fn an_undo_onto_a_branch_with_no_commit_keeps_a_staged_file_where_it_puts_one() {
    let repo = TestRepo::new().write("a", "a\n").commit("c0");
    repo.git(["checkout", "-q", "--orphan", "fresh"]);
    stage_new(&repo, "e", "file\n");
    let (runner, loc) = open(&repo).await;
    step(
        &repo,
        &loc,
        &runner,
        "checkout main",
        &["checkout", "-q", "main"],
    )
    .await;
    repo.git(["rm", "-q", "--cached", "e"]);
    std::fs::remove_file(repo.path().join("e")).unwrap();
    stage_new(&repo, "e/z", "precious\n");

    assert!(loc.undo_step(&runner, true).await.is_err());

    assert_eq!(read(&repo, "e/z"), "precious\n");
    assert_eq!(repo.git(["show", ":e/z"]), "precious");
}

/// What the step leaves as it was counts for nothing: a file both commits keep, made a folder
/// and staged since, is left as it is by `read-tree`, and the undo goes ahead with it.
#[tokio::test]
async fn undoing_a_reset_carries_a_staged_folder_over_a_file_the_step_leaves() {
    let repo = TestRepo::new()
        .write("a", "a\n")
        .write("e", "file\n")
        .commit("c0")
        .write("a", "changed\n")
        .commit("c1");
    let (runner, loc) = open(&repo).await;
    step(
        &repo,
        &loc,
        &runner,
        "reset",
        &["reset", "-q", "--hard", "HEAD~1"],
    )
    .await;
    repo.git(["rm", "-q", "e"]);
    stage_new(&repo, "e/z", "precious\n");

    loc.undo_step(&runner, true).await.unwrap();

    assert_eq!(read(&repo, "a"), "changed\n");
    assert_eq!(read(&repo, "e/z"), "precious\n");
    assert_eq!(repo.git(["show", ":e/z"]), "precious");
}

/// A link where the step puts a file, to a file outside with the commit's own content: the
/// content was read through the link and taken for the file already there, and the link was
/// written over with a plain file.
#[cfg(unix)]
#[tokio::test]
async fn undoing_a_reset_does_not_write_over_a_link_to_the_commit_s_content() {
    let repo = TestRepo::new()
        .write("a", "a\n")
        .commit("c0")
        .write("p", "same\n")
        .commit("c1");
    let (runner, loc) = open(&repo).await;
    step(
        &repo,
        &loc,
        &runner,
        "reset",
        &["reset", "-q", "--hard", "HEAD~1"],
    )
    .await;
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("p"), "same\n").unwrap();
    std::os::unix::fs::symlink(outside.path().join("p"), repo.path().join("p")).unwrap();

    assert!(loc.undo_step(&runner, true).await.is_err());

    let kept = std::fs::symlink_metadata(repo.path().join("p")).unwrap();
    assert!(kept.file_type().is_symlink());
}

/// A branch named `--`, which only plumbing makes: past `--end-of-options` git still reads it
/// as the end of the revisions. With a file of that name, going back restored the file and
/// stayed on main, and the reset after it moved main to `--`'s commit, dropping its own.
#[tokio::test]
async fn undoing_a_checkout_from_a_branch_named_dashdash_is_refused() {
    let repo = TestRepo::new()
        .write("--", "dash\n")
        .write("a.txt", "base\n")
        .commit("base");
    let base = repo.git(["rev-parse", "HEAD"]).trim().to_owned();
    repo.git(["update-ref", "refs/heads/--", &base]);
    let repo = repo.write("b.txt", "main\n").commit("on main");
    let main = repo.git(["rev-parse", "HEAD"]).trim().to_owned();
    repo.git(["symbolic-ref", "HEAD", "refs/heads/--"]);
    repo.git(["reset", "-q", "--hard"]);
    let (runner, loc) = open(&repo).await;
    step(
        &repo,
        &loc,
        &runner,
        "checkout main",
        &["checkout", "-q", "main"],
    )
    .await;

    let refused = loc.undo_step(&runner, true).await.unwrap_err();

    assert!(refused.to_string().contains("--"), "{refused}");
    assert_eq!(repo.git(["symbolic-ref", "HEAD"]).trim(), "refs/heads/main");
    assert_eq!(repo.git(["rev-parse", "refs/heads/main"]).trim(), main);
    assert!(repo.path().join("b.txt").exists());
}

/// A step that moved a branch and checked it out, as checking out a request whose branch is
/// here and behind does, is undone with HEAD back first: the branch moved back before the
/// checkout began from its old commit with the new one's files staged, and git refused every
/// time over changes nobody had made.
#[tokio::test]
async fn undoes_a_branch_moved_and_checked_out_in_one_step() {
    let repo = TestRepo::new().write("x.rs", "base\n").commit("base");
    let base = repo.git(["rev-parse", "HEAD"]);
    repo.git(["checkout", "--quiet", "-b", "pr"]);
    let repo = repo.write("x.rs", "request\n").commit("request");
    let request = repo.git(["rev-parse", "HEAD"]);
    repo.git(["checkout", "--quiet", "main"]);
    repo.git(["branch", "--force", "pr", &base]);
    let repo = repo.write("x.rs", "main\n").commit("main");
    let (runner, loc) = open(&repo).await;
    let before = loc.snapshot_refs(&runner).await.unwrap();
    repo.git(["branch", "--force", "pr", &request]);
    repo.git(["checkout", "--quiet", "pr"]);
    let after = loc.snapshot_refs(&runner).await.unwrap();

    loc.restore_refs(&runner, &before, &after, Restore::Worktree, "undo")
        .await
        .unwrap();

    assert_eq!(repo.git(["symbolic-ref", "--short", "HEAD"]), "main");
    assert_eq!(repo.git(["rev-parse", "pr"]), base);
    assert_eq!(repo.git(["status", "--porcelain"]), "");

    loc.restore_refs(&runner, &after, &before, Restore::Worktree, "redo")
        .await
        .unwrap();

    assert_eq!(repo.git(["symbolic-ref", "--short", "HEAD"]), "pr");
    assert_eq!(repo.git(["rev-parse", "pr"]), request);
    assert_eq!(repo.git(["status", "--porcelain"]), "");
}

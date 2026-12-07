//! Every mutating operation, and the stop-resolve-continue and abort paths that the conflict
//! milestone depends on.

use coral_core::CoralError;
use coral_core::conflict::Resolution;
use coral_core::ops::{CommitOpts, MergeMode, OpAction, ResetMode, StashScope};
use coral_core::process::GitRunner;
use coral_core::repo::{Head, OpState, RepoLocation};
use coral_core::testutil::TestRepo;

fn tracked() -> StashScope {
    StashScope::Everything {
        include_untracked: false,
    }
}

fn everything() -> StashScope {
    StashScope::Everything {
        include_untracked: true,
    }
}

async fn open(repo: &TestRepo) -> (GitRunner, RepoLocation) {
    let runner = GitRunner::discover().await.unwrap();
    let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
    (runner, loc)
}

/// Two branches that changed the same line, so merging them conflicts.
fn conflicting() -> TestRepo {
    let r = TestRepo::new().write("f.txt", "base\n").commit("base");
    r.git(["checkout", "--quiet", "-b", "side"]);
    let r = r.write("f.txt", "side\n").commit("side change");
    r.git(["checkout", "--quiet", "main"]);
    r.write("f.txt", "main\n").commit("main change")
}

/// A name the command line took after `--` reached git as an option: a branch or tag named
/// `-f` moved the one named as where it goes, a rename from `-M` took another branch's name
/// with its commits, and a checkout of `-f`, one to a new branch at `-f`, or a soft reset to
/// `--hard` threw an edit away.
#[tokio::test]
async fn a_name_spelled_like_an_option_is_not_read_as_one() {
    let repo = TestRepo::new().write("a.txt", "a\n").commit("first");
    repo.git(["tag", "v1.0"]);
    repo.git(["branch", "old"]);
    repo.git(["branch", "keep"]);
    let repo = repo.write("a.txt", "b\n").commit("second");
    let first = repo.git(["rev-parse", "old"]);
    std::fs::write(repo.path().join("a.txt"), "an edit\n").unwrap();
    let (runner, loc) = open(&repo).await;

    assert!(
        loc.branch_create(&runner, "-f", Some("old"), false)
            .await
            .is_err()
    );
    assert!(
        loc.tag_create(&runner, "-f", Some("v1.0"), None)
            .await
            .is_err()
    );
    assert!(loc.branch_rename(&runner, "-M", "keep").await.is_err());
    assert!(loc.checkout(&runner, "-f").await.is_err());
    assert!(
        loc.branch_create(&runner, "new", Some("-f"), true)
            .await
            .is_err()
    );
    assert!(loc.reset(&runner, "--hard", ResetMode::Soft).await.is_err());

    assert_eq!(repo.git(["rev-parse", "old"]), first);
    assert_eq!(repo.git(["rev-parse", "v1.0^{commit}"]), first);
    assert_eq!(repo.git(["rev-parse", "keep"]), first);
    assert_eq!(repo.git(["symbolic-ref", "--short", "HEAD"]), "main");
    assert_eq!(
        std::fs::read_to_string(repo.path().join("a.txt")).unwrap(),
        "an edit\n"
    );
}

/// `git checkout docs`, with no branch of that name, restores the folder from the index: the
/// edits under it went, said "checked out", and moved nothing an undo could bring back.
#[tokio::test]
async fn a_name_that_is_only_a_folder_is_not_checked_out_over_its_edits() {
    let repo = TestRepo::new()
        .write("docs/a", "one\n")
        .write("docs/b", "two\n")
        .commit("docs");
    std::fs::write(repo.path().join("docs/a"), "edited\n").unwrap();
    std::fs::write(repo.path().join("docs/b"), "edited too\n").unwrap();
    let (runner, loc) = open(&repo).await;

    assert!(loc.checkout(&runner, "docs").await.is_err());

    assert_eq!(
        std::fs::read_to_string(repo.path().join("docs/a")).unwrap(),
        "edited\n"
    );
    assert_eq!(
        std::fs::read_to_string(repo.path().join("docs/b")).unwrap(),
        "edited too\n"
    );
}

/// The name of a branch only a remote has makes one that follows it, as `git checkout` does.
#[tokio::test]
async fn a_branch_only_a_remote_has_is_made_and_checked_out() {
    let (repo, _home, _origin) = coral_core::testutil::with_origin();
    repo.git(["push", "--quiet", "origin", "main:feature"]);
    repo.git(["fetch", "--quiet", "origin"]);
    let (runner, loc) = open(&repo).await;

    loc.checkout(&runner, "feature").await.unwrap();

    assert_eq!(repo.git(["symbolic-ref", "HEAD"]), "refs/heads/feature");
    assert_eq!(
        repo.git(["rev-parse", "--abbrev-ref", "feature@{upstream}"]),
        "origin/feature"
    );
}

/// A rebase, cherry-pick or revert stopped on a conflict, with its resolution staged, and the
/// same operation asked for again with `--skip` as its revision: git read it as the option and
/// dropped the commit along with the resolution.
#[tokio::test]
async fn skip_as_a_revision_leaves_a_stopped_operation_and_its_resolution() {
    for op in ["rebase", "cherry-pick", "revert"] {
        let repo = match op {
            // Taking back the change below one that rewrote the same line.
            "revert" => conflicting().write("f.txt", "later\n").commit("later"),
            _ => conflicting(),
        };
        let (runner, loc) = open(&repo).await;
        let side = repo.git(["rev-parse", "side"]);
        let stopped = match op {
            "rebase" => loc.rebase(&runner, "side", false).await,
            "cherry-pick" => loc.cherry_pick(&runner, &[&side], true, None).await,
            _ => loc.revert(&runner, &["HEAD~1"], None).await,
        };
        assert!(!stopped.unwrap().completed, "{op} stops on the conflict");
        let state = loc.op_state();
        std::fs::write(repo.path().join("f.txt"), "resolved\n").unwrap();
        repo.git(["add", "f.txt"]);

        let _ = match op {
            "rebase" => loc.rebase(&runner, "--skip", false).await,
            "cherry-pick" => loc.cherry_pick(&runner, &["--skip"], true, None).await,
            _ => loc.revert(&runner, &["--skip"], None).await,
        };
        assert_eq!(loc.op_state(), state, "{op} is still stopped");
        assert_eq!(repo.git(["show", ":f.txt"]), "resolved", "{op}");
    }
}

/// `-` is git's name for the branch checked out before, as the first revision of a
/// cherry-pick or revert; read past `--end-of-options`, it was a bad revision.
#[tokio::test]
async fn a_dash_picks_and_reverts_from_the_branch_checked_out_before() {
    let repo = TestRepo::new().write("a.txt", "a\n").commit("first");
    repo.git(["checkout", "--quiet", "-b", "side"]);
    let repo = repo.write("b.txt", "b\n").commit("side work");
    repo.git(["checkout", "--quiet", "main"]);
    let (runner, loc) = open(&repo).await;

    let picked = loc.cherry_pick(&runner, &["-"], true, None).await.unwrap();
    assert!(picked.completed, "{picked:?}");
    assert!(repo.path().join("b.txt").exists());

    repo.git(["checkout", "--quiet", "side"]);
    repo.git(["checkout", "--quiet", "main"]);
    let reverted = loc.revert(&runner, &["-"], None).await.unwrap();
    assert!(reverted.completed, "{reverted:?}");
    assert!(!repo.path().join("b.txt").exists());
}

/// More revisions the command line took after `--`: a merge of `--squash` squashed in the
/// branch's upstream, a rebase from `--root` replayed every commit, and moving tag
/// `--create-reflog` moved the tag named as where it goes.
#[tokio::test]
async fn a_revision_spelled_like_an_option_is_not_read_as_one() {
    let repo = TestRepo::new().write("a.txt", "a\n").commit("first");
    repo.git(["tag", "v1.0"]);
    let first = repo.git(["rev-parse", "HEAD"]);
    repo.git(["checkout", "--quiet", "-b", "feature"]);
    let repo = repo.write("b.txt", "b\n").commit("feature work");
    repo.git(["checkout", "--quiet", "main"]);
    let repo = repo.write("a.txt", "main\n").commit("main work");
    repo.git(["branch", "--quiet", "--set-upstream-to=feature"]);
    let tip = repo.git(["rev-parse", "HEAD"]);
    let (runner, loc) = open(&repo).await;

    let _ = loc.merge(&runner, "--squash", MergeMode::Auto, None).await;
    assert_eq!(
        repo.git(["status", "--porcelain"]),
        "",
        "nothing squashed in"
    );
    let _ = loc.rebase_onto(&runner, "feature", "--root", false).await;
    assert_eq!(repo.git(["rev-parse", "HEAD"]), tip, "nothing replayed");
    let _ = loc.tag_move(&runner, "--create-reflog", "v1.0").await;
    assert_eq!(repo.git(["rev-parse", "v1.0"]), first);
}

/// `-q` as the branch to stop following anything: git read it as the option and stopped the
/// branch checked out following its own.
#[tokio::test]
async fn unsetting_the_upstream_of_a_branch_spelled_like_an_option_leaves_head_s() {
    let repo = TestRepo::new().write("a.txt", "a\n").commit("first");
    repo.git(["branch", "feature"]);
    repo.git(["branch", "--quiet", "--set-upstream-to=feature"]);
    let (runner, loc) = open(&repo).await;

    assert!(loc.unset_upstream(&runner, "-q").await.is_err());
    assert_eq!(
        repo.git(["config", "branch.main.merge"]),
        "refs/heads/feature"
    );
}

#[tokio::test]
async fn commits_amends_and_signs_off() {
    let repo = TestRepo::new().write("a.txt", "1\n");
    let (runner, loc) = open(&repo).await;
    loc.stage(&runner, &["a.txt"]).await.unwrap();

    let oid = loc
        .commit(
            &runner,
            &CommitOpts {
                message: "first".into(),
                ..CommitOpts::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(oid.len(), 40);
    assert_eq!(repo.git(["log", "-1", "--format=%s"]), "first");

    let amended = loc
        .commit(
            &runner,
            &CommitOpts {
                message: "first, reworded".into(),
                amend: true,
                signoff: true,
                ..CommitOpts::default()
            },
        )
        .await
        .unwrap();
    assert_ne!(amended, oid, "amending replaces the commit");
    assert_eq!(
        repo.git(["rev-list", "--count", "HEAD"]),
        "1",
        "and does not add one"
    );
    assert!(
        repo.git(["log", "-1", "--format=%b"])
            .contains("Signed-off-by")
    );
}

#[tokio::test]
async fn commits_with_an_overridden_author() {
    let repo = TestRepo::new().write("a.txt", "1\n");
    let (runner, loc) = open(&repo).await;
    loc.stage(&runner, &["a.txt"]).await.unwrap();

    loc.commit(
        &runner,
        &CommitOpts {
            message: "by someone else".into(),
            author: Some("Ada Lovelace <ada@example.com>".into()),
            ..CommitOpts::default()
        },
    )
    .await
    .unwrap();

    assert_eq!(
        repo.git(["log", "-1", "--format=%an <%ae>"]),
        "Ada Lovelace <ada@example.com>"
    );
    assert_eq!(
        repo.git(["log", "-1", "--format=%cn"]),
        "Coral Fixture",
        "the committer is still us"
    );
}

#[tokio::test]
async fn creates_renames_checks_out_and_deletes_branches() {
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    let (runner, loc) = open(&repo).await;

    loc.branch_create(&runner, "feature", None, false)
        .await
        .unwrap();
    assert!(
        repo.git(["branch", "--list", "feature"])
            .contains("feature")
    );

    loc.branch_rename(&runner, "feature", "renamed")
        .await
        .unwrap();
    loc.checkout(&runner, "renamed").await.unwrap();
    assert_eq!(
        loc.head(&runner).await.unwrap(),
        Head::Branch {
            name: "renamed".into()
        }
    );

    loc.checkout(&runner, "main").await.unwrap();
    loc.branch_delete(&runner, "renamed", false).await.unwrap();
    let output = repo.git(["branch", "--list", "renamed"]);
    assert!(output.is_empty(), "{output:?}");
}

#[tokio::test]
async fn points_a_branch_at_another_remote() {
    let host = TestRepo::new().write("a.txt", "1\n").commit("start");
    let repo = TestRepo::new();
    for remote in ["origin", "upstream"] {
        repo.git(["remote", "add", remote, host.path().to_str().unwrap()]);
        repo.git(["fetch", "--quiet", remote]);
    }
    repo.git([
        "checkout",
        "--quiet",
        "-B",
        "main",
        "--track",
        "origin/main",
    ]);
    let (runner, loc) = open(&repo).await;

    loc.set_upstream(&runner, "main", "upstream/main")
        .await
        .unwrap();
    assert_eq!(
        repo.git(["rev-parse", "--abbrev-ref", "main@{upstream}"])
            .trim(),
        "upstream/main"
    );
}

/// git refuses to delete an unmerged branch without force; that refusal must reach the caller.
#[tokio::test]
async fn refuses_to_delete_an_unmerged_branch_without_force() {
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    let (runner, loc) = open(&repo).await;
    loc.branch_create(&runner, "work", None, true)
        .await
        .unwrap();
    let repo = repo.write("a.txt", "2\n").commit("unmerged work");
    loc.checkout(&runner, "main").await.unwrap();

    assert!(loc.branch_delete(&runner, "work", false).await.is_err());
    loc.branch_delete(&runner, "work", true).await.unwrap();
    let output = repo.git(["branch", "--list", "work"]);
    assert!(output.is_empty(), "{output:?}");
}

/// A repository that signs its tags can still be given one without a message.
///
/// `tag.gpgSign` turns every `git tag` into a signed one, and a signed tag needs a message git
/// would open an editor for. The window pins the editor to a no-op so nothing can hang waiting
/// for one, so the menu entry offering a tag without a message answered "fatal: no tag
/// message?" instead of making a tag. A lightweight tag is a ref and nothing else, with no
/// object for a signature to sit on, which is what it now says.
#[tokio::test]
async fn a_tag_without_a_message_is_made_even_where_tags_are_signed() {
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    repo.git(["config", "tag.gpgSign", "true"]);
    // A signing program that is not there, so a tag that tried to be signed would fail rather
    // than quietly succeed and make the test prove nothing.
    repo.git(["config", "gpg.program", "definitely-not-a-program"]);
    let (runner, loc) = open(&repo).await;

    loc.tag_create(&runner, "light", None, None).await.unwrap();

    assert_eq!(repo.git(["cat-file", "-t", "light"]), "commit");
    assert!(
        loc.tag_create(&runner, "heavy", None, Some("a release"))
            .await
            .is_err(),
        "one with a message is still signed, and signing is what fails here"
    );
}

#[tokio::test]
async fn creates_lightweight_and_annotated_tags() {
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    let (runner, loc) = open(&repo).await;

    loc.tag_create(&runner, "light", None, None).await.unwrap();
    loc.tag_create(&runner, "heavy", None, Some("a release"))
        .await
        .unwrap();

    assert_eq!(repo.git(["cat-file", "-t", "light"]), "commit");
    assert_eq!(
        repo.git(["cat-file", "-t", "heavy"]),
        "tag",
        "a message makes it annotated"
    );

    loc.tag_delete(&runner, "light").await.unwrap();
    let output = repo.git(["tag", "--list", "light"]);
    assert!(output.is_empty(), "{output:?}");
}

#[tokio::test]
async fn stashes_applies_pops_and_drops() {
    let repo = TestRepo::new().write("a.txt", "committed\n").commit("base");
    let repo = repo.write("a.txt", "work in progress\n");
    let (runner, loc) = open(&repo).await;

    loc.stash_push(&runner, Some("wip"), &tracked())
        .await
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(repo.path().join("a.txt")).unwrap(),
        "committed\n"
    );
    assert!(repo.git(["stash", "list"]).contains("wip"));

    loc.stash_apply(&runner, 0, false).await.unwrap();
    assert_eq!(
        std::fs::read_to_string(repo.path().join("a.txt")).unwrap(),
        "work in progress\n"
    );
    assert!(
        !repo.git(["stash", "list"]).is_empty(),
        "apply keeps the entry"
    );

    loc.stash_drop(&runner, 0).await.unwrap();
    let output = repo.git(["stash", "list"]);
    assert!(output.is_empty(), "{output:?}");
}

/// After a pull that stashed around uncommitted work, or a pop, the side coming in is the
/// user's own work. It was called "the incoming change", beside the branch name on the side
/// that had just been pulled.
#[tokio::test]
async fn a_stash_that_lands_on_conflicts_is_named_as_the_stash() {
    let repo = TestRepo::new().write("a.txt", "base\n").commit("base");
    let repo = repo.write("a.txt", "mine\n");
    let (runner, loc) = open(&repo).await;
    loc.stash_push(&runner, None, &tracked()).await.unwrap();
    let _repo = repo.write("a.txt", "theirs\n").commit("pulled");
    loc.stash_apply(&runner, 0, true).await.unwrap();

    let op = loc.operation(&runner).await.unwrap();
    assert_eq!(op.labels.theirs, "your stashed changes");
}

#[tokio::test]
async fn a_stash_that_lands_on_conflicts_has_stopped_rather_than_failed() {
    // git exits 1 either way. Reported as a failure it read "Something went wrong" in red, for
    // a situation git itself recovers from: both sides are in the file and the entry is kept.
    //
    // The message is the other half. git explains a conflicting pop on stdout and says nothing
    // at all on stderr, so a report that reads only stderr says that something failed and then
    // refuses to say what.
    let repo = TestRepo::new()
        .write(
            "a.txt", "base
",
        )
        .commit("base");
    let repo = repo.write(
        "a.txt", "stashed
",
    );
    let (runner, loc) = open(&repo).await;
    loc.stash_push(&runner, None, &tracked()).await.unwrap();
    let repo = repo
        .write(
            "a.txt",
            "committed over it
",
        )
        .commit("moved on");

    let outcome = loc
        .stash_apply(&runner, 0, true)
        .await
        .expect("a conflict is an outcome, not an error");

    assert!(!outcome.completed);
    assert_eq!(outcome.conflicts, ["a.txt"]);
    // Not `contains("CONFLICT")`. git 2.43 prints its CONFLICT lines through `--quiet` and
    // git 2.55 suppresses them, leaving only "The stash entry is kept in case you need it
    // again." What holds on both is that git says something rather than nothing, and that the
    // paths come from the repository rather than from git's prose, which is the assertion above.
    assert!(
        !outcome.message.trim().is_empty(),
        "git's own words reach the user: {}",
        outcome.message
    );
    assert!(
        std::fs::read_to_string(repo.path().join("a.txt"))
            .unwrap()
            .contains("<<<<<<<"),
        "both sides are in the file"
    );
    assert!(
        !repo.git(["stash", "list"]).is_empty(),
        "a pop that conflicted keeps the entry"
    );
}

#[tokio::test]
async fn a_stash_that_applies_cleanly_is_a_completed_outcome() {
    let repo = TestRepo::new()
        .write(
            "a.txt", "base
",
        )
        .commit("base");
    let repo = repo.write(
        "b.txt", "new
",
    );
    let (runner, loc) = open(&repo).await;
    loc.stash_push(&runner, None, &everything()).await.unwrap();

    let outcome = loc.stash_apply(&runner, 0, true).await.unwrap();
    assert!(outcome.completed);
    assert!(outcome.conflicts.is_empty(), "{:?}", outcome.conflicts);
    assert!(
        repo.git(["stash", "list"]).is_empty(),
        "a clean pop drops it"
    );
}

#[tokio::test]
async fn stashes_untracked_files_only_when_asked() {
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    let repo = repo.write("untracked.txt", "u\n");
    let (runner, loc) = open(&repo).await;

    loc.stash_push(&runner, None, &tracked()).await.unwrap();
    assert!(
        repo.path().join("untracked.txt").exists(),
        "left alone by default"
    );

    loc.stash_push(&runner, None, &everything()).await.unwrap();
    assert!(
        !repo.path().join("untracked.txt").exists(),
        "taken with --include-untracked"
    );
}

#[tokio::test]
async fn resets_soft_mixed_and_hard() {
    let repo = TestRepo::new().write("a.txt", "one\n").commit("first");
    let repo = repo.write("a.txt", "two\n").commit("second");
    let (runner, loc) = open(&repo).await;

    loc.reset(&runner, "HEAD~1", ResetMode::Soft).await.unwrap();
    assert_eq!(repo.git(["rev-list", "--count", "HEAD"]), "1");
    assert_eq!(repo.git(["show", ":a.txt"]), "two", "soft keeps the index");

    loc.reset(&runner, "HEAD", ResetMode::Mixed).await.unwrap();
    assert_eq!(
        repo.git(["show", ":a.txt"]),
        "one",
        "mixed resets the index"
    );
    assert_eq!(
        std::fs::read_to_string(repo.path().join("a.txt")).unwrap(),
        "two\n",
        "but not the worktree"
    );

    loc.reset(&runner, "HEAD", ResetMode::Hard).await.unwrap();
    assert_eq!(
        std::fs::read_to_string(repo.path().join("a.txt")).unwrap(),
        "one\n"
    );
}

#[tokio::test]
async fn merges_cleanly_and_records_a_merge_commit() {
    let repo = TestRepo::new().write("shared.txt", "base\n").commit("base");
    repo.git(["checkout", "--quiet", "-b", "side"]);
    let repo = repo.write("side.txt", "s\n").commit("side");
    repo.git(["checkout", "--quiet", "main"]);
    let repo = repo.write("main.txt", "m\n").commit("main");

    let (runner, loc) = open(&repo).await;
    let outcome = loc
        .merge(&runner, "side", MergeMode::NoFf, Some("merge side"))
        .await
        .unwrap();

    assert!(outcome.completed);
    assert!(outcome.conflicts.is_empty(), "{:?}", outcome.conflicts);
    assert_eq!(loc.op_state(), OpState::Clean);
    assert_eq!(repo.git(["rev-list", "--count", "--merges", "HEAD"]), "1");
}

/// git has no `merge --skip`: asked for, its "unknown option" came back as a stop.
#[tokio::test]
async fn skipping_a_merge_is_refused_and_leaves_it_stopped() {
    let repo = conflicting();
    let (runner, loc) = open(&repo).await;
    loc.merge(&runner, "side", MergeMode::Auto, None)
        .await
        .unwrap();

    let skipped = loc.op(&runner, OpAction::Skip).await;

    assert!(
        matches!(skipped, Err(coral_core::CoralError::Refused { .. })),
        "{skipped:?}"
    );
    assert_eq!(loc.op_state(), OpState::Merge);
}

/// A merge asked for by a ref's full name is recorded as git records one typed by its short
/// name, the shortest that still means that ref: handed on, the full name went into the message
/// for good, `Merge branch 'refs/heads/side'`.
#[tokio::test]
async fn a_merge_by_full_name_is_recorded_by_the_shortest_name_that_means_it() {
    let repo = TestRepo::new().write("shared.txt", "base\n").commit("base");
    repo.git(["checkout", "--quiet", "-b", "side"]);
    let repo = repo.write("side.txt", "s\n").commit("side");
    repo.git(["checkout", "--quiet", "-b", "v1"]);
    let repo = repo.write("v1.txt", "v\n").commit("v1 branch");
    repo.git(["tag", "v1", "main"]);
    repo.git(["checkout", "--quiet", "main"]);
    let repo = repo.write("main.txt", "m\n").commit("main");
    let (runner, loc) = open(&repo).await;
    let start = repo.git(["rev-parse", "main"]);

    repo.git(["branch", "RELEASE", "side"]);
    for (full, said) in [
        ("refs/heads/side", "Merge branch 'side'"),
        ("refs/heads/v1", "Merge branch 'heads/v1'"),
        ("refs/heads/RELEASE", "Merge branch 'RELEASE'"),
    ] {
        repo.git(["reset", "--quiet", "--hard", &start]);
        let outcome = loc
            .merge(&runner, full, MergeMode::NoFf, None)
            .await
            .unwrap();

        assert!(outcome.completed);
        assert_eq!(repo.git(["log", "-1", "--format=%s"]), said);
        assert_eq!(
            repo.git(["rev-parse", "HEAD^2"]),
            repo.git(["rev-parse", full])
        );
    }
}

/// A short name git reads as something else stays full: `@` is HEAD, a full commit id that
/// commit, `-` the branch checked out before, and `FETCH_HEAD` the file a fetch leaves.
#[tokio::test]
async fn a_merge_by_full_name_keeps_it_where_the_short_one_means_something_else() {
    let repo = TestRepo::new().write("base.txt", "base\n").commit("base");
    repo.git(["checkout", "--quiet", "-b", "decoy"]);
    let repo = repo.write("decoy.txt", "d\n").commit("decoy");
    let decoy = repo.git(["rev-parse", "HEAD"]);
    repo.git(["checkout", "--quiet", "-b", "side", "main"]);
    let repo = repo.write("side.txt", "s\n").commit("side");
    for name in ["@", decoy.as_str(), "FETCH_HEAD"] {
        repo.git(["branch", "--end-of-options", name, "side"]);
    }
    repo.git(["update-ref", "refs/tags/-", "side"]);
    repo.git(["checkout", "--quiet", "decoy"]);
    repo.git(["checkout", "--quiet", "main"]);
    let repo = repo.write("main.txt", "m\n").commit("main");
    let (runner, loc) = open(&repo).await;
    let side = repo.git(["rev-parse", "side"]);
    let start = repo.git(["rev-parse", "main"]);

    for full in [
        "refs/heads/@".to_owned(),
        format!("refs/heads/{decoy}"),
        "refs/heads/FETCH_HEAD".to_owned(),
        "refs/tags/-".to_owned(),
    ] {
        repo.git(["reset", "--quiet", "--hard", &start]);
        let outcome = loc
            .merge(&runner, &full, MergeMode::NoFf, None)
            .await
            .unwrap();

        assert!(outcome.completed, "{full}");
        assert_eq!(repo.git(["rev-parse", "HEAD^2"]), side, "{full}");
    }
}

/// A merge that conflicts is an outcome, not an error: git exits non-zero for both a conflict
/// and a genuine failure, so only the repository's own state tells them apart.
#[tokio::test]
async fn a_conflicting_merge_reports_conflicts_rather_than_failing() {
    let repo = conflicting();
    let (runner, loc) = open(&repo).await;

    let outcome = loc
        .merge(&runner, "side", MergeMode::Auto, None)
        .await
        .unwrap();

    assert!(!outcome.completed);
    assert_eq!(outcome.conflicts, vec!["f.txt"]);
    assert_eq!(outcome.state, OpState::Merge);
}

#[tokio::test]
async fn resolves_a_conflict_and_continues() {
    let repo = conflicting();
    let (runner, loc) = open(&repo).await;
    let stopped = loc
        .merge(&runner, "side", MergeMode::Auto, None)
        .await
        .unwrap();
    assert!(!stopped.completed);

    std::fs::write(repo.path().join("f.txt"), "resolved\n").unwrap();
    loc.stage(&runner, &["f.txt"]).await.unwrap();
    let done = loc.op(&runner, OpAction::Continue).await.unwrap();

    assert!(done.completed, "continue should finish the merge");
    assert_eq!(loc.op_state(), OpState::Clean);
    assert_eq!(repo.git(["rev-list", "--count", "--merges", "HEAD"]), "1");
}

#[tokio::test]
async fn aborts_a_conflicting_merge_back_to_the_branch_tip() {
    let repo = conflicting();
    let before = repo.git(["rev-parse", "HEAD"]);
    let (runner, loc) = open(&repo).await;

    loc.merge(&runner, "side", MergeMode::Auto, None)
        .await
        .unwrap();
    let aborted = loc.op(&runner, OpAction::Abort).await.unwrap();

    assert!(aborted.completed);
    assert_eq!(loc.op_state(), OpState::Clean);
    assert_eq!(repo.git(["rev-parse", "HEAD"]), before);
    assert_eq!(
        std::fs::read_to_string(repo.path().join("f.txt")).unwrap(),
        "main\n"
    );
}

#[tokio::test]
async fn a_fast_forward_only_merge_refuses_to_diverge() {
    let repo = conflicting();
    let (runner, loc) = open(&repo).await;

    assert!(
        loc.merge(&runner, "side", MergeMode::FfOnly, None)
            .await
            .is_err()
    );
    assert_eq!(
        loc.op_state(),
        OpState::Clean,
        "a refused merge leaves nothing behind"
    );
}

/// A branch that is only behind, which is what fast-forward is for.
fn behind() -> TestRepo {
    let r = TestRepo::new().write("f.txt", "base\n").commit("base");
    r.git(["checkout", "--quiet", "-b", "side"]);
    let r = r.write("f.txt", "ahead\n").commit("side change");
    r.git(["checkout", "--quiet", "main"]);
    r
}

#[tokio::test]
async fn a_fast_forward_only_merge_moves_the_branch_when_it_can() {
    let repo = behind();
    let (runner, loc) = open(&repo).await;

    let outcome = loc
        .merge(&runner, "side", MergeMode::FfOnly, None)
        .await
        .unwrap();
    assert!(outcome.completed);
    assert_eq!(
        repo.git(["rev-parse", "HEAD"]),
        repo.git(["rev-parse", "side"]),
        "the branch is the other one now"
    );
    assert_eq!(
        repo.git(["rev-list", "--count", "--merges", "HEAD"]),
        "0",
        "and no merge commit was made"
    );
}

#[tokio::test]
async fn a_squash_merge_stages_the_change_without_committing_it() {
    let repo = TestRepo::new().write("f.txt", "base\n").commit("base");
    repo.git(["checkout", "--quiet", "-b", "side"]);
    let repo = repo.write("g.txt", "theirs\n").commit("side change");
    repo.git(["checkout", "--quiet", "main"]);
    let (runner, loc) = open(&repo).await;

    loc.merge(&runner, "side", MergeMode::Squash, None)
        .await
        .unwrap();

    assert_eq!(repo.git(["show", ":g.txt"]), "theirs");
    assert_eq!(
        repo.git(["rev-list", "--count", "HEAD"]),
        "1",
        "nothing was committed"
    );
}

/// Two commits that both touch the line the other branch changed.
///
/// The one scenario a rebase has to get right and the hardest to get right: it stops once per
/// conflicting commit, and continuing lands on the next rather than finishing.
fn two_conflicting_commits() -> TestRepo {
    let r = TestRepo::new().write("f.txt", "base\n").commit("base");
    r.git(["checkout", "--quiet", "-b", "side"]);
    let r = r.write("f.txt", "theirs\n").commit("their change");
    r.git(["checkout", "--quiet", "main"]);
    let r = r.write("f.txt", "ours one\n").commit("our first change");
    r.write("f.txt", "ours two\n").commit("our second change")
}

#[tokio::test]
async fn a_rebase_stops_once_for_every_commit_that_conflicts() {
    let repo = two_conflicting_commits();
    let (runner, loc) = open(&repo).await;

    let first = loc.rebase(&runner, "side", false).await.unwrap();
    assert!(!first.completed);
    assert!(
        first.message.contains("our first change"),
        "it says which commit stopped it: {}",
        first.message
    );

    // The upstream side, which is not what the second commit was written against — so that
    // one cannot apply either. Taking the replayed side would leave the file exactly as the
    // next commit expects, and the rebase would sail through it.
    loc.resolve(&runner, "f.txt", &Resolution::TakeOurs)
        .await
        .unwrap();
    let second = loc.op(&runner, OpAction::Continue).await.unwrap();
    assert!(
        !second.completed,
        "continuing lands on the next conflicting commit, it does not finish"
    );
    assert_eq!(second.state, OpState::Rebase);
    assert_eq!(second.conflicts, vec!["f.txt"]);
    assert!(
        second.message.contains("our second change"),
        "and names that one: {}",
        second.message
    );

    loc.resolve(&runner, "f.txt", &Resolution::TakeTheirs)
        .await
        .unwrap();
    let done = loc.op(&runner, OpAction::Continue).await.unwrap();
    assert!(done.completed);
    assert_eq!(loc.op_state(), OpState::Clean);
    assert_eq!(
        repo.git(["rev-parse", "--abbrev-ref", "HEAD"]),
        "main",
        "and it lands back on the branch it started from"
    );
    // Resolving the first one to the upstream's own content left it with nothing to say, and
    // git drops a commit that comes out empty. The second is replayed on top, which is the
    // part that matters: the rebase ran to the end rather than stopping for good.
    assert_eq!(
        repo.git(["log", "--format=%s", "-2"]),
        "our second change\ntheir change"
    );
}

#[tokio::test]
async fn a_rebase_can_skip_the_commit_that_will_not_apply() {
    let repo = two_conflicting_commits();
    let (runner, loc) = open(&repo).await;

    let stopped = loc.rebase(&runner, "side", false).await.unwrap();
    assert!(!stopped.completed);

    // Dropping the commit rather than resolving it, which is what git's --skip does and what
    // the window offers beside Continue.
    let next = loc.op(&runner, OpAction::Skip).await.unwrap();
    assert!(!next.completed, "the second commit conflicts as well");

    loc.resolve(&runner, "f.txt", &Resolution::TakeTheirs)
        .await
        .unwrap();
    let done = loc.op(&runner, OpAction::Continue).await.unwrap();
    assert!(done.completed);
    assert_eq!(
        repo.git(["log", "--format=%s", "-2"]),
        "our second change\ntheir change",
        "the skipped commit is gone and the other one is not"
    );
}

#[tokio::test]
async fn a_rebase_aborted_mid_conflict_leaves_the_branch_where_it_was() {
    let repo = two_conflicting_commits();
    let (runner, loc) = open(&repo).await;
    let before = repo.git(["rev-parse", "main"]);

    loc.rebase(&runner, "side", false).await.unwrap();
    loc.op(&runner, OpAction::Abort).await.unwrap();

    assert_eq!(loc.op_state(), OpState::Clean);
    assert_eq!(repo.git(["rev-parse", "main"]), before);
    assert_eq!(repo.git(["rev-parse", "--abbrev-ref", "HEAD"]), "main");
}

#[tokio::test]
async fn a_conflicting_merge_resolved_with_both_sides_records_the_merge() {
    let repo = conflicting();
    let (runner, loc) = open(&repo).await;

    let stopped = loc
        .merge(&runner, "side", MergeMode::Auto, None)
        .await
        .unwrap();
    assert!(!stopped.completed);

    // Both lines kept, in the order the window would have taken them: this is the resolution
    // that neither `--ours` nor `--theirs` can express.
    loc.resolve(
        &runner,
        "f.txt",
        &Resolution::Content("side\nmain\n".into()),
    )
    .await
    .unwrap();
    let done = loc.op(&runner, OpAction::Continue).await.unwrap();
    assert!(done.completed);

    assert_eq!(
        repo.git(["show", "HEAD:f.txt"]),
        "side\nmain",
        "the file is what was written, not one side of it"
    );
    assert_eq!(
        repo.git(["rev-list", "--parents", "-n", "1", "HEAD"])
            .split_whitespace()
            .count(),
        3,
        "and the commit has both parents"
    );
}

#[tokio::test]
async fn rebases_and_stops_on_conflict() {
    let repo = conflicting();
    let (runner, loc) = open(&repo).await;

    let outcome = loc.rebase(&runner, "side", false).await.unwrap();
    assert!(!outcome.completed);
    assert_eq!(outcome.state, OpState::Rebase);
    assert_eq!(outcome.conflicts, vec!["f.txt"]);

    let aborted = loc.op(&runner, OpAction::Abort).await.unwrap();
    assert!(aborted.completed);
    assert_eq!(loc.op_state(), OpState::Clean);
}

#[tokio::test]
async fn cherry_picks_and_reverts() {
    let repo = TestRepo::new().write("a.txt", "base\n").commit("base");
    repo.git(["checkout", "--quiet", "-b", "side"]);
    let repo = repo.write("b.txt", "from side\n").commit("side work");
    let picked = repo.git(["rev-parse", "HEAD"]);
    repo.git(["checkout", "--quiet", "main"]);

    let (runner, loc) = open(&repo).await;
    let out = loc
        .cherry_pick(&runner, &[&picked], true, None)
        .await
        .unwrap();
    assert!(out.completed);
    assert!(repo.path().join("b.txt").exists());

    let out = loc.revert(&runner, &["HEAD"], None).await.unwrap();
    assert!(out.completed);
    assert!(!repo.path().join("b.txt").exists(), "the revert undid it");
}

#[tokio::test]
async fn reverts_a_merge_when_told_which_side_to_keep() {
    // A merge has two sides, so undoing it means keeping one. Asked without a mainline git
    // refuses with "is a merge but no -m option was given", which is a sentence about its
    // command line rather than about the repository — and that is what the window handed over.
    let repo = TestRepo::new().write("a.txt", "base\n").commit("base");
    repo.git(["checkout", "--quiet", "-b", "side"]);
    let repo = repo.write("b.txt", "from side\n").commit("side work");
    repo.git(["checkout", "--quiet", "main"]);
    repo.git(["merge", "--quiet", "--no-ff", "-m", "merge side", "side"]);
    assert!(repo.path().join("b.txt").exists());

    let (runner, loc) = open(&repo).await;
    assert!(
        loc.revert(&runner, &["HEAD"], None).await.is_err(),
        "git refuses a merge with no mainline named"
    );

    let out = loc.revert(&runner, &["HEAD"], Some(1)).await.unwrap();
    assert!(out.completed);
    assert!(
        !repo.path().join("b.txt").exists(),
        "keeping the first parent undoes what the other side brought"
    );
}

#[tokio::test]
async fn cherry_picks_a_merge_when_told_which_side_to_keep() {
    let repo = TestRepo::new().write("a.txt", "base\n").commit("base");
    let base = repo.git(["rev-parse", "HEAD"]);
    repo.git(["checkout", "--quiet", "-b", "side"]);
    let repo = repo.write("b.txt", "from side\n").commit("side work");
    repo.git(["checkout", "--quiet", "main"]);
    let repo = repo.write("c.txt", "on main\n").commit("main work");
    repo.git(["merge", "--quiet", "--no-ff", "-m", "merge side", "side"]);
    let merge = repo.git(["rev-parse", "HEAD"]);
    repo.git(["checkout", "--quiet", "-b", "elsewhere", &base]);

    let (runner, loc) = open(&repo).await;
    assert!(
        loc.cherry_pick(&runner, &[&merge], true, None)
            .await
            .is_err(),
        "git refuses a merge with no mainline named"
    );

    let out = loc
        .cherry_pick(&runner, &[&merge], true, Some(1))
        .await
        .unwrap();
    assert!(out.completed);
    assert!(repo.path().join("b.txt").exists());
}

#[tokio::test]
async fn cherry_picks_without_committing_when_asked() {
    // For someone who wants to change it, split it, or fold it into something else before
    // anything is recorded. The changes are in the index; HEAD has not moved.
    let repo = TestRepo::new().write("a.txt", "base\n").commit("base");
    repo.git(["checkout", "--quiet", "-b", "side"]);
    let repo = repo.write("b.txt", "from side\n").commit("side work");
    let picked = repo.git(["rev-parse", "HEAD"]);
    repo.git(["checkout", "--quiet", "main"]);
    let before = repo.git(["rev-parse", "HEAD"]);

    let (runner, loc) = open(&repo).await;
    let out = loc
        .cherry_pick(&runner, &[&picked], false, None)
        .await
        .unwrap();

    assert!(out.completed);
    assert!(repo.path().join("b.txt").exists(), "the change is on disk");
    assert_eq!(repo.git(["rev-parse", "HEAD"]), before, "and not committed");
    assert!(
        repo.git(["status", "--porcelain"]).contains("A  b.txt"),
        "and staged: {}",
        repo.git(["status", "--porcelain"])
    );
}

/// git leaves only the last commit's message for several picked without committing, so
/// the box offered "Start a change log" for a change that was also the division it came with.
#[tokio::test]
async fn several_picked_without_committing_offer_every_message_oldest_first() {
    let repo = TestRepo::new().write("a.txt", "base\n").commit("base");
    repo.git(["checkout", "--quiet", "-b", "side"]);
    let repo = repo.write("b.txt", "b\n").commit("Add b\n\nWhy b.");
    let first = repo.git(["rev-parse", "HEAD"]);
    let repo = repo.write("c.txt", "c\n").commit("Add c");
    let second = repo.git(["rev-parse", "HEAD"]);
    repo.git(["checkout", "--quiet", "main"]);

    let (runner, loc) = open(&repo).await;
    let out = loc
        .cherry_pick(&runner, &[&first, &second], false, None)
        .await
        .unwrap();

    assert!(out.completed);
    let op = loc.operation(&runner).await.unwrap();
    assert_eq!(op.prepared.as_deref(), Some("Add b\n\nWhy b.\n\nAdd c"));
}

#[tokio::test]
async fn a_conflicting_cherry_pick_stops_and_says_which_file() {
    // The case the window has to show a merge tool for. git leaves the pick in progress, so it
    // can be resolved and continued exactly like a merge.
    let repo = TestRepo::new().write("a.txt", "base\n").commit("base");
    repo.git(["checkout", "--quiet", "-b", "side"]);
    let repo = repo.write("a.txt", "from side\n").commit("side work");
    let picked = repo.git(["rev-parse", "HEAD"]);
    repo.git(["checkout", "--quiet", "main"]);
    let repo = repo.write("a.txt", "from main\n").commit("main work");

    let (runner, loc) = open(&repo).await;
    let out = loc
        .cherry_pick(&runner, &[&picked], true, None)
        .await
        .unwrap();

    assert!(!out.completed, "it stopped");
    assert_eq!(out.conflicts, vec!["a.txt".to_owned()]);
    assert_eq!(
        loc.op_state(),
        OpState::CherryPick,
        "and git knows what is in progress, so it can be continued or abandoned"
    );
}

#[tokio::test]
async fn a_conflicting_cherry_pick_can_be_resolved_and_continued() {
    let repo = TestRepo::new().write("a.txt", "base\n").commit("base");
    repo.git(["checkout", "--quiet", "-b", "side"]);
    let repo = repo.write("a.txt", "from side\n").commit("side work");
    let picked = repo.git(["rev-parse", "HEAD"]);
    repo.git(["checkout", "--quiet", "main"]);
    let repo = repo.write("a.txt", "from main\n").commit("main work");

    let (runner, loc) = open(&repo).await;
    loc.cherry_pick(&runner, &[&picked], true, None)
        .await
        .unwrap();

    std::fs::write(repo.path().join("a.txt"), "settled\n").unwrap();
    loc.stage(&runner, &["a.txt"]).await.unwrap();
    let out = loc.op(&runner, OpAction::Continue).await.unwrap();

    assert!(out.completed);
    assert_eq!(loc.op_state(), OpState::Clean);
    assert_eq!(
        std::fs::read_to_string(repo.path().join("a.txt")).unwrap(),
        "settled\n"
    );
}

#[tokio::test]
async fn a_conflicting_cherry_pick_can_be_abandoned() {
    let repo = TestRepo::new().write("a.txt", "base\n").commit("base");
    repo.git(["checkout", "--quiet", "-b", "side"]);
    let repo = repo.write("a.txt", "from side\n").commit("side work");
    let picked = repo.git(["rev-parse", "HEAD"]);
    repo.git(["checkout", "--quiet", "main"]);
    let repo = repo.write("a.txt", "from main\n").commit("main work");
    let before = repo.git(["rev-parse", "HEAD"]);

    let (runner, loc) = open(&repo).await;
    loc.cherry_pick(&runner, &[&picked], true, None)
        .await
        .unwrap();
    loc.op(&runner, OpAction::Abort).await.unwrap();

    assert_eq!(repo.git(["rev-parse", "HEAD"]), before);
    assert_eq!(
        std::fs::read_to_string(repo.path().join("a.txt")).unwrap(),
        "from main\n",
        "the working copy is as it was"
    );
    assert_eq!(loc.op_state(), OpState::Clean);
}

#[tokio::test]
async fn continuing_with_nothing_in_progress_is_an_error() {
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    let (runner, loc) = open(&repo).await;

    let err = loc.op(&runner, OpAction::Continue).await.unwrap_err();
    assert_eq!(err.code(), "refused");
}

/// Three changed files and a new one; the stash takes the two named and leaves the rest.
#[tokio::test]
async fn stashes_only_the_files_it_is_given() {
    let repo = TestRepo::new()
        .write("a.txt", "a\n")
        .write("b.txt", "b\n")
        .write("c.txt", "c\n")
        .commit("start")
        .write("a.txt", "a changed\n")
        .write("b.txt", "b changed\n")
        .write("c.txt", "c changed\n")
        .write("new.txt", "new\n");
    let (runner, loc) = open(&repo).await;

    let scope = StashScope::Paths(vec!["a.txt".into(), "new.txt".into()]);
    loc.stash_push(&runner, Some("two of them"), &scope)
        .await
        .unwrap();

    let read = |p: &str| std::fs::read_to_string(repo.path().join(p)).ok();
    assert_eq!(
        read("a.txt").as_deref(),
        Some("a\n"),
        "stashed, so back as committed"
    );
    assert_eq!(read("new.txt"), None, "a new file named is stashed too");
    assert_eq!(
        read("b.txt").as_deref(),
        Some("b changed\n"),
        "not named, left alone"
    );
    assert_eq!(read("c.txt").as_deref(), Some("c changed\n"));

    let stashed = repo.git([
        "stash",
        "show",
        "--include-untracked",
        "--name-only",
        "stash@{0}",
    ]);
    let mut names: Vec<&str> = stashed.lines().collect();
    names.sort_unstable();
    assert_eq!(names, ["a.txt", "new.txt"]);
}

/// A name with glob characters in it is that file, not a pattern matching others.
///
/// Not on Windows, which does not allow `*` in a file name, so the case cannot arise there.
#[cfg(not(windows))]
#[tokio::test]
async fn a_path_is_matched_literally() {
    let repo = TestRepo::new()
        .write("a*.txt", "star\n")
        .write("ab.txt", "ab\n")
        .commit("start")
        .write("a*.txt", "star changed\n")
        .write("ab.txt", "ab changed\n");
    let (runner, loc) = open(&repo).await;
    loc.stash_push(&runner, None, &StashScope::Paths(vec!["a*.txt".into()]))
        .await
        .unwrap();
    let read = |p: &str| std::fs::read_to_string(repo.path().join(p)).unwrap();
    assert_eq!(read("a*.txt"), "star\n");
    assert_eq!(
        read("ab.txt"),
        "ab changed\n",
        "a glob would have taken this too"
    );
}

/// Staged changes go; what is unstaged in the same file and elsewhere stays.
#[tokio::test]
async fn stashes_only_what_is_staged() {
    let repo = TestRepo::new()
        .write("a.txt", "a\n")
        .write("b.txt", "b\n")
        .commit("start")
        .write("a.txt", "a staged\n")
        .write("b.txt", "b unstaged\n");
    repo.git(["add", "a.txt"]);
    let (runner, loc) = open(&repo).await;

    loc.stash_push(&runner, None, &StashScope::Staged)
        .await
        .unwrap();

    let read = |p: &str| std::fs::read_to_string(repo.path().join(p)).unwrap();
    assert_eq!(read("a.txt"), "a\n");
    assert_eq!(read("b.txt"), "b unstaged\n");
    assert_eq!(
        repo.git(["diff", "--cached", "--name-only"]).trim(),
        "",
        "nothing staged now"
    );
    let stashed = repo.git(["stash", "show", "--name-only", "stash@{0}"]);
    assert_eq!(stashed.trim(), "a.txt");
}

/// A staged rename is stashed by its new name. git will not take the old one: a pathspec that
/// matches nothing on disk or in the index is refused, and after `git mv` it is in neither. The
/// deletion of the old name stays staged until the stash comes back.
#[tokio::test]
async fn stashes_a_rename_by_its_new_name() {
    let repo = TestRepo::new()
        .write("old.txt", "contents\n")
        .write("other.txt", "other\n")
        .commit("start")
        .write("other.txt", "other changed\n");
    repo.git(["mv", "old.txt", "new.txt"]);
    let (runner, loc) = open(&repo).await;

    let refused = loc
        .stash_push(
            &runner,
            None,
            &StashScope::Paths(vec!["new.txt".into(), "old.txt".into()]),
        )
        .await;
    assert!(refused.is_err(), "git refuses the old name");

    loc.stash_push(&runner, None, &StashScope::Paths(vec!["new.txt".into()]))
        .await
        .unwrap();
    assert!(!repo.path().join("new.txt").exists(), "stashed");
    assert!(
        !repo.path().join("old.txt").exists(),
        "its deletion is still staged"
    );
    assert_eq!(
        std::fs::read_to_string(repo.path().join("other.txt")).unwrap(),
        "other changed\n"
    );
    loc.stash_apply(&runner, 0, true).await.unwrap();
    assert_eq!(
        std::fs::read_to_string(repo.path().join("new.txt")).unwrap(),
        "contents\n",
        "and comes back with the stash"
    );
}

/// Several commits from another branch, as the graph's picked set sends them: oldest first.
#[tokio::test]
async fn cherry_picks_several_commits_in_order_and_reverts_them_newest_first() {
    let r = TestRepo::new().write("f.txt", "base\n").commit("base");
    r.git(["checkout", "--quiet", "-b", "side"]);
    let r = r.write("f.txt", "one\n").commit("one");
    let r = r.write("f.txt", "two\n").commit("two");
    let r = r.write("f.txt", "three\n").commit("three");
    r.git(["checkout", "--quiet", "main"]);
    let (runner, loc) = open(&r).await;
    let side: Vec<String> = r
        .git(["rev-list", "--reverse", "main..side"])
        .lines()
        .map(str::to_owned)
        .collect();
    let oldest_first: Vec<&str> = side.iter().map(String::as_str).collect();

    loc.cherry_pick(&runner, &oldest_first, true, None)
        .await
        .unwrap();
    assert_eq!(r.git(["log", "--format=%s", "-4"]), "three\ntwo\none\nbase");

    let picked: Vec<String> = r
        .git(["rev-list", "-3", "HEAD"])
        .lines()
        .map(str::to_owned)
        .collect();
    let newest_first: Vec<&str> = picked.iter().map(String::as_str).collect();
    loc.revert(&runner, &newest_first, None).await.unwrap();
    assert_eq!(r.git(["show", "HEAD:f.txt"]).trim(), "base");
}

/// A message edited while an operation is stopped is the one the commit gets.
///
/// The window shows git's prepared message in the commit box while a merge, cherry-pick or
/// rebase waits, and continuing used to commit git's file whatever was typed over it there.
#[tokio::test]
async fn continuing_uses_a_message_edited_while_stopped() {
    // A rebase reads its own message file; a cherry-pick reads MERGE_MSG.
    let r = conflicting();
    r.git(["checkout", "--quiet", "side"]);
    let (runner, loc) = open(&r).await;
    let _ = r.command(["rebase", "main"]).output();
    let r = r.write("f.txt", "resolved\n");
    r.git(["add", "f.txt"]);
    loc.settle_message("Side change, reworded while stopped")
        .unwrap();
    loc.op(&runner, OpAction::Continue).await.unwrap();
    assert_eq!(
        r.git(["log", "--format=%s", "-1"]).trim(),
        "Side change, reworded while stopped"
    );

    let r = conflicting();
    let (runner, loc) = open(&r).await;
    let _ = r.command(["cherry-pick", "side"]).output();
    let r = r.write("f.txt", "resolved\n");
    r.git(["add", "f.txt"]);
    loc.settle_message("Picked, reworded while stopped")
        .unwrap();
    loc.op(&runner, OpAction::Continue).await.unwrap();
    assert_eq!(
        r.git(["log", "--format=%s", "-1"]).trim(),
        "Picked, reworded while stopped"
    );
}

/// A topic cut from a feature branch, moved to main without taking the feature along: the
/// case `--onto` exists for. Main moved on in the meantime, so a plain rebase onto it would
/// have replayed the feature's commits too.
#[tokio::test]
async fn moving_a_branch_onto_another_leaves_the_commits_below_it_behind() {
    let repo = TestRepo::new().write("base.txt", "base\n").commit("base");
    repo.git(["checkout", "--quiet", "-b", "feature"]);
    let repo = repo.write("f.txt", "f\n").commit("feature work");
    repo.git(["checkout", "--quiet", "-b", "topic"]);
    let repo = repo.write("t.txt", "t\n").commit("topic one");
    let repo = repo.write("t.txt", "t\nt2\n").commit("topic two");
    repo.git(["checkout", "--quiet", "main"]);
    let repo = repo.write("m.txt", "m\n").commit("main moved on");
    repo.git(["checkout", "--quiet", "topic"]);

    let (runner, loc) = open(&repo).await;
    let out = loc
        .rebase_onto(&runner, "main", "feature", false)
        .await
        .unwrap();
    assert!(out.completed, "{}", out.message);

    let summaries: Vec<String> = repo
        .git(["log", "--format=%s"])
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(
        summaries,
        ["topic two", "topic one", "main moved on", "base"]
    );
    assert!(
        !repo.path().join("f.txt").exists(),
        "the feature stayed where it was"
    );
    assert_eq!(repo.git(["symbolic-ref", "--short", "HEAD"]), "topic");
}

#[tokio::test]
async fn a_commit_carries_its_sign_off_and_co_authors_as_trailers() {
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    let repo = repo.write("a.txt", "2\n");
    repo.git(["add", "a.txt"]);
    let runner = GitRunner::discover().await.unwrap();
    let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();

    let opts = coral_core::ops::CommitOpts {
        message: "Pair on the parser\n\nWorked through it together.".to_owned(),
        signoff: true,
        co_authors: vec![
            "Grace Hopper <grace@fixture.invalid>".to_owned(),
            "Alan Turing <alan@fixture.invalid>".to_owned(),
        ],
        ..Default::default()
    };
    loc.commit(&runner, &opts).await.unwrap();

    let trailers = repo.git(["log", "-1", "--format=%(trailers:only,unfold)"]);
    let lines: Vec<&str> = trailers.lines().filter(|l| !l.is_empty()).collect();
    assert!(
        lines.iter().any(|l| l.starts_with("Signed-off-by: ")),
        "{trailers}"
    );
    assert!(
        lines.contains(&"Co-authored-by: Grace Hopper <grace@fixture.invalid>"),
        "{trailers}"
    );
    assert!(
        lines.contains(&"Co-authored-by: Alan Turing <alan@fixture.invalid>"),
        "{trailers}"
    );
    assert!(
        repo.git(["log", "-1", "--format=%B"])
            .contains("Worked through it together.\n\n"),
        "the trailers start a block of their own after the body"
    );
}

#[tokio::test]
async fn a_repository_remembers_whether_it_signs_off() {
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    let runner = GitRunner::discover().await.unwrap();
    let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
    assert!(!loc.signs_off(&runner).await.unwrap());
    loc.set_signs_off(&runner, true).await.unwrap();
    assert!(loc.signs_off(&runner).await.unwrap());
    assert_eq!(repo.git(["config", "coral.signOff"]).trim(), "true");
    loc.set_signs_off(&runner, false).await.unwrap();
    assert!(!loc.signs_off(&runner).await.unwrap());
}

#[tokio::test]
async fn recent_authors_are_named_as_the_mailmap_names_them() {
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    let repo = repo.write(
        ".mailmap",
        "Ada Lovelace <ada@fixture.invalid> <old@fixture.invalid>\n",
    );
    repo.git(["add", ".mailmap"]);
    repo.git([
        "commit",
        "--quiet",
        "--author=Ada L <old@fixture.invalid>",
        "-m",
        "under the old address",
    ]);
    let runner = GitRunner::discover().await.unwrap();
    let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();

    let people = loc.recent_authors(&runner).await.unwrap();
    let ada: Vec<_> = people
        .iter()
        .filter(|p| p.email == "ada@fixture.invalid")
        .collect();
    assert_eq!(ada.len(), 1, "{people:?}");
    assert_eq!(ada[0].name, "Ada Lovelace");
}

#[tokio::test]
async fn cleanup_knows_which_branches_are_merged_and_which_lost_their_upstream() {
    let upstream = TestRepo::new().write("a.txt", "1\n").commit("base");
    upstream.git(["branch", "spike"]);
    let home = tempfile::tempdir().unwrap();
    let clone = home.path().join("clone");
    let status = std::process::Command::new("git")
        .arg("clone")
        .arg("--quiet")
        .arg(upstream.path())
        .arg(&clone)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .status()
        .unwrap();
    assert!(status.success());
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(&clone)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_AUTHOR_NAME", "A")
            .env("GIT_AUTHOR_EMAIL", "a@fixture.invalid")
            .env("GIT_COMMITTER_NAME", "A")
            .env("GIT_COMMITTER_EMAIL", "a@fixture.invalid")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    git(&["branch", "merged-one"]);
    git(&[
        "checkout",
        "--quiet",
        "-b",
        "spike",
        "--track",
        "origin/spike",
    ]);
    std::fs::write(clone.join("s.txt"), "s\n").unwrap();
    git(&["add", "s.txt"]);
    git(&["commit", "--quiet", "-m", "on the spike"]);
    git(&["checkout", "--quiet", "main"]);
    upstream.git(["branch", "--delete", "--force", "spike"]);
    git(&["fetch", "--quiet", "--prune"]);

    let runner = GitRunner::discover().await.unwrap();
    let loc = RepoLocation::discover(&runner, &clone).await.unwrap();
    let refs = loc.refs(&runner).await.unwrap();
    let spike = refs.iter().find(|r| r.short == "spike").unwrap();
    assert!(spike.gone, "its upstream was deleted and pruned: {spike:?}");
    assert_eq!(
        refs.iter().find(|r| r.short == "main").map(|r| r.gone),
        Some(false)
    );

    assert_eq!(
        loc.merged_into(&runner, "main").await.unwrap(),
        ["merged-one"]
    );

    loc.unset_upstream(&runner, "spike").await.unwrap();
    let spike = loc
        .refs(&runner)
        .await
        .unwrap()
        .into_iter()
        .find(|r| r.short == "spike")
        .unwrap();
    assert_eq!((spike.upstream, spike.gone), (None, false));
    assert!(
        loc.unset_upstream(&runner, "spike").await.is_err(),
        "nothing left to stop"
    );
}

/// A branch with an upstream, merged here but never pushed: `git branch -d` asks the upstream
/// rather than the branch checked out, refuses, and the clean-up that listed it as merged
/// stopped on it.
#[tokio::test]
async fn a_branch_merged_here_but_not_pushed_is_deleted_as_merged() {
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
            .env("GIT_AUTHOR_NAME", "A")
            .env("GIT_AUTHOR_EMAIL", "a@fixture.invalid")
            .env("GIT_COMMITTER_NAME", "A")
            .env("GIT_COMMITTER_EMAIL", "a@fixture.invalid")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    here(&["checkout", "--quiet", "--track", "origin/feature"]);
    std::fs::write(clone.join("f.txt"), "f\n").unwrap();
    here(&["add", "f.txt"]);
    here(&["commit", "--quiet", "-m", "feature work"]);
    here(&["checkout", "--quiet", "main"]);
    here(&[
        "merge",
        "--quiet",
        "--no-ff",
        "-m",
        "merge feature",
        "feature",
    ]);
    here(&["branch", "unmerged", "HEAD~1"]);
    here(&["checkout", "--quiet", "unmerged"]);
    std::fs::write(clone.join("u.txt"), "u\n").unwrap();
    here(&["add", "u.txt"]);
    here(&["commit", "--quiet", "-m", "not merged"]);
    here(&["checkout", "--quiet", "main"]);

    let runner = GitRunner::discover().await.unwrap();
    let loc = RepoLocation::discover(&runner, &clone).await.unwrap();
    assert_eq!(loc.merged_into(&runner, "main").await.unwrap(), ["feature"]);

    loc.branch_delete_merged(&runner, "feature").await.unwrap();
    assert!(
        loc.branch_delete_merged(&runner, "unmerged").await.is_err(),
        "a branch with commits the current one lacks is still refused"
    );
    let left: Vec<_> = loc
        .refs(&runner)
        .await
        .unwrap()
        .into_iter()
        .filter(|r| r.name.starts_with("refs/heads/"))
        .map(|r| r.short)
        .collect();
    assert_eq!(left, ["main", "unmerged"]);
}

#[tokio::test]
async fn a_merged_branch_named_like_a_tag_is_listed_by_its_own_name() {
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    repo.git(["branch", "release"]);
    repo.git(["tag", "release"]);
    let runner = GitRunner::discover().await.unwrap();
    let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();

    assert_eq!(loc.merged_into(&runner, "main").await.unwrap(), ["release"]);
}

/// Moving an annotated tag replaced it with a lightweight one: the message and who made it
/// went, so a release tag moved to a fix lost its notes.
#[tokio::test]
async fn a_moved_annotated_tag_keeps_its_message() {
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    repo.git(["tag", "-a", "-m", "Release notes", "v1"]);
    let repo = repo.write("a.txt", "2\n").commit("fix");
    let runner = GitRunner::discover().await.unwrap();
    let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();

    loc.tag_move(&runner, "v1", "HEAD").await.unwrap();

    assert_eq!(repo.git(["cat-file", "-t", "v1"]), "tag");
    assert_eq!(
        repo.git(["rev-parse", "v1^{commit}"]),
        repo.git(["rev-parse", "HEAD"])
    );
    assert_eq!(
        repo.git([
            "for-each-ref",
            "refs/tags/v1",
            "--format=%(contents:subject)"
        ]),
        "Release notes"
    );
}

/// `tag.gpgSign` makes every tag a signed one, and a plain tag moved under it went to a
/// signing program to be signed, which is not what moving a plain tag asks for.
#[tokio::test]
async fn a_moved_plain_tag_stays_plain_where_tags_are_signed() {
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    repo.git(["tag", "v1"]);
    let repo = repo.write("a.txt", "2\n").commit("fix");
    repo.git(["config", "tag.gpgSign", "true"]);
    repo.git(["config", "gpg.program", "/nonexistent/gpg"]);
    let runner = GitRunner::discover().await.unwrap();
    let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();

    loc.tag_move(&runner, "v1", "HEAD").await.unwrap();

    assert_eq!(repo.git(["cat-file", "-t", "v1"]), "commit");
    assert_eq!(
        repo.git(["rev-parse", "v1"]),
        repo.git(["rev-parse", "HEAD"])
    );
}

/// `git reset docs`, with no revision of that name, unstages the folder: what was staged under
/// it went, said "reset", and moved no ref an undo could bring back.
#[tokio::test]
async fn a_name_that_is_only_a_folder_is_not_reset_as_paths() {
    let repo = TestRepo::new().write("docs/f", "one\n").commit("docs");
    std::fs::write(repo.path().join("docs/f"), "staged\n").unwrap();
    repo.git(["add", "docs/f"]);
    std::fs::write(repo.path().join("docs/f"), "on disk\n").unwrap();
    let staged = repo.git(["rev-parse", ":docs/f"]);
    let (runner, loc) = open(&repo).await;

    assert!(loc.reset(&runner, "docs", ResetMode::Mixed).await.is_err());

    assert_eq!(repo.git(["rev-parse", ":docs/f"]), staged);
}

/// A branch named like a folder beside it: git called the name ambiguous and reset nothing.
#[tokio::test]
async fn a_branch_named_like_a_folder_resets_to_the_branch() {
    let repo = TestRepo::new().write("docs/f", "one\n").commit("docs");
    repo.git(["branch", "docs"]);
    let docs = repo.git(["rev-parse", "docs"]);
    let repo = repo.write("docs/f", "two\n").commit("two");
    let (runner, loc) = open(&repo).await;

    loc.reset(&runner, "docs", ResetMode::Hard).await.unwrap();

    assert_eq!(repo.git(["rev-parse", "HEAD"]), docs);
}

/// A branch named for another commit's id: `git checkout <id>` takes the branch, and HEAD went
/// to that branch's commit instead of the one asked for.
#[tokio::test]
async fn a_full_commit_id_checks_out_that_commit() {
    let repo = TestRepo::new().write("f.txt", "one\n").commit("one");
    let one = repo.git(["rev-parse", "HEAD"]);
    let repo = repo.write("f.txt", "two\n").commit("two");
    repo.git(["branch", one.as_str()]);
    let (runner, loc) = open(&repo).await;

    loc.checkout(&runner, &one).await.unwrap();

    assert_eq!(repo.git(["rev-parse", "HEAD"]), one);
    assert_eq!(
        std::fs::read_to_string(repo.path().join("f.txt")).unwrap(),
        "one\n"
    );
}

/// `git checkout` reads a name as a branch first, even one spelled as a full ref: a branch called
/// `refs/tags/v1` was checked out in place of the tag, and a branch made from
/// `refs/remotes/origin/x` with a tag of that name had the tag's tree written into the index
/// before git died over which was meant.
#[tokio::test]
async fn a_full_name_another_ref_answers_to_is_refused_before_anything_moves() {
    let repo = TestRepo::new().write("f.txt", "one\n").commit("one");
    repo.git(["tag", "v1"]);
    repo.git(["update-ref", "refs/remotes/origin/x", "HEAD"]);
    let repo = repo.write("f.txt", "two\n").commit("two");
    repo.git(["branch", "refs/tags/v1"]);
    repo.git(["tag", "refs/remotes/origin/x"]);
    let repo = repo.write("mine.txt", "mine\n");
    repo.git(["add", "mine.txt"]);
    let head = repo.git(["rev-parse", "HEAD"]);
    let (runner, loc) = open(&repo).await;

    let checkout = loc.checkout(&runner, "refs/tags/v1").await.unwrap_err();
    let created = loc
        .branch_create(&runner, "x", Some("refs/remotes/origin/x"), true)
        .await
        .unwrap_err();

    assert_eq!(checkout.code(), "refused", "{checkout}");
    assert_eq!(created.code(), "refused", "{created}");
    assert_eq!(repo.git(["symbolic-ref", "HEAD"]), "refs/heads/main");
    assert_eq!(repo.git(["rev-parse", "HEAD"]), head);
    assert_eq!(repo.git(["status", "--porcelain"]), "A  mine.txt");
}

/// The full names nothing else answers to: a tag checks out detached, and a branch made from a
/// remote's follows it. A branch named under the tag's name is not the tag.
#[tokio::test]
async fn a_full_name_alone_checks_out_as_before() {
    let repo = TestRepo::new().write("f.txt", "one\n").commit("one");
    repo.git(["tag", "v1"]);
    repo.git(["branch", "refs/tags/v1/old"]);
    repo.git(["update-ref", "refs/remotes/origin/x", "HEAD"]);
    repo.git(["config", "remote.origin.url", "/nowhere"]);
    repo.git([
        "config",
        "remote.origin.fetch",
        "+refs/heads/*:refs/remotes/origin/*",
    ]);
    let repo = repo.write("f.txt", "two\n").commit("two");
    let one = repo.git(["rev-parse", "v1"]);
    let (runner, loc) = open(&repo).await;

    loc.checkout(&runner, "refs/tags/v1").await.unwrap();
    assert_eq!(repo.git(["rev-parse", "HEAD"]), one);
    loc.checkout(&runner, "main").await.unwrap();
    loc.branch_create(&runner, "x", Some("refs/remotes/origin/x"), true)
        .await
        .unwrap();

    assert_eq!(repo.git(["symbolic-ref", "HEAD"]), "refs/heads/x");
    assert_eq!(repo.git(["rev-parse", "HEAD"]), one);
    assert_eq!(repo.git(["config", "branch.x.merge"]), "refs/heads/x");
}

/// A cherry-pick of several commits that stopped on a merge given without a mainline leaves
/// only `sequencer/todo`. git still reads that as under way, as undo does, and the abort
/// refused with nothing in progress, so nothing in Coral could end it.
#[tokio::test]
async fn a_cherry_pick_left_with_only_its_todo_can_be_aborted() {
    let (repo, base) = left_with_only_its_todo().await;
    let (runner, loc) = open(&repo).await;

    loc.op(&runner, OpAction::Abort).await.unwrap();

    assert_eq!(repo.git(["rev-parse", "HEAD"]), base);
    assert!(!repo.path().join(".git/sequencer").exists());
}

/// Skipped or aborted there, git sets the index back to HEAD as it ends the stop, and what was
/// staged since went, with no conflict being settled to explain it.
#[tokio::test]
async fn a_run_left_with_only_its_todo_keeps_what_was_staged_since() {
    let (repo, _) = left_with_only_its_todo().await;
    std::fs::write(repo.path().join("a"), "mine\n").unwrap();
    repo.git(["add", "a"]);
    let (runner, loc) = open(&repo).await;

    for action in [OpAction::Skip, OpAction::Abort] {
        let ended = loc.op(&runner, action).await;
        assert!(
            matches!(ended, Err(CoralError::Refused { .. })),
            "{ended:?}"
        );
    }
    // Continued, git itself refuses over what is staged, and says why.
    let continued = loc.op(&runner, OpAction::Continue).await;
    assert!(
        !matches!(continued, Err(CoralError::Refused { .. })),
        "{continued:?}"
    );

    assert_eq!(repo.git(["diff", "--cached", "--name-only"]), "a");
    assert!(repo.path().join(".git/sequencer/todo").exists());
}

// A cherry-pick of a commit and then a merge, given no mainline: the run stops on the merge
// with only `sequencer/todo` left. Returns the repository and where HEAD was before.
async fn left_with_only_its_todo() -> (TestRepo, String) {
    let repo = TestRepo::new().write("a", "a\n").commit("base");
    repo.git(["checkout", "--quiet", "-b", "f"]);
    let repo = repo.write("f", "f\n").commit("f1");
    let first = repo.git(["rev-parse", "HEAD"]);
    repo.git(["checkout", "--quiet", "-b", "g", "HEAD~1"]);
    let repo = repo.write("g", "g\n").commit("g1");
    repo.git(["checkout", "--quiet", "f"]);
    repo.git(["merge", "--quiet", "--no-ff", "-m", "merge", "g"]);
    let merge = repo.git(["rev-parse", "HEAD"]);
    repo.git(["checkout", "--quiet", "main"]);
    let base = repo.git(["rev-parse", "HEAD"]);
    let (runner, loc) = open(&repo).await;
    assert!(
        loc.cherry_pick(&runner, &[&first, &merge], true, None)
            .await
            .is_err()
    );
    assert!(repo.path().join(".git/sequencer/todo").exists());
    (repo, base)
}

/// `--` as the name to check out: git reads it as the end of the revisions even after
/// `--end-of-options`, and restored a file named `--` from the index over its edits.
#[tokio::test]
async fn dashdash_as_the_name_to_check_out_restores_nothing() {
    let repo = TestRepo::new().write("--", "one\n").commit("dash");
    std::fs::write(repo.path().join("--"), "edited\n").unwrap();
    let (runner, loc) = open(&repo).await;

    assert!(loc.checkout(&runner, "--").await.is_err());

    assert_eq!(
        std::fs::read_to_string(repo.path().join("--")).unwrap(),
        "edited\n"
    );
}

/// A name of 64 digits in a SHA-1 repository can only be a branch: read as a commit, HEAD went
/// to that branch's commit detached, where git switches to the branch.
#[tokio::test]
async fn a_branch_named_like_the_other_hash_s_id_is_checked_out_as_the_branch() {
    let repo = TestRepo::new().write("f.txt", "one\n").commit("one");
    let name = "ab".repeat(32);
    repo.git(["branch", name.as_str()]);
    let repo = repo.write("f.txt", "two\n").commit("two");
    let (runner, loc) = open(&repo).await;

    loc.checkout(&runner, &name).await.unwrap();

    assert_eq!(repo.git(["symbolic-ref", "--short", "HEAD"]), name);
}

/// git reads `--` as the end of the revisions even past `--end-of-options`: the mixed reset said
/// "reset", moved nothing, and the staged version of a file named `--` went.
#[tokio::test]
async fn dashdash_as_the_name_to_reset_to_unstages_nothing() {
    let repo = TestRepo::new().write("--", "one\n").commit("dash");
    repo.git(["update-ref", "refs/heads/--", "HEAD"]);
    std::fs::write(repo.path().join("--"), "staged\n").unwrap();
    repo.git(["add", "--", "--"]);
    let staged = repo.git(["rev-parse", ":--"]);
    let (runner, loc) = open(&repo).await;

    assert!(loc.reset(&runner, "--", ResetMode::Mixed).await.is_err());

    assert_eq!(repo.git(["rev-parse", ":--"]), staged);
}

/// A branch named as a commit's full id: a branch made at that commit by its id, as a commit's
/// row makes one, started at the named branch's commit instead, checked out or not, and so did a
/// working tree's new branch. git reads a branch by that name before the id.
#[tokio::test]
async fn a_branch_made_at_a_full_id_a_branch_is_named_starts_at_that_commit() {
    let repo = TestRepo::new()
        .write("f.txt", "one\n")
        .commit("one")
        .write("f.txt", "two\n")
        .commit("two");
    let one = repo.git(["rev-parse", "HEAD~1"]);
    repo.git(["branch", &one, "HEAD"]);
    let (runner, loc) = open(&repo).await;

    loc.branch_create(&runner, "made", Some(&one), false)
        .await
        .unwrap();
    assert_eq!(repo.git(["rev-parse", "made"]), one);
    loc.branch_create(&runner, "taken", Some(&one), true)
        .await
        .unwrap();
    assert_eq!(repo.git(["rev-parse", "HEAD"]), one);
    let trees = tempfile::tempdir().unwrap();
    loc.worktree_add(&runner, &trees.path().join("wt"), &one, Some("wt"))
        .await
        .unwrap();
    assert_eq!(repo.git(["rev-parse", "wt"]), one);
}

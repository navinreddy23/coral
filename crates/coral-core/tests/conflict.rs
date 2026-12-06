//! The conflict engine. The central claim under test is that blocks are rebuilt from the index
//! stages, so what the user sees does not depend on their `merge.conflictStyle`.

use coral_core::CoralError;
use coral_core::conflict::{Block, Blocks, Resolution, Take, Whole};
use coral_core::process::GitRunner;
use coral_core::repo::{OpState, RepoLocation};
use coral_core::status::ConflictKind;
use coral_core::testutil::TestRepo;

async fn open(repo: &TestRepo) -> (GitRunner, RepoLocation) {
    let runner = GitRunner::discover().await.unwrap();
    let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
    (runner, loc)
}

/// Two separated edits plus an add/add and a delete/modify, all conflicting at once.
fn conflicted() -> TestRepo {
    let r = TestRepo::new()
        .write("f.txt", "one\ntwo\nthree\nfour\nfive\n")
        .write("delmod.txt", "x\n")
        .commit("base");

    r.git(["checkout", "--quiet", "-b", "side"]);
    let r = r
        .write("f.txt", "one\nSIDE\nthree\nfour\nSIDE5\n")
        .write("addadd.txt", "side only\n");
    r.git(["rm", "--quiet", "delmod.txt"]);
    let r = r.commit("side");

    r.git(["checkout", "--quiet", "main"]);
    let r = r
        .write("f.txt", "one\nMAIN\nthree\nfour\nMAIN5\n")
        .write("delmod.txt", "y\n")
        .write("addadd.txt", "main only\n")
        .commit("main");

    // Expected to conflict, so bypass the fixture's success assertion.
    std::process::Command::new("git")
        .current_dir(r.path())
        .args(["merge", "side"])
        .output()
        .unwrap();
    r
}

#[tokio::test]
async fn lists_every_conflicted_file_with_its_kind() {
    let repo = conflicted();
    let (runner, loc) = open(&repo).await;
    let files = loc.conflicts(&runner).await.unwrap();

    let find = |p: &str| {
        files
            .iter()
            .find(|f| f.path == p)
            .unwrap_or_else(|| panic!("{p}"))
    };
    assert_eq!(files.len(), 3);
    assert_eq!(find("f.txt").kind, ConflictKind::BothModified);
    assert_eq!(find("addadd.txt").kind, ConflictKind::BothAdded);
    assert_eq!(find("delmod.txt").kind, ConflictKind::DeletedByThem);

    assert!(find("f.txt").supports_blocks());
    assert!(
        !find("delmod.txt").supports_blocks(),
        "keep or delete is the only real choice"
    );
}

/// The point of rebuilding from stages: git's default style merges adjacent conflicts into one
/// region with no base at all, and `zdiff3` changes it again. Ours must not move.
#[tokio::test]
async fn blocks_are_identical_whatever_the_user_configured() {
    let repo = conflicted();
    let (runner, loc) = open(&repo).await;

    let default = loc.conflict_blocks(&runner, "f.txt").await.unwrap();
    repo.git(["config", "merge.conflictStyle", "diff3"]);
    let diff3 = loc.conflict_blocks(&runner, "f.txt").await.unwrap();
    repo.git(["config", "merge.conflictStyle", "zdiff3"]);
    let zdiff3 = loc.conflict_blocks(&runner, "f.txt").await.unwrap();

    assert_eq!(default, diff3);
    assert_eq!(default, zdiff3);
    assert_eq!(
        default.conflict_count(),
        2,
        "two separated edits are two decisions"
    );
}

/// The worktree file git wrote has one big conflict; rebuilding gives two tight ones with a
/// real base. That difference is the whole reason for the design.
#[tokio::test]
async fn rebuilding_gives_tighter_blocks_than_the_worktree_file() {
    let repo = conflicted();
    let (runner, loc) = open(&repo).await;

    let on_disk = std::fs::read_to_string(repo.path().join("f.txt")).unwrap();
    assert_eq!(
        on_disk.matches("<<<<<<<").count(),
        1,
        "git wrote one merged region"
    );

    let blocks = loc.conflict_blocks(&runner, "f.txt").await.unwrap();
    assert_eq!(blocks.conflict_count(), 2);

    let first = blocks.blocks.iter().find_map(|b| match b {
        Block::Conflict { base, ours, theirs } => Some((base, ours, theirs)),
        Block::Common { .. } => None,
    });
    let (base, ours, theirs) = first.expect("a conflict block");
    assert_eq!(ours, &["MAIN"], "ours is the current branch's line");
    assert_eq!(theirs, &["SIDE"]);
    assert_eq!(
        base,
        &["two"],
        "and the base is present, which the default style loses"
    );
}

#[tokio::test]
async fn an_add_add_conflict_has_no_base() {
    let repo = conflicted();
    let (runner, loc) = open(&repo).await;

    let blocks = loc.conflict_blocks(&runner, "addadd.txt").await.unwrap();
    let base_empty = blocks
        .blocks
        .iter()
        .any(|b| matches!(b, Block::Conflict { base, .. } if base.is_empty()));
    assert!(base_empty, "neither side had the file before");
}

#[tokio::test]
async fn taking_one_side_writes_that_side_and_stages_it() {
    let repo = conflicted();
    let (runner, loc) = open(&repo).await;

    loc.resolve(&runner, "f.txt", &Resolution::TakeTheirs)
        .await
        .unwrap();

    assert_eq!(
        std::fs::read_to_string(repo.path().join("f.txt")).unwrap(),
        "one\nSIDE\nthree\nfour\nSIDE5\n"
    );
    let left = loc.conflicts(&runner).await.unwrap();
    assert!(
        !left.iter().any(|f| f.path == "f.txt"),
        "it is no longer conflicted"
    );
}

#[tokio::test]
async fn editing_the_output_and_saving_resolves_the_file() {
    let repo = conflicted();
    let (runner, loc) = open(&repo).await;

    let edited = "one\nMERGED BY HAND\nthree\nfour\nboth\n";
    loc.resolve(&runner, "f.txt", &Resolution::Content(edited.into()))
        .await
        .unwrap();

    assert_eq!(repo.git(["show", ":f.txt"]), edited.trim_end());
    assert!(
        !loc.conflicts(&runner)
            .await
            .unwrap()
            .iter()
            .any(|f| f.path == "f.txt")
    );
}

#[tokio::test]
async fn a_delete_modify_conflict_can_be_kept_or_deleted() {
    let repo = conflicted();
    let (runner, loc) = open(&repo).await;

    loc.resolve(&runner, "delmod.txt", &Resolution::Delete)
        .await
        .unwrap();
    assert!(!repo.path().join("delmod.txt").exists());
    assert!(
        !loc.conflicts(&runner)
            .await
            .unwrap()
            .iter()
            .any(|f| f.path == "delmod.txt")
    );
}

/// Taking a side that has no content is a mistake worth naming, not an empty file.
#[tokio::test]
async fn taking_an_absent_side_is_refused() {
    let repo = conflicted();
    let (runner, loc) = open(&repo).await;

    // "theirs" deleted delmod.txt, so there is no stage 3.
    let err = loc
        .resolve(&runner, "delmod.txt", &Resolution::TakeTheirs)
        .await
        .unwrap_err();
    assert_eq!(err.code(), "refused");
    assert!(err.to_string().contains("delete it instead"));
}

// A submodule moved on main and dropped on `side`, the merge of `side` stopped on it, and the
// submodule checked out.
fn submodule_dropped_on_one_side() -> TestRepo {
    let file = ["-c", "protocol.file.allow=always"];
    let src = TestRepo::new().write("s", "1\n").commit("s1");
    let first = src.git(["rev-parse", "HEAD"]).trim().to_owned();
    let src = src.write("s", "2\n").commit("s2");
    let repo = TestRepo::new().write("a.txt", "a\n").commit("base");
    repo.git(
        [
            &file[..],
            &[
                "submodule",
                "add",
                "--quiet",
                src.path().to_str().unwrap(),
                "sub",
            ],
        ]
        .concat(),
    );
    repo.git(["-C", "sub", "checkout", "--quiet", &first]);
    repo.git(["add", "sub"]);
    repo.git(["commit", "--quiet", "-m", "add sub"]);
    repo.git(["checkout", "--quiet", "-b", "side"]);
    repo.git(["rm", "--quiet", "sub"]);
    repo.git(["commit", "--quiet", "-m", "side drops sub"]);
    repo.git(["checkout", "--quiet", "main"]);
    repo.git([&file[..], &["submodule", "update", "--quiet", "--init"]].concat());
    repo.git(["-C", "sub", "checkout", "--quiet", "main"]);
    repo.git(["add", "sub"]);
    repo.git(["commit", "--quiet", "-m", "main moves sub"]);
    let merged = repo.command(["merge", "side"]).output().unwrap();
    assert!(!merged.status.success(), "the merge stops on sub");
    drop(src);
    repo
}

/// Left deleted, a submodule with an edit and a file of its own in it went with them: `git rm
/// -f` took its folder, and they were nowhere else. git refuses that loss without `-f`.
#[tokio::test]
async fn a_submodule_with_work_in_it_is_not_left_deleted() {
    let repo = submodule_dropped_on_one_side();
    std::fs::write(repo.path().join("sub/s"), "2\nwip, not committed\n").unwrap();
    std::fs::write(repo.path().join("sub/notes.txt"), "only copy\n").unwrap();
    let (runner, loc) = open(&repo).await;

    let left = loc.resolve(&runner, "sub", &Resolution::Delete).await;

    assert!(left.is_err(), "{left:?}");
    assert_eq!(
        std::fs::read_to_string(repo.path().join("sub/s")).unwrap(),
        "2\nwip, not committed\n"
    );
    assert!(repo.path().join("sub/notes.txt").exists());
}

/// One with nothing of its own in it is left deleted as any file is.
#[tokio::test]
async fn a_submodule_with_nothing_of_its_own_in_it_is_left_deleted() {
    let repo = submodule_dropped_on_one_side();
    let (runner, loc) = open(&repo).await;

    loc.resolve(&runner, "sub", &Resolution::Delete)
        .await
        .unwrap();

    assert_eq!(repo.git(["diff", "--name-only", "--diff-filter=U"]), "");
    assert_eq!(repo.git(["ls-files", "--", "sub"]), "");
}

// `side` dropped the submodule and main moved it, and the merge stopped on it with the folder
// still checked out, as git leaves one with files in it: merged into `side` when `ours_dropped`,
// into main otherwise. Embedded, the submodule's repository is inside its folder, as `git
// submodule add` leaves an existing clone.
fn submodule_dropped(ours_dropped: bool, embedded: bool) -> TestRepo {
    let file = ["-c", "protocol.file.allow=always"];
    let src = TestRepo::new().write("s", "1\n").commit("s1");
    let first = src.git(["rev-parse", "HEAD"]).trim().to_owned();
    let src = src.write("s", "2\n").commit("s2");
    let url = src.path().to_str().unwrap().to_owned();
    let repo = TestRepo::new().write("a.txt", "a\n").commit("base");
    if embedded {
        repo.git([&file[..], &["clone", "--quiet", &url, "sub"]].concat());
    }
    repo.git([&file[..], &["submodule", "add", "--quiet", &url, "sub"]].concat());
    repo.git(["-C", "sub", "checkout", "--quiet", &first]);
    repo.git(["add", "sub"]);
    repo.git(["commit", "--quiet", "-m", "add sub"]);
    repo.git(["checkout", "--quiet", "-b", "side"]);
    repo.git(["rm", "--quiet", "--cached", "sub"]);
    repo.git(["commit", "--quiet", "-m", "side drops sub"]);
    repo.git(["checkout", "--quiet", "main"]);
    repo.git(["-C", "sub", "checkout", "--quiet", "main"]);
    repo.git(["add", "sub"]);
    repo.git(["commit", "--quiet", "-m", "main moves sub"]);
    let (at, from) = if ours_dropped {
        ("side", "main")
    } else {
        ("main", "side")
    };
    repo.git(["checkout", "--quiet", at]);
    let merged = repo.command(["merge", from]).output().unwrap();
    assert!(!merged.status.success(), "the merge stops on sub");
    assert!(
        repo.path().join("sub/s").exists(),
        "the folder is still there"
    );
    drop(src);
    repo
}

/// Our side's entry is the one git checks a submodule's work through before taking it (rm.c,
/// `get_ours_cache_pos`): with none, `git rm` took the folder with an edit and a file of its own.
#[tokio::test]
async fn a_submodule_our_side_dropped_is_not_left_deleted_with_work_in_it() {
    let repo = submodule_dropped(true, false);
    std::fs::write(repo.path().join("sub/s"), "2\nwip, not committed\n").unwrap();
    std::fs::write(repo.path().join("sub/notes.txt"), "only copy\n").unwrap();
    let (runner, loc) = open(&repo).await;

    let left = loc.resolve(&runner, "sub", &Resolution::Delete).await;

    assert!(matches!(left, Err(CoralError::Refused { .. })), "{left:?}");
    assert_eq!(
        std::fs::read_to_string(repo.path().join("sub/s")).unwrap(),
        "2\nwip, not committed\n"
    );
    assert!(repo.path().join("sub/notes.txt").exists());
}

/// A submodule whose repository is inside its folder went whole, commits made only there too.
#[tokio::test]
async fn a_submodule_holding_its_own_repository_is_not_left_deleted() {
    let repo = submodule_dropped(true, true);
    assert!(repo.path().join("sub/.git").is_dir());
    let (runner, loc) = open(&repo).await;

    let left = loc.resolve(&runner, "sub", &Resolution::Delete).await;

    assert!(matches!(left, Err(CoralError::Refused { .. })), "{left:?}");
    assert!(repo.path().join("sub/.git/HEAD").is_file());
}

/// A submodule of its own kept the same way, with nothing else in the folder, went too.
#[tokio::test]
async fn a_submodule_holding_a_nested_repository_is_not_left_deleted() {
    let repo = submodule_dropped(true, false);
    let inner = TestRepo::new().write("i", "i\n").commit("i");
    let url = inner.path().to_str().unwrap();
    let file = ["-C", "sub", "-c", "protocol.file.allow=always"];
    repo.git([&file[..], &["clone", "--quiet", url, "inner"]].concat());
    repo.git([&file[..], &["submodule", "add", "--quiet", url, "inner"]].concat());
    repo.git(["-C", "sub", "commit", "--quiet", "-m", "inner"]);
    assert_eq!(repo.git(["-C", "sub", "status", "--porcelain"]), "");
    let (runner, loc) = open(&repo).await;

    let left = loc.resolve(&runner, "sub", &Resolution::Delete).await;

    assert!(matches!(left, Err(CoralError::Refused { .. })), "{left:?}");
    assert!(repo.path().join("sub/inner/.git/HEAD").is_file());
}

/// Not checked out here, its folder empty, there is nothing to lose.
#[tokio::test]
async fn a_submodule_our_side_dropped_not_checked_out_is_left_deleted() {
    let repo = submodule_dropped(true, false);
    std::fs::remove_dir_all(repo.path().join("sub")).unwrap();
    std::fs::create_dir(repo.path().join("sub")).unwrap();
    let (runner, loc) = open(&repo).await;

    loc.resolve(&runner, "sub", &Resolution::Delete)
        .await
        .unwrap();

    assert_eq!(repo.git(["diff", "--name-only", "--diff-filter=U"]), "");
}

/// Where our side kept it, git moves a repository kept in its folder into ours before taking
/// the folder, so that is left to git.
#[tokio::test]
async fn a_submodule_our_side_kept_is_left_deleted_with_its_repository_moved_aside() {
    let repo = submodule_dropped(false, true);
    let (runner, loc) = open(&repo).await;

    loc.resolve(&runner, "sub", &Resolution::Delete)
        .await
        .unwrap();

    assert!(!repo.path().join("sub").exists());
    assert!(repo.path().join(".git/modules/sub/HEAD").is_file());
}

/// Nothing of its own in it, it is left deleted, folder and all.
#[tokio::test]
async fn a_submodule_our_side_dropped_with_nothing_in_it_is_left_deleted() {
    let repo = submodule_dropped(true, false);
    let (runner, loc) = open(&repo).await;

    loc.resolve(&runner, "sub", &Resolution::Delete)
        .await
        .unwrap();

    assert_eq!(repo.git(["diff", "--name-only", "--diff-filter=U"]), "");
    assert!(!repo.path().join("sub").exists());
}

/// A folder that is a link to a work tree elsewhere was read through it and found clean, and
/// `git rm` followed it too: everything where it pointed went, that tree's `.git` with it.
#[cfg(unix)]
#[tokio::test]
async fn a_submodule_whose_folder_is_a_link_is_not_left_deleted() {
    let repo = submodule_dropped(true, false);
    let elsewhere = TestRepo::new();
    let target = elsewhere.path().join("sub");
    std::fs::rename(repo.path().join("sub"), &target).unwrap();
    let gitdir = repo.path().join(".git/modules/sub");
    std::fs::write(
        target.join(".git"),
        format!("gitdir: {}\n", gitdir.display()),
    )
    .unwrap();
    std::os::unix::fs::symlink(&target, repo.path().join("sub")).unwrap();
    assert_eq!(repo.git(["-C", "sub", "status", "--porcelain"]), "");
    let (runner, loc) = open(&repo).await;

    let left = loc.resolve(&runner, "sub", &Resolution::Delete).await;

    assert!(matches!(left, Err(CoralError::Refused { .. })), "{left:?}");
    assert!(target.join("s").is_file());
    assert!(target.join(".git").is_file());
}

/// Where our side kept it, `git rm` checks it with ignored files skipped (rm.c,
/// `SUBMODULE_REMOVAL_IGNORE_IGNORED_UNTRACKED`): a repository the submodule ignores went with
/// it, its history nowhere else.
#[tokio::test]
async fn a_submodule_our_side_kept_holding_an_ignored_repository_is_not_left_deleted() {
    let repo = submodule_dropped(false, false);
    std::fs::create_dir_all(repo.path().join("sub/vendor/tool")).unwrap();
    repo.git(["-C", "sub/vendor/tool", "init", "--quiet"]);
    let info = repo.path().join(".git/modules/sub/info");
    std::fs::create_dir_all(&info).unwrap();
    std::fs::write(info.join("exclude"), "vendor/\n").unwrap();
    assert_eq!(repo.git(["-C", "sub", "status", "--porcelain"]), "");
    let (runner, loc) = open(&repo).await;

    let left = loc.resolve(&runner, "sub", &Resolution::Delete).await;

    assert!(matches!(left, Err(CoralError::Refused { .. })), "{left:?}");
    assert!(repo.path().join("sub/vendor/tool/.git/HEAD").is_file());
}

/// An edit `git status` takes on trust, a local setting kept out of commits with
/// `--assume-unchanged`, went with the folder as no work at all.
#[tokio::test]
async fn a_submodule_with_an_edit_marked_unchanged_is_not_left_deleted() {
    let repo = submodule_dropped(true, false);
    repo.git(["-C", "sub", "update-index", "--assume-unchanged", "s"]);
    std::fs::write(repo.path().join("sub/s"), "kept out of commits\n").unwrap();
    assert_eq!(repo.git(["-C", "sub", "status", "--porcelain"]), "");
    let (runner, loc) = open(&repo).await;

    let left = loc.resolve(&runner, "sub", &Resolution::Delete).await;

    assert!(matches!(left, Err(CoralError::Refused { .. })), "{left:?}");
    assert_eq!(
        std::fs::read_to_string(repo.path().join("sub/s")).unwrap(),
        "kept out of commits\n"
    );
}

/// A path with no conflict is refused whatever the resolution: deleted, a mistyped name took a
/// file nobody asked about with its edits, and written over or staged, so did what it held.
#[tokio::test]
async fn a_path_with_no_conflict_is_refused_and_left_as_it_is() {
    let repo = conflicted();
    std::fs::write(repo.path().join("notes.txt"), "kept\n").unwrap();
    repo.git(["add", "notes.txt"]);
    std::fs::write(repo.path().join("notes.txt"), "unsaved edit\n").unwrap();
    let (runner, loc) = open(&repo).await;

    for resolution in [
        Resolution::Delete,
        Resolution::Content("written over\n".into()),
        Resolution::Kept,
        Resolution::TakeOurs,
    ] {
        let err = loc
            .resolve(&runner, "notes.txt", &resolution)
            .await
            .unwrap_err();

        assert_eq!(err.code(), "refused", "{resolution:?}");
        assert_eq!(
            std::fs::read_to_string(repo.path().join("notes.txt")).unwrap(),
            "unsaved edit\n",
            "{resolution:?}"
        );
        assert_eq!(
            repo.git(["diff", "--cached", "--name-status", "--", "notes.txt"]),
            "A\tnotes.txt",
            "{resolution:?}"
        );
    }
    // A folder holding conflicts is not one: deleted, it took every file in it.
    let err = loc
        .resolve(&runner, ".", &Resolution::Delete)
        .await
        .unwrap_err();
    assert_eq!(err.code(), "refused");
    assert!(repo.path().join("notes.txt").exists());
}

#[tokio::test]
async fn resolving_every_file_lets_the_operation_continue() {
    let repo = conflicted();
    let (runner, loc) = open(&repo).await;

    loc.resolve(&runner, "f.txt", &Resolution::TakeOurs)
        .await
        .unwrap();
    loc.resolve(&runner, "addadd.txt", &Resolution::TakeOurs)
        .await
        .unwrap();
    loc.resolve(&runner, "delmod.txt", &Resolution::Delete)
        .await
        .unwrap();
    let conflicts = loc.conflicts(&runner).await.unwrap();
    assert!(conflicts.is_empty(), "{conflicts:?}");

    let done = loc
        .op(&runner, coral_core::ops::OpAction::Continue)
        .await
        .unwrap();
    assert!(done.completed);
    assert_eq!(loc.op_state(), OpState::Clean);
}

#[tokio::test]
async fn a_merge_labels_the_sides_by_branch_name() {
    let repo = conflicted();
    let (runner, loc) = open(&repo).await;
    let op = loc.operation(&runner).await.unwrap();

    assert_eq!(op.state, OpState::Merge);
    assert!(
        op.resumable,
        "git can be told to continue or abort this one"
    );
    assert_eq!(op.labels.ours, "main");
    assert_eq!(op.labels.theirs, "side");
    assert!(!op.labels.swapped);
}

/// Every clone has `origin/HEAD` beside `origin/main`, and it names the same commit.
/// `name-rev` took whichever it met first, so merging `origin/main` was labelled
/// "origin/HEAD", which is not what was merged.
#[tokio::test]
async fn a_merge_of_a_remote_branch_is_named_for_it_and_not_for_origin_head() {
    let r = TestRepo::new().write("f.txt", "one\n").commit("base");
    r.git(["checkout", "--quiet", "-b", "side"]);
    let r = r.write("f.txt", "theirs\n").commit("theirs");
    r.git(["update-ref", "refs/remotes/origin/main", "side"]);
    r.git([
        "symbolic-ref",
        "refs/remotes/origin/HEAD",
        "refs/remotes/origin/main",
    ]);
    r.git(["checkout", "--quiet", "main"]);
    r.git(["branch", "--quiet", "-D", "side"]);
    let r = r.write("f.txt", "ours\n").commit("ours");
    std::process::Command::new("git")
        .current_dir(r.path())
        .args(["merge", "origin/main"])
        .output()
        .unwrap();

    let (runner, loc) = open(&r).await;
    let op = loc.operation(&runner).await.unwrap();
    assert_eq!(op.labels.theirs, "origin/main");
}

/// A stopped cherry-pick names the commit the way git does, not by its object id.
///
/// The id was the label on a button, on a column header and in every sentence the merge tool
/// wrote: forty characters that say nothing about which commit it is.
#[tokio::test]
async fn a_cherry_pick_labels_the_incoming_side_with_the_commit() {
    let repo = TestRepo::new().write("f.txt", "base\n").commit("base");
    repo.git(["checkout", "--quiet", "-b", "side"]);
    let repo = repo.write("f.txt", "side\n").commit("a change of theirs");
    repo.git(["checkout", "--quiet", "main"]);
    let repo = repo.write("f.txt", "main\n").commit("ours");
    let (runner, loc) = open(&repo).await;

    let stopped = loc
        .cherry_pick(&runner, &["side"], true, None)
        .await
        .unwrap();
    assert!(!stopped.completed);

    let op = loc.operation(&runner).await.unwrap();
    assert_eq!(op.state, OpState::CherryPick);
    assert_eq!(op.labels.ours, "main");
    assert!(
        op.labels.theirs.ends_with("(a change of theirs)"),
        "the subject is what identifies it: {}",
        op.labels.theirs
    );
    assert!(
        op.labels.theirs.len() < 30,
        "and not the whole object id: {}",
        op.labels.theirs
    );
}

/// A revert applies a commit backwards, so the side coming in is the state *before* it.
///
/// Named with the commit alone, the merge tool told the reader that taking side B gave them
/// the commit named on it, when taking side B is precisely what throws that commit away. git
/// writes "parent of <id> (<subject>)" in its own conflict markers for this reason, and those
/// are the words used here.
#[tokio::test]
async fn a_revert_names_the_incoming_side_as_the_commit_it_undoes() {
    let repo = TestRepo::new().write("f.txt", "base\n").commit("base");
    let repo = repo
        .write("f.txt", "coffee\n")
        .commit("a page about coffee");
    let undone = repo.git(["rev-parse", "HEAD"]);
    let repo = repo.write("f.txt", "water\n").commit("a page about water");
    let (runner, loc) = open(&repo).await;

    let stopped = loc.revert(&runner, &[&undone], None).await.unwrap();
    assert!(!stopped.completed, "it conflicts with the commit after it");

    let op = loc.operation(&runner).await.unwrap();
    assert_eq!(op.state, OpState::Revert);
    assert_eq!(op.labels.ours, "main");
    assert!(
        op.labels.theirs.starts_with("parent of "),
        "the side is the state before the commit, not the commit: {}",
        op.labels.theirs
    );
    assert!(
        op.labels.theirs.ends_with("(a page about coffee)"),
        "and it still says which commit is being undone: {}",
        op.labels.theirs
    );
    assert!(!op.labels.swapped, "a revert does not reverse the sides");
}

/// During a rebase git replays your commits onto the target, so stage 2 is the *target* and
/// stage 3 is your own work. Reporting the raw words would tell the user the opposite.
#[tokio::test]
async fn a_rebase_reports_its_sides_as_swapped_with_progress() {
    let repo = TestRepo::new().write("f.txt", "base\n").commit("base");
    repo.git(["checkout", "--quiet", "-b", "topic"]);
    let repo = repo.write("f.txt", "topic one\n").commit("topic 1");
    let repo = repo.write("f.txt", "topic two\n").commit("topic 2");
    repo.git(["checkout", "--quiet", "main"]);
    let repo = repo.write("f.txt", "main\n").commit("main change");
    repo.git(["checkout", "--quiet", "topic"]);

    let (runner, loc) = open(&repo).await;
    let stopped = loc.rebase(&runner, "main", false).await.unwrap();
    assert!(!stopped.completed);

    let op = loc.operation(&runner).await.unwrap();
    assert_eq!(op.state, OpState::Rebase);
    assert!(
        op.labels.swapped,
        "a rebase must announce that the sides read backwards"
    );
    assert_eq!(op.head_name.as_deref(), Some("topic"));
    // Stopped on the first commit, so stage 2 is still the target itself, and the other side
    // names the commit being replayed, not only the branch it comes from.
    assert_eq!(op.labels.ours, "main");
    assert!(
        op.labels.theirs.starts_with("topic: ") && op.labels.theirs.ends_with("(topic 1)"),
        "{}",
        op.labels.theirs
    );
    let progress = op.progress.expect("a rebase reports how far it has got");
    assert_eq!(progress.current, 1);
    assert_eq!(progress.total, 2);
    assert!(op.stopped_at.is_some());

    loc.op(&runner, coral_core::ops::OpAction::Abort)
        .await
        .unwrap();
}

/// Whichever side the user picks must be the side they get, even during a rebase where
/// `git checkout --ours` would give the opposite.
#[tokio::test]
async fn taking_a_side_during_a_rebase_honours_the_users_choice() {
    let repo = TestRepo::new().write("f.txt", "base\n").commit("base");
    repo.git(["checkout", "--quiet", "-b", "topic"]);
    let repo = repo.write("f.txt", "my work\n").commit("topic");
    repo.git(["checkout", "--quiet", "main"]);
    let repo = repo.write("f.txt", "the target\n").commit("main");
    repo.git(["checkout", "--quiet", "topic"]);

    let (runner, loc) = open(&repo).await;
    loc.rebase(&runner, "main", false).await.unwrap();

    // Stage 3 during a rebase is the commit being replayed: the user's own work.
    loc.resolve(&runner, "f.txt", &Resolution::TakeTheirs)
        .await
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(repo.path().join("f.txt")).unwrap(),
        "my work\n"
    );

    loc.op(&runner, coral_core::ops::OpAction::Abort)
        .await
        .unwrap();
}

#[test]
fn parses_diff3_output_into_blocks() {
    let input =
        b"one\n<<<<<<< ours\nMAIN\n||||||| base\ntwo\n=======\nSIDE\n>>>>>>> theirs\nthree\n";
    let blocks = Blocks::parse(input).unwrap();

    assert_eq!(blocks.blocks.len(), 3);
    assert_eq!(blocks.conflict_count(), 1);
    assert_eq!(
        blocks.blocks[0],
        Block::Common {
            lines: vec!["one".into()]
        }
    );
    assert_eq!(
        blocks.blocks[1],
        Block::Conflict {
            base: vec!["two".into()],
            ours: vec!["MAIN".into()],
            theirs: vec!["SIDE".into()],
        }
    );
}

#[test]
fn renders_blocks_back_taking_either_side() {
    let input =
        b"one\n<<<<<<< ours\nMAIN\n||||||| base\ntwo\n=======\nSIDE\n>>>>>>> theirs\nthree\n";
    let blocks = Blocks::parse(input).unwrap();

    assert_eq!(blocks.render_taking(Take::Ours), "one\nMAIN\nthree\n");
    assert_eq!(blocks.render_taking(Take::Theirs), "one\nSIDE\nthree\n");
    assert_eq!(blocks.render_taking(Take::Base), "one\ntwo\nthree\n");
}

/// A line of sevens that is content, not a marker, must not be mistaken for one.
#[test]
fn a_marker_needs_exactly_seven_characters() {
    let input = b"<<<<<<<< not a marker\n========= also not\n";
    let blocks = Blocks::parse(input).unwrap();
    assert_eq!(blocks.conflict_count(), 0);
    assert_eq!(blocks.blocks.len(), 1);
}

#[test]
fn malformed_marker_sequences_are_rejected() {
    assert!(
        Blocks::parse(b"=======\n").is_err(),
        "separator with no start"
    );
    assert!(Blocks::parse(b">>>>>>> x\n").is_err(), "end with no start");
    assert!(Blocks::parse(b"<<<<<<< a\nx\n").is_err(), "unterminated");
    assert!(Blocks::parse(b"<<<<<<< a\n<<<<<<< b\n").is_err(), "nested");
}

#[test]
fn an_empty_file_has_no_blocks() {
    let blocks = Blocks::parse(b"").unwrap().blocks;
    assert!(blocks.is_empty(), "{blocks:?}");
    let blocks = Blocks::parse(b"\n").unwrap().blocks;
    assert!(blocks.is_empty(), "{blocks:?}");
}

/// Merging a release tag must name it. Kernel releases have no branch pointing at them, so
/// excluding tags from ref resolution left the user staring at an abbreviated object id.
#[tokio::test]
async fn a_tag_being_merged_is_named_not_abbreviated() {
    let repo = TestRepo::new().write("f.txt", "base\n").commit("base");
    repo.git(["checkout", "--quiet", "-b", "side"]);
    let repo = repo.write("f.txt", "side\n").commit("side");
    repo.git(["tag", "v2.0"]);
    repo.git(["checkout", "--quiet", "main"]);
    let repo = repo.write("f.txt", "main\n").commit("main");
    // Leave only the tag, as a kernel release does.
    repo.git(["branch", "-D", "side"]);

    let (runner, loc) = open(&repo).await;
    loc.merge(&runner, "v2.0", coral_core::ops::MergeMode::Auto, None)
        .await
        .unwrap();

    let op = loc.operation(&runner).await.unwrap();
    assert_eq!(
        op.labels.theirs, "v2.0",
        "the bare tag name, not tags/v2.0 or an object id"
    );
    assert_eq!(op.labels.ours, "main");
}

/// A conflicted index with nothing in the git dir to mark it.
///
/// `cherry-pick --no-commit` and `merge --no-commit` both leave one: the files are unmerged and
/// there is no `CHERRY_PICK_HEAD` or `MERGE_HEAD` to find. Reading the git dir alone said nothing
/// was happening, and the window offered no way to resolve them.
#[test]
fn an_unmerged_index_is_an_operation_even_with_no_marker_file() {
    let repo = TestRepo::new()
        .write("dummy.txt", "dummy file\n")
        .commit("first");
    repo.git(["checkout", "--quiet", "-b", "theirs"]);
    let repo = repo.write("dummy.txt", "dummy2 file\n").commit("theirs");
    repo.git(["checkout", "--quiet", "main"]);
    let repo = repo.write("dummy.txt", "dummy1 file\n").commit("ours");

    // git exits non-zero for the conflict; the fixture's own runner would panic on that.
    let _ = repo
        .command(["cherry-pick", "--no-commit", "theirs"])
        .output()
        .expect("spawn git");

    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let runner = GitRunner::discover().await.unwrap();
        let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();

        // Nothing in the git dir says so.
        assert_eq!(loc.op_state(), OpState::Clean);

        let op = loc.operation(&runner).await.unwrap();
        assert_eq!(
            op.state,
            OpState::Merge,
            "the window would show no merge tool"
        );
        // Called a merge, but there is nothing to continue: `git merge --continue` answers
        // that no merge is in progress, so the window must not offer the button.
        assert!(!op.resumable);
        assert_eq!(loc.conflicts(&runner).await.unwrap().len(), 1);
    });
}

/// git writes the message the next commit should carry into `MERGE_MSG`, and leaves it there
/// until that commit is made.
///
/// It matters most where Coral does not commit for you: a cherry-pick or a merge asked for
/// without committing leaves the changes staged and the message on disk, and the window's
/// commit box was empty. Somebody who had just picked "Oops: a stray debug line" had to type
/// its subject again from the row above.
#[tokio::test]
async fn the_message_git_prepared_for_the_next_commit_is_readable() {
    let repo = TestRepo::new().write("f.txt", "base\n").commit("base");
    repo.git(["checkout", "--quiet", "-b", "side"]);
    let repo = repo
        .write("g.txt", "side\n")
        .commit("a change worth picking");
    let picked = repo.git(["rev-parse", "HEAD"]);
    repo.git(["checkout", "--quiet", "main"]);
    let (runner, loc) = open(&repo).await;

    assert_eq!(
        loc.operation(&runner).await.unwrap().prepared,
        None,
        "nothing is pending yet"
    );

    loc.cherry_pick(&runner, &[&picked], false, None)
        .await
        .unwrap();

    let op = loc.operation(&runner).await.unwrap();
    assert_eq!(op.prepared.as_deref(), Some("a change worth picking"));
}

/// The file holds git's own comment lines, which are not part of the message.
#[tokio::test]
async fn the_prepared_message_arrives_without_the_lines_git_would_strip() {
    let repo = TestRepo::new().write("f.txt", "one\n").commit("base");
    let (runner, loc) = open(&repo).await;
    std::fs::write(
        repo.path().join(".git").join("MERGE_MSG"),
        "Merge branch 'side'\n\nwhy it was merged\n\n# Conflicts:\n#\tf.txt\n",
    )
    .unwrap();

    let op = loc.operation(&runner).await.unwrap();
    assert_eq!(
        op.prepared.as_deref(),
        Some("Merge branch 'side'\n\nwhy it was merged")
    );
}

/// A file that is nothing but comments has no message in it, and an empty box beats a blank one.
#[tokio::test]
async fn a_prepared_message_of_nothing_but_comments_is_no_message() {
    let repo = TestRepo::new().write("f.txt", "one\n").commit("base");
    let (runner, loc) = open(&repo).await;
    std::fs::write(
        repo.path().join(".git").join("MERGE_MSG"),
        "# Conflicts:\n#\tf.txt\n",
    )
    .unwrap();

    assert_eq!(loc.operation(&runner).await.unwrap().prepared, None);
}

/// A file with CRLF endings keeps its carriage return on the marker lines too.
///
/// The separator arrives as `=======\r`, which read as content swallowed the whole incoming
/// side: the pane said there was nothing on it, and resolving wrote a file with one side's
/// lines missing or a stray marker left in the middle of it.
#[test]
fn a_marker_survives_the_carriage_return_of_a_crlf_file() {
    let input = b"one\r\n<<<<<<< ours\r\nMAIN\r\n||||||| base\r\ntwo\r\n=======\r\nSIDE\r\n>>>>>>> theirs\r\none\r\n";
    let blocks = Blocks::parse(input).unwrap();

    assert_eq!(blocks.conflict_count(), 1);
    assert_eq!(
        blocks.blocks[1],
        Block::Conflict {
            base: vec!["two\r".into()],
            ours: vec!["MAIN\r".into()],
            theirs: vec!["SIDE\r".into()],
        }
    );

    // And the file it renders back keeps every one of those endings.
    assert_eq!(blocks.render_taking(Take::Theirs), "one\r\nSIDE\r\none\r\n");
    assert_eq!(blocks.render_taking(Take::Ours), "one\r\nMAIN\r\none\r\n");
}

/// Seven characters and a carriage return is a marker; seven and anything else is content.
#[test]
fn a_carriage_return_does_not_make_content_into_a_marker() {
    let input = b"=======\rstill content\n";
    let blocks = Blocks::parse(input).unwrap();
    assert_eq!(blocks.conflict_count(), 0);
}

/// A checkout where the worktree form of a file is not the form the repository stores it in.
///
/// `core.autocrlf` is the everyday case and the one Windows clones get by default.
fn crlf_conflict() -> TestRepo {
    let r = TestRepo::new();
    r.git(["config", "core.autocrlf", "true"]);
    let r = r
        .write("note.txt", "alpha\r\nbeta\r\ngamma\r\n")
        .commit("base");

    r.git(["checkout", "--quiet", "-b", "side"]);
    let r = r
        .write("note.txt", "alpha\r\nSIDE\r\ngamma\r\n")
        .commit("side");

    r.git(["checkout", "--quiet", "main"]);
    let r = r
        .write("note.txt", "alpha\r\nMAIN\r\ngamma\r\n")
        .commit("main");

    std::process::Command::new("git")
        .current_dir(r.path())
        .args(["merge", "side"])
        .output()
        .unwrap();
    r
}

/// The resolved file belongs to the worktree, not to the repository.
///
/// Stage blobs carry the repository's own form: no line endings converted, no smudge filter
/// run. Written out as they are, an `autocrlf` checkout was left with one LF file among its
/// CRLF ones, and git never said so, because cleaning it again gives back what the index
/// holds.
#[tokio::test]
async fn a_resolved_file_is_written_in_the_form_the_checkout_uses() {
    let repo = crlf_conflict();
    let (runner, loc) = open(&repo).await;

    loc.resolve(&runner, "note.txt", &Resolution::TakeTheirs)
        .await
        .unwrap();

    assert_eq!(
        std::fs::read(repo.path().join("note.txt")).unwrap(),
        b"alpha\r\nSIDE\r\ngamma\r\n"
    );
    // Staged, and nothing left over in the worktree. `git add` records the length of the file
    // it read, so a file rewritten behind its back is reported modified for ever after.
    assert_eq!(repo.git(["status", "--porcelain"]), "M  note.txt");
}

/// The same for the merge tool's own output, which is assembled from those stage blobs and so
/// arrives with the repository's line endings on every line.
#[tokio::test]
async fn an_edited_resolution_is_converted_for_the_worktree_too() {
    let repo = crlf_conflict();
    let (runner, loc) = open(&repo).await;

    loc.resolve(
        &runner,
        "note.txt",
        &Resolution::Content("alpha\nBY HAND\ngamma\n".into()),
    )
    .await
    .unwrap();

    assert_eq!(
        std::fs::read(repo.path().join("note.txt")).unwrap(),
        b"alpha\r\nBY HAND\r\ngamma\r\n"
    );
    assert_eq!(repo.git(["status", "--porcelain"]), "M  note.txt");
}

/// A smudge filter stands between the index and the worktree the same way, and Git LFS is the
/// one nearly every repository with large files uses: the index holds a pointer of a few
/// lines, the worktree holds the asset. Resolving used to leave the pointer on disk.
///
/// Stood in for here by a filter of two `sed` commands rather than by git-lfs itself, which is
/// not installed everywhere; unix only, because the filter is a shell command.
#[cfg(unix)]
#[tokio::test]
async fn a_resolved_file_is_expanded_by_the_smudge_filter() {
    let repo = TestRepo::new();
    repo.git(["config", "filter.puff.clean", "sed s/xxxxxxxxxx/@/g"]);
    repo.git(["config", "filter.puff.smudge", "sed s/@/xxxxxxxxxx/g"]);
    let repo = repo
        .write(".gitattributes", "*.big filter=puff\n")
        .write("asset.big", "xxxxxxxxxx one\n")
        .commit("base");

    repo.git(["checkout", "--quiet", "-b", "side"]);
    let repo = repo.write("asset.big", "xxxxxxxxxx side\n").commit("side");
    repo.git(["checkout", "--quiet", "main"]);
    let repo = repo.write("asset.big", "xxxxxxxxxx main\n").commit("main");
    std::process::Command::new("git")
        .current_dir(repo.path())
        .args(["merge", "side"])
        .output()
        .unwrap();

    // The index really does hold the short form, or the test proves nothing.
    assert_eq!(repo.git(["cat-file", "blob", ":3:asset.big"]), "@ side");

    let (runner, loc) = open(&repo).await;
    loc.resolve(&runner, "asset.big", &Resolution::TakeTheirs)
        .await
        .unwrap();

    assert_eq!(
        std::fs::read_to_string(repo.path().join("asset.big")).unwrap(),
        "xxxxxxxxxx side\n"
    );
    assert_eq!(repo.git(["status", "--porcelain"]), "M  asset.big");
}

/// A path git keeps outside the repository is not a path with lines to pick between.
///
/// Git LFS stores a pointer of three lines and holds the asset elsewhere. Offered as text, the
/// pane invited a resolution taking one side's object and the other's size. That pointer names
/// nothing: it commits, it pushes, and the next clone has no file there at all.
#[tokio::test]
async fn a_path_git_lfs_holds_has_no_blocks_to_pick_between() {
    let repo = TestRepo::new();
    // The attribute is what decides, so the driver itself is stood down: the fixture then
    // behaves like any other text whether or not this machine has git-lfs installed. An empty
    // `process` is what overrides the one `git lfs install` writes globally.
    repo.git(["config", "filter.lfs.process", ""]);
    repo.git(["config", "filter.lfs.clean", "cat"]);
    repo.git(["config", "filter.lfs.smudge", "cat"]);
    let repo = repo
        .write(".gitattributes", "*.png filter=lfs\n")
        .write("logo.png", "oid 0\nsize 1\n")
        .write("notes.txt", "one\n")
        .commit("base");

    repo.git(["checkout", "--quiet", "-b", "side"]);
    let repo = repo
        .write("logo.png", "oid 5\nsize 5\n")
        .write("notes.txt", "SIDE\n")
        .commit("side");
    repo.git(["checkout", "--quiet", "main"]);
    let repo = repo
        .write("logo.png", "oid 9\nsize 9\n")
        .write("notes.txt", "MAIN\n")
        .commit("main");
    repo.command(["merge", "side"]).output().unwrap();

    let (runner, loc) = open(&repo).await;
    let files = loc.conflicts(&runner).await.unwrap();
    let find = |p: &str| files.iter().find(|f| f.path == p).expect(p);

    assert_eq!(find("logo.png").whole, Some(Whole::Lfs));
    assert!(!find("logo.png").supports_blocks());
    // And an ordinary file in the same merge is still settled region by region.
    assert_eq!(find("notes.txt").whole, None);
    assert!(find("notes.txt").supports_blocks());
}

/// A conflicted submodule is a choice between two commits, not between two files.
///
/// Its index stages are commits, so reading them as content got nothing back: the pane said
/// the submodule was not conflicted, showed a region view that never finished loading, and
/// the only offer left was to delete it. A merge that conflicted in a submodule could not be
/// finished in the window at all.
#[tokio::test]
async fn a_conflicted_submodule_is_settled_by_taking_one_of_the_two_commits() {
    let (repo, _, left) = submodule_moved_both_ways();

    let (runner, loc) = open(&repo).await;
    let files = loc.conflicts(&runner).await.unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].whole, Some(Whole::Submodule));
    assert!(!files[0].supports_blocks());

    loc.resolve(&runner, "sub", &Resolution::TakeTheirs)
        .await
        .unwrap();

    // The index points at the incoming commit, and the submodule's own checkout is on it, so
    // the superproject does not go on calling the submodule modified.
    assert_eq!(repo.git(["rev-parse", ":sub"]), left);
    assert_eq!(repo.git(["-C", "sub", "rev-parse", "HEAD"]), left);
    assert_eq!(repo.git(["status", "--porcelain"]), "M  sub");
    let conflicts = loc.conflicts(&runner).await.unwrap();
    assert!(conflicts.is_empty(), "{conflicts:?}");
}

/// A branch in the submodule named as the side's commit is spelled is what `checkout` takes
/// first: its commit was recorded, and checked out, for the side asked for.
#[tokio::test]
async fn a_side_of_a_submodule_is_its_commit_whatever_a_branch_there_is_named() {
    let (repo, base, left) = submodule_moved_both_ways();
    repo.git([
        "-C",
        "sub",
        "update-ref",
        &format!("refs/heads/{left}"),
        &base,
    ]);
    let (runner, loc) = open(&repo).await;

    loc.resolve(&runner, "sub", &Resolution::TakeTheirs)
        .await
        .unwrap();

    assert_eq!(repo.git(["rev-parse", ":sub"]), left);
    assert_eq!(repo.git(["-C", "sub", "rev-parse", "HEAD"]), left);
}

// A submodule moved to `left` on `side` and to `right` on main from `base`, and the merge of
// `side` stopped on it. With the base's and `left`'s ids.
fn submodule_moved_both_ways() -> (TestRepo, String, String) {
    submodule_moved_both_ways_at("sub")
}

fn submodule_moved_both_ways_at(at: &str) -> (TestRepo, String, String) {
    let inner = TestRepo::new().write("lib.txt", "base").commit("base");
    let base = inner.git(["rev-parse", "HEAD"]);
    inner.git(["checkout", "--quiet", "-b", "left"]);
    let inner = inner.write("lib.txt", "left").commit("left");
    let left = inner.git(["rev-parse", "HEAD"]);
    inner.git(["checkout", "--quiet", "-b", "right", &base]);
    let inner = inner.write("lib.txt", "right").commit("right");
    let right = inner.git(["rev-parse", "HEAD"]);
    inner.git(["checkout", "--quiet", "--detach", &base]);

    let repo = TestRepo::new().write("a.txt", "a").commit("first");
    repo.git([
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "add",
        inner.path().to_str().unwrap(),
        at,
    ]);
    let repo = repo.commit("add the submodule");

    repo.git(["checkout", "--quiet", "-b", "side"]);
    repo.git(["-C", at, "checkout", "--quiet", &left]);
    let repo = repo.commit("side moves it");
    repo.git(["checkout", "--quiet", "main"]);
    repo.git(["-C", at, "checkout", "--quiet", &right]);
    let repo = repo.commit("main moves it");
    repo.command(["merge", "side"]).output().unwrap();
    (repo, base, left)
}

/// A folder above the submodule that is a link leads there as well: the checkout moved the HEAD
/// of a clone of the user's own in the folder linked in.
#[cfg(unix)]
#[tokio::test]
async fn a_side_is_not_taken_through_a_parent_folder_that_is_a_link() {
    let (repo, _base, _left) = submodule_moved_both_ways_at("vendor/sub");
    let elsewhere = TestRepo::new();
    let target = elsewhere.path().join("vendor");
    std::fs::rename(repo.path().join("vendor"), &target).unwrap();
    let gitdir = repo.path().join(".git/modules/vendor/sub");
    std::fs::write(
        target.join("sub/.git"),
        format!("gitdir: {}\n", gitdir.display()),
    )
    .unwrap();
    std::os::unix::fs::symlink(&target, repo.path().join("vendor")).unwrap();
    let head = |at: &std::path::Path| {
        let out = std::process::Command::new("git")
            .args(["rev-parse", "HEAD"])
            .current_dir(at)
            .output()
            .unwrap();
        String::from_utf8(out.stdout).unwrap()
    };
    let before = head(&target.join("sub"));
    let (runner, loc) = open(&repo).await;

    let took = loc
        .resolve(&runner, "vendor/sub", &Resolution::TakeTheirs)
        .await;

    assert!(matches!(took, Err(CoralError::Refused { .. })), "{took:?}");
    assert_eq!(head(&target.join("sub")), before);
}

/// A conflicted symlink points somewhere; it is not a file with a line in it.
///
/// Its stages hold the path pointed at. Written out as content they made a file where the
/// link was, and while the old link was still in place the write went through it: the new
/// target landed inside whatever the old one pointed at, that file was left modified, and
/// `git add` then recorded the link unchanged — so the side asked for was not the side staged.
#[cfg(unix)]
#[tokio::test]
async fn a_conflicted_symlink_is_repointed_rather_than_written_through() {
    fn relink(at: &std::path::Path, to: &str) {
        std::fs::remove_file(at.join("link")).unwrap();
        std::os::unix::fs::symlink(to, at.join("link")).unwrap();
    }

    let repo = TestRepo::new()
        .write("targets/ours", "OURS")
        .write("targets/theirs", "THEIRS")
        .write("targets/base", "BASE");
    std::os::unix::fs::symlink("targets/base", repo.path().join("link")).unwrap();
    let repo = repo.commit("base");

    repo.git(["checkout", "--quiet", "-b", "side"]);
    relink(repo.path(), "targets/theirs");
    let repo = repo.commit("side points it elsewhere");
    repo.git(["checkout", "--quiet", "main"]);
    relink(repo.path(), "targets/ours");
    let repo = repo.commit("main points it elsewhere");
    repo.command(["merge", "side"]).output().unwrap();

    let (runner, loc) = open(&repo).await;
    let files = loc.conflicts(&runner).await.unwrap();
    assert_eq!(files[0].whole, Some(Whole::Symlink));
    assert!(!files[0].supports_blocks());

    loc.resolve(&runner, "link", &Resolution::TakeTheirs)
        .await
        .unwrap();

    assert_eq!(
        std::fs::read_link(repo.path().join("link")).unwrap(),
        std::path::Path::new("targets/theirs")
    );
    assert_eq!(
        repo.git(["ls-files", "-s", "link"]).split(' ').next(),
        Some("120000")
    );
    // Nothing else was touched: the file the old link pointed at still says what it said.
    assert_eq!(
        std::fs::read_to_string(repo.path().join("targets/ours")).unwrap(),
        "OURS"
    );
    assert_eq!(repo.git(["status", "--porcelain"]), "M  link");
}

/// Taking a side keeps the mode git recorded for it, executable bit included.
#[cfg(unix)]
#[tokio::test]
async fn a_resolved_file_keeps_the_mode_of_the_side_taken() {
    use std::os::unix::fs::PermissionsExt as _;

    let repo = TestRepo::new().write("run.sh", "base\n");
    std::fs::set_permissions(
        repo.path().join("run.sh"),
        std::fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    let repo = repo.commit("base");

    repo.git(["checkout", "--quiet", "-b", "side"]);
    let repo = repo.write("run.sh", "side\n").commit("side");
    repo.git(["checkout", "--quiet", "main"]);
    let repo = repo.write("run.sh", "main\n").commit("main");
    repo.command(["merge", "side"]).output().unwrap();

    let (runner, loc) = open(&repo).await;
    loc.resolve(&runner, "run.sh", &Resolution::TakeTheirs)
        .await
        .unwrap();

    assert_eq!(
        std::fs::read_to_string(repo.path().join("run.sh")).unwrap(),
        "side\n"
    );
    assert_eq!(
        repo.git(["ls-files", "-s", "run.sh"]).split(' ').next(),
        Some("100755")
    );
    let mode = std::fs::metadata(repo.path().join("run.sh"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o111, 0o111, "still executable on disk");
}

/// A file too big to lay out as lines is taken whole, and is never read to find that out.
///
/// The three stages were loaded whole and all at once to look at 8000 bytes of each, so
/// opening a merge that conflicted in a 120 MB asset made the window hold a third of a
/// gigabyte. The size is asked for first now, and the bound is the one a patch is shown at.
#[tokio::test]
async fn a_file_past_the_size_a_patch_is_shown_at_is_taken_whole() {
    let big = "a line of perfectly ordinary text\n".repeat(200_000);
    assert!(big.len() > coral_core::diff::LARGE_PATCH_BYTES);

    let repo = TestRepo::new().write("big.txt", &big).commit("base");
    repo.git(["checkout", "--quiet", "-b", "side"]);
    let repo = repo
        .write("big.txt", &format!("{big}side\n"))
        .commit("side");
    repo.git(["checkout", "--quiet", "main"]);
    let repo = repo
        .write("big.txt", &format!("{big}main\n"))
        .commit("main");
    repo.command(["merge", "side"]).output().unwrap();

    let (runner, loc) = open(&repo).await;
    let files = loc.conflicts(&runner).await.unwrap();

    assert_eq!(files[0].whole, Some(Whole::TooLarge));
    assert!(!files[0].supports_blocks());
    // And asking for its blocks anyway is refused rather than answered by reading it: the
    // same file used to come back as "0 conflicts" after being loaded three times over.
    assert!(loc.conflict_blocks(&runner, "big.txt").await.is_err());
    // Still resolvable, and the file that lands is the side asked for.
    loc.resolve(&runner, "big.txt", &Resolution::TakeTheirs)
        .await
        .unwrap();
    assert!(
        std::fs::read_to_string(repo.path().join("big.txt"))
            .unwrap()
            .ends_with("side\n")
    );
}

/// The file can be gone from the worktree by the time a side is picked.
///
/// Someone deletes the conflicted file in their editor and then chooses in the window. Taking
/// a side goes through the index, and the file is laid down from there, so the answer is the
/// same as if it had still been on disk.
#[tokio::test]
async fn a_side_can_be_taken_for_a_file_no_longer_on_disk() {
    let repo = conflicted();
    std::fs::remove_file(repo.path().join("f.txt")).unwrap();

    let (runner, loc) = open(&repo).await;
    loc.resolve(&runner, "f.txt", &Resolution::TakeTheirs)
        .await
        .unwrap();

    assert_eq!(
        std::fs::read_to_string(repo.path().join("f.txt")).unwrap(),
        "one\nSIDE\nthree\nfour\nSIDE5\n"
    );
    assert!(
        !repo
            .git(["status", "--porcelain", "--", "f.txt"])
            .starts_with("MD")
    );
}

/// Past the first commit, stage 2 holds what has been replayed so far, not the target as it was.
#[tokio::test]
async fn a_rebase_past_its_first_commit_says_its_target_has_moved_on() {
    let repo = TestRepo::new().write("f.txt", "base\n").commit("base");
    repo.git(["checkout", "--quiet", "-b", "topic"]);
    let repo = repo.write("g.txt", "fine\n").commit("topic 1");
    let repo = repo.write("f.txt", "topic two\n").commit("topic 2");
    repo.git(["checkout", "--quiet", "main"]);
    let repo = repo.write("f.txt", "main\n").commit("main change");
    repo.git(["checkout", "--quiet", "topic"]);

    let (runner, loc) = open(&repo).await;
    let stopped = loc.rebase(&runner, "main", false).await.unwrap();
    assert!(!stopped.completed);
    let op = loc.operation(&runner).await.unwrap();
    assert_eq!(op.labels.ours, "main and what is replayed so far");
    assert!(
        op.labels.theirs.ends_with("(topic 2)"),
        "{}",
        op.labels.theirs
    );

    loc.op(&runner, coral_core::ops::OpAction::Abort)
        .await
        .unwrap();
}

/// The same conflict a second time, with rerere on: git resolves it as it was resolved before
/// and leaves the index unmerged. The list says so, and keeping that answer stages it as it
/// stands rather than rebuilding anything from the stages.
#[tokio::test]
async fn a_conflict_rerere_has_seen_before_is_marked_and_kept_as_resolved() {
    let repo = TestRepo::new().write("f.txt", "base\n").commit("base");
    repo.git(["checkout", "--quiet", "-b", "side"]);
    let repo = repo.write("f.txt", "side\n").commit("side");
    repo.git(["checkout", "--quiet", "main"]);
    let repo = repo.write("f.txt", "main\n").commit("main");

    let (runner, loc) = open(&repo).await;
    assert!(!loc.rerere_enabled(&runner).await.unwrap());
    loc.set_rerere(&runner, true).await.unwrap();
    assert!(loc.rerere_enabled(&runner).await.unwrap());

    let _ = repo.command(["merge", "side"]).output().unwrap();
    let first = loc.conflicts(&runner).await.unwrap();
    assert!(!first[0].recorded, "nothing is recorded the first time");
    std::fs::write(repo.path().join("f.txt"), "both\n").unwrap();
    loc.resolve(&runner, "f.txt", &Resolution::Content("both\n".into()))
        .await
        .unwrap();
    repo.git(["commit", "--quiet", "--no-edit"]);
    repo.git(["reset", "--quiet", "--hard", "HEAD~1"]);

    let _ = repo.command(["merge", "side"]).output().unwrap();
    let again = loc.conflicts(&runner).await.unwrap();
    assert_eq!(again.len(), 1);
    assert!(again[0].recorded, "resolved from the recording");
    assert_eq!(
        std::fs::read_to_string(repo.path().join("f.txt")).unwrap(),
        "both\n"
    );

    loc.resolve(&runner, "f.txt", &Resolution::Kept)
        .await
        .unwrap();
    assert_eq!(loc.conflicts(&runner).await.unwrap(), []);
    assert_eq!(repo.git(["show", ":f.txt"]), "both");

    // Off is written as false, so the rr-cache left behind does not keep it on.
    loc.set_rerere(&runner, false).await.unwrap();
    assert!(!loc.rerere_enabled(&runner).await.unwrap());
}

/// git takes a `--skip-worktree` entry as unchanged, the usual way to keep a local edit to a
/// tracked setting, and `git rm` took the folder with the edit, whichever side kept it.
#[tokio::test]
async fn a_submodule_with_an_edit_kept_out_of_sight_is_not_left_deleted() {
    for ours_dropped in [true, false] {
        let repo = submodule_dropped(ours_dropped, false);
        repo.git(["-C", "sub", "update-index", "--skip-worktree", "s"]);
        std::fs::write(repo.path().join("sub/s"), "kept out of sight\n").unwrap();
        assert_eq!(repo.git(["-C", "sub", "status", "--porcelain"]), "");
        let (runner, loc) = open(&repo).await;

        let left = loc.resolve(&runner, "sub", &Resolution::Delete).await;

        assert!(
            matches!(left, Err(CoralError::Refused { .. })),
            "{ours_dropped}: {left:?}"
        );
        assert!(repo.path().join("sub/s").is_file());
    }
}

/// A sparse checkout marks the files it leaves out as skipped too: absent, they are no edit.
#[tokio::test]
async fn a_submodule_whose_skipped_files_are_absent_is_left_deleted() {
    let repo = submodule_dropped(true, false);
    repo.git(["-C", "sub", "update-index", "--skip-worktree", "s"]);
    std::fs::remove_file(repo.path().join("sub/s")).unwrap();
    let (runner, loc) = open(&repo).await;

    let left = loc.resolve(&runner, "sub", &Resolution::Delete).await;

    assert!(left.is_ok(), "{left:?}");
    assert!(!repo.path().join("sub").exists());
}

/// A bare repository keeps no `.git` folder, its HEAD, objects and refs at its top: in a folder
/// the submodule ignores, `git rm` took it with its history.
#[tokio::test]
async fn a_submodule_our_side_kept_holding_an_ignored_bare_repository_is_not_left_deleted() {
    let repo = submodule_dropped(false, false);
    repo.git(["init", "--quiet", "--bare", "sub/vendor/mirror.git"]);
    let info = repo.path().join(".git/modules/sub/info");
    std::fs::create_dir_all(&info).unwrap();
    std::fs::write(info.join("exclude"), "vendor/\n").unwrap();
    assert_eq!(repo.git(["-C", "sub", "status", "--porcelain"]), "");
    let (runner, loc) = open(&repo).await;

    let left = loc.resolve(&runner, "sub", &Resolution::Delete).await;

    assert!(matches!(left, Err(CoralError::Refused { .. })), "{left:?}");
    assert!(repo.path().join("sub/vendor/mirror.git/HEAD").is_file());
}

/// Through a folder that is a link, the checkout moved the HEAD of the repository it led to,
/// one of the user's own, and `git add` then staged the link rather than the side asked for.
#[cfg(unix)]
#[tokio::test]
async fn a_side_is_not_taken_through_a_folder_that_is_a_link() {
    let (repo, _base, _left) = submodule_moved_both_ways();
    let elsewhere = TestRepo::new();
    let target = elsewhere.path().join("sub");
    std::fs::rename(repo.path().join("sub"), &target).unwrap();
    let gitdir = repo.path().join(".git/modules/sub");
    std::fs::write(
        target.join(".git"),
        format!("gitdir: {}\n", gitdir.display()),
    )
    .unwrap();
    std::os::unix::fs::symlink(&target, repo.path().join("sub")).unwrap();
    let head = |at: &std::path::Path| {
        let out = std::process::Command::new("git")
            .args(["rev-parse", "HEAD"])
            .current_dir(at)
            .output()
            .unwrap();
        String::from_utf8(out.stdout).unwrap()
    };
    let before = head(&target);
    let (runner, loc) = open(&repo).await;

    let took = loc.resolve(&runner, "sub", &Resolution::TakeTheirs).await;

    assert!(matches!(took, Err(CoralError::Refused { .. })), "{took:?}");
    assert_eq!(
        head(&target),
        before,
        "the repository it leads to stayed where it was"
    );
    assert!(
        repo.git(["ls-files", "--stage", "--", "sub"])
            .starts_with("160000"),
        "nothing staged as a link"
    );
}

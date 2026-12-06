//! Discarding changes: putting files back to HEAD, and removing files git has never seen.
//!
//! Every case checks the resulting content on disk and in the index, because this is the one
//! operation in the client that destroys work — passing for the wrong reason here means a user
//! loses something.

use coral_core::CoralError;
use coral_core::process::GitRunner;
use coral_core::repo::RepoLocation;
use coral_core::testutil::TestRepo;

async fn open(repo: &TestRepo) -> (GitRunner, RepoLocation) {
    let runner = GitRunner::discover().await.unwrap();
    let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
    (runner, loc)
}

#[tokio::test]
async fn puts_a_modified_file_back_in_both_the_index_and_the_worktree() {
    let repo = TestRepo::new().write("a.txt", "one\n").commit("base");
    let repo = repo.write("a.txt", "staged\n");
    let (runner, loc) = open(&repo).await;
    loc.stage(&runner, &["a.txt"]).await.unwrap();
    let repo = repo.write("a.txt", "staged and edited\n");

    loc.restore_from_head(&runner, &["a.txt"]).await.unwrap();

    assert_eq!(
        std::fs::read_to_string(repo.path().join("a.txt")).unwrap(),
        "one\n",
        "the worktree went back to HEAD"
    );
    assert_eq!(
        repo.git(["status", "--porcelain"]).trim(),
        "",
        "and so did the index"
    );
}

#[tokio::test]
async fn removes_a_file_that_was_staged_as_new() {
    // It is not in HEAD, so "back to HEAD" means gone. Unstaging alone would leave it on disk
    // as an untracked file, which is not what discarding it asked for.
    let repo = TestRepo::new().write("a.txt", "one\n").commit("base");
    let repo = repo.write("new.txt", "fresh\n");
    let (runner, loc) = open(&repo).await;
    loc.stage(&runner, &["new.txt"]).await.unwrap();

    loc.restore_from_head(&runner, &["new.txt"]).await.unwrap();

    assert!(!repo.path().join("new.txt").exists());
    assert_eq!(repo.git(["status", "--porcelain"]).trim(), "");
}

#[tokio::test]
async fn leaves_every_other_file_alone() {
    let repo = TestRepo::new()
        .write("a.txt", "one\n")
        .write("b.txt", "one\n")
        .commit("base");
    let repo = repo.write("a.txt", "edited\n").write("b.txt", "edited\n");
    let (runner, loc) = open(&repo).await;

    loc.restore_from_head(&runner, &["a.txt"]).await.unwrap();

    assert_eq!(
        std::fs::read_to_string(repo.path().join("b.txt")).unwrap(),
        "edited\n",
        "a file that was not named kept its changes"
    );
}

#[tokio::test]
async fn an_empty_list_is_not_an_instruction_to_discard_everything() {
    // The interface can hand this an empty selection, and `git restore --` with no pathspec
    // would be a very expensive way to find that out.
    let repo = TestRepo::new().write("a.txt", "one\n").commit("base");
    let repo = repo.write("a.txt", "edited\n").write("loose.txt", "new\n");
    let (runner, loc) = open(&repo).await;

    loc.restore_from_head(&runner, &[]).await.unwrap();
    loc.remove_untracked(&runner, &[]).await.unwrap();

    assert_eq!(
        std::fs::read_to_string(repo.path().join("a.txt")).unwrap(),
        "edited\n"
    );
    assert!(repo.path().join("loose.txt").exists());
}

#[tokio::test]
async fn removes_untracked_files_and_the_directories_holding_them() {
    let repo = TestRepo::new().write("a.txt", "one\n").commit("base");
    let repo = repo
        .write("loose.txt", "new\n")
        .write("fresh/inside.txt", "new\n");
    let (runner, loc) = open(&repo).await;

    loc.remove_untracked(&runner, &["loose.txt", "fresh"])
        .await
        .unwrap();

    assert!(!repo.path().join("loose.txt").exists());
    assert!(!repo.path().join("fresh").exists());
    assert_eq!(repo.git(["status", "--porcelain"]).trim(), "");
}

#[tokio::test]
async fn never_removes_an_ignored_file() {
    // Ignored paths are build output, caches and editor state. Nobody asked about them, and a
    // client that deletes a `target/` directory because someone discarded a typo has done
    // something far larger than it was told to.
    let repo = TestRepo::new()
        .write("a.txt", "one\n")
        .write(".gitignore", "build/\n")
        .commit("base");
    let repo = repo.write("build/output.bin", "artefact\n");
    let (runner, loc) = open(&repo).await;

    loc.remove_untracked(&runner, &["build"]).await.unwrap();

    assert!(
        repo.path().join("build/output.bin").exists(),
        "an ignored file survived being named directly"
    );
}

#[tokio::test]
async fn refuses_a_path_git_does_not_know_rather_than_half_finishing() {
    // git rejects the whole invocation for one unknown pathspec, so the caller has to keep
    // untracked paths out of this list. The test states that, because the alternative — a
    // silent skip — would leave the user believing the discard had happened.
    let repo = TestRepo::new().write("a.txt", "one\n").commit("base");
    let repo = repo.write("a.txt", "edited\n").write("loose.txt", "new\n");
    let (runner, loc) = open(&repo).await;

    let refused = loc
        .restore_from_head(&runner, &["a.txt", "loose.txt"])
        .await;

    assert!(refused.is_err());
    assert_eq!(
        std::fs::read_to_string(repo.path().join("a.txt")).unwrap(),
        "edited\n",
        "and nothing was discarded"
    );
}

#[tokio::test]
async fn a_file_is_taken_from_any_commit_into_the_working_copy_only() {
    let repo = TestRepo::new().write("a.txt", "first\n").commit("first");
    let first = repo.git(["rev-parse", "HEAD"]).trim().to_owned();
    let repo = repo.write("a.txt", "second\n").commit("second");
    let (runner, loc) = open(&repo).await;

    loc.restore_from(&runner, &first, &["a.txt"]).await.unwrap();

    assert_eq!(
        std::fs::read_to_string(repo.path().join("a.txt")).unwrap(),
        "first\n"
    );
    assert_eq!(
        repo.git(["diff", "--cached", "--name-only"]).trim(),
        "",
        "nothing is staged: it reads as an ordinary change"
    );
    assert_eq!(repo.git(["diff", "--name-only"]).trim(), "a.txt");
}

#[tokio::test]
async fn a_stashed_file_comes_from_the_entry_or_from_its_untracked_part() {
    let repo = TestRepo::new().write("a.txt", "base\n").commit("base");
    let repo = repo
        .write("a.txt", "stashed edit\n")
        .write("new.txt", "was untracked\n");
    repo.git(["stash", "push", "--quiet", "--include-untracked"]);
    let (runner, loc) = open(&repo).await;

    loc.restore_from_stash(&runner, 0, &["a.txt", "new.txt"])
        .await
        .unwrap();

    assert_eq!(
        std::fs::read_to_string(repo.path().join("a.txt")).unwrap(),
        "stashed edit\n"
    );
    assert_eq!(
        std::fs::read_to_string(repo.path().join("new.txt")).unwrap(),
        "was untracked\n"
    );
    assert!(
        !repo.git(["stash", "list"]).trim().is_empty(),
        "the stash itself is kept"
    );
}

/// A file the stash deleted is taken as the stash has it, gone, as one a commit deleted is; a
/// file it never had, committed since, is refused and kept with its edits.
#[tokio::test]
async fn a_file_the_stash_deleted_is_taken_as_gone_and_one_it_never_had_is_refused() {
    let repo = TestRepo::new()
        .write("gone.txt", "base\n")
        .write("kept.txt", "base\n")
        .commit("base");
    std::fs::remove_file(repo.path().join("gone.txt")).unwrap();
    repo.git(["stash", "push", "--quiet"]);
    let repo = repo.write("later.txt", "committed\n").commit("later");
    let repo = repo.write("later.txt", "edit\n");
    let (runner, loc) = open(&repo).await;

    loc.restore_from_stash(&runner, 0, &["gone.txt"])
        .await
        .unwrap();
    let never = loc.restore_from_stash(&runner, 0, &["later.txt"]).await;

    assert!(!repo.path().join("gone.txt").exists());
    assert!(
        matches!(never, Err(CoralError::Refused { .. })),
        "{never:?}"
    );
    assert_eq!(
        std::fs::read_to_string(repo.path().join("later.txt")).unwrap(),
        "edit\n"
    );
}

#[tokio::test]
async fn removes_a_staged_new_file_before_the_first_commit() {
    // No HEAD to go back to: `restore --source=HEAD` stopped with "could not resolve HEAD" and
    // the file stayed. Back to before it existed is gone, as it is with a commit to go back to.
    let repo = TestRepo::new()
        .write("keep.txt", "stays\n")
        .write("new.txt", "fresh\n");
    let (runner, loc) = open(&repo).await;
    loc.stage(&runner, &["keep.txt", "new.txt"]).await.unwrap();

    loc.restore_from_head(&runner, &["new.txt"]).await.unwrap();

    assert!(!repo.path().join("new.txt").exists());
    assert_eq!(repo.git(["status", "--porcelain"]).trim(), "A  keep.txt");
}

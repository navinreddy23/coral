//! Where a revision stands relative to HEAD, against real git.
//!
//! This is what decides the direction of every operation a ref menu offers, so getting it
//! backwards offers a fast-forward that cannot happen and hides the one that can.

use coral_core::process::GitRunner;
use coral_core::refs::Ancestry;
use coral_core::repo::RepoLocation;
use coral_core::testutil::TestRepo;

async fn open(repo: &TestRepo) -> (GitRunner, RepoLocation) {
    let runner = GitRunner::discover().await.unwrap();
    let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
    (runner, loc)
}

/// master ahead of a tag and a branch, with one branch ahead of it and one diverged.
fn spread() -> TestRepo {
    let repo = TestRepo::new().write("f.txt", "1\n").commit("first");
    repo.git(["tag", "v1.0.0"]);
    let repo = repo.write("f.txt", "2\n").commit("second");
    repo.git(["branch", "behind", "HEAD~1"]);
    repo.git(["checkout", "--quiet", "-b", "sideways", "HEAD~1"]);
    let repo = repo.write("g.txt", "s\n").commit("a diverged commit");
    repo.git(["checkout", "--quiet", "main"]);
    let repo = repo.write("f.txt", "3\n").commit("third");
    repo.git(["checkout", "--quiet", "-b", "ahead"]);
    let repo = repo.write("f.txt", "4\n").commit("fourth");
    repo.git(["tag", "-a", "-m", "later", "v2.0.0"]);
    repo.git(["checkout", "--quiet", "main"]);
    repo
}

#[tokio::test]
async fn a_tag_the_branch_has_passed_is_behind() {
    // The reported bug: right-clicking v1.0.0 on a master that already contains it offered to
    // fast-forward master back to it, which git cannot do.
    let repo = spread();
    let (runner, loc) = open(&repo).await;
    assert_eq!(
        loc.ancestry(&runner, "v1.0.0").await.unwrap(),
        Ancestry::Behind
    );
    assert_eq!(
        loc.ancestry(&runner, "behind").await.unwrap(),
        Ancestry::Behind
    );
}

#[tokio::test]
async fn a_branch_with_commits_this_one_lacks_is_ahead() {
    let repo = spread();
    let (runner, loc) = open(&repo).await;
    assert_eq!(
        loc.ancestry(&runner, "ahead").await.unwrap(),
        Ancestry::Ahead
    );
}

#[tokio::test]
async fn an_annotated_tag_is_read_by_the_commit_it_points_at() {
    // Without `^{commit}` the comparison is against the tag object, which is an ancestor of
    // nothing, so every annotated tag came back diverged.
    let repo = spread();
    let (runner, loc) = open(&repo).await;
    assert_eq!(
        loc.ancestry(&runner, "v2.0.0").await.unwrap(),
        Ancestry::Ahead
    );
}

#[tokio::test]
async fn neither_containing_the_other_is_diverged() {
    let repo = spread();
    let (runner, loc) = open(&repo).await;
    assert_eq!(
        loc.ancestry(&runner, "sideways").await.unwrap(),
        Ancestry::Diverged
    );
}

#[tokio::test]
async fn the_commit_head_is_on_is_neither_ahead_nor_behind() {
    // `--is-ancestor` answers yes both ways for the same commit, which would read as ahead or
    // behind depending on which question was asked first.
    let repo = spread();
    let (runner, loc) = open(&repo).await;
    assert_eq!(loc.ancestry(&runner, "main").await.unwrap(), Ancestry::Same);
    assert_eq!(loc.ancestry(&runner, "HEAD").await.unwrap(), Ancestry::Same);
}

#[tokio::test]
async fn an_unknown_revision_is_an_error_rather_than_a_guess() {
    let repo = spread();
    let (runner, loc) = open(&repo).await;
    assert!(loc.ancestry(&runner, "no-such-ref").await.is_err());
}

/// Rebasing a merge onto a teammate's work replays everything it brought in as new commits
/// and asks for its conflicts again, so the window asks this before offering a rebase pull.
#[tokio::test]
async fn a_merge_not_yet_on_the_upstream_is_noticed_and_plain_commits_are_not() {
    let repo = TestRepo::new().write("f.txt", "1\n").commit("first");
    repo.git(["update-ref", "refs/remotes/origin/main", "HEAD"]);
    repo.git(["config", "remote.origin.url", "/nowhere"]);
    repo.git([
        "config",
        "remote.origin.fetch",
        "+refs/heads/*:refs/remotes/origin/*",
    ]);
    repo.git(["config", "branch.main.remote", "origin"]);
    repo.git(["config", "branch.main.merge", "refs/heads/main"]);
    repo.git(["checkout", "--quiet", "-b", "side"]);
    let repo = repo.write("g.txt", "s\n").commit("side");
    repo.git(["checkout", "--quiet", "main"]);
    let repo = repo.write("f.txt", "2\n").commit("plain");
    let (runner, loc) = open(&repo).await;
    assert!(!loc.merges_since(&runner, "@{upstream}").await.unwrap());

    repo.git(["merge", "--quiet", "--no-edit", "side"]);
    assert!(loc.merges_since(&runner, "@{upstream}").await.unwrap());
}

/// A branch with an upstream at its tip, as a clone that has just pushed it would have.
fn pushed() -> TestRepo {
    let repo = TestRepo::new().write("f.txt", "1\n").commit("first");
    let repo = repo.write("f.txt", "2\n").commit("pushed");
    // A remote of its own on disk, so the push is a real one and leaves git's own record of it.
    let remote = repo.path().join(".git").join("remote.git");
    repo.git(["init", "-q", "--bare", remote.to_str().unwrap()]);
    repo.git(["remote", "add", "origin", remote.to_str().unwrap()]);
    repo.git(["push", "-q", "-u", "origin", "main"]);
    repo
}

/// A push refused after the branch was rebased or amended is a branch whose remote still has
/// the commits it replaced. Pulling brings those back beside their new versions, so the window
/// offers forcing first — but only for this, and never when somebody else's work is there.
#[tokio::test]
async fn a_branch_rewritten_after_it_was_pushed_is_told_from_one_behind() {
    let repo = pushed();
    let (runner, loc) = open(&repo).await;
    assert!(
        !loc.push_replaces_only_own(&runner).await.unwrap(),
        "level with its upstream"
    );

    repo.git(["commit", "-q", "--amend", "-m", "pushed, reworded"]);
    assert!(
        loc.push_replaces_only_own(&runner).await.unwrap(),
        "amended after the push"
    );
}

#[tokio::test]
async fn a_branch_whose_upstream_moved_on_has_not_been_rewritten() {
    let repo = pushed();
    // Somebody else's commit on the remote, fetched: this branch never stood there.
    repo.git(["checkout", "-q", "--detach"]);
    let repo = repo
        .write("f.txt", "theirs\n")
        .commit("a teammate's commit");
    repo.git(["update-ref", "refs/remotes/origin/main", "HEAD"]);
    repo.git(["checkout", "-q", "main"]);
    let repo = repo.write("g.txt", "mine\n").commit("my own commit");
    let (runner, loc) = open(&repo).await;
    assert!(!loc.push_replaces_only_own(&runner).await.unwrap());
}

#[tokio::test]
async fn a_branch_ahead_of_its_upstream_has_not_been_rewritten() {
    let repo = pushed().write("f.txt", "3\n").commit("not pushed yet");
    let (runner, loc) = open(&repo).await;
    assert!(!loc.push_replaces_only_own(&runner).await.unwrap());
}

/// A teammate's commit pulled here by a fast-forward, then the pull undone and the remote
/// fetched again. The branch once stood at the teammate's commit, but forcing over it would
/// delete their work, so this is not a rewrite.
#[tokio::test]
async fn an_undone_pull_of_a_teammates_commit_is_not_a_rewrite() {
    let repo = pushed();
    let pushed_at = repo.git(["rev-parse", "HEAD"]);
    repo.git(["checkout", "-q", "--detach"]);
    let repo = repo
        .write("f.txt", "theirs\n")
        .commit("a teammate's commit");
    repo.git(["update-ref", "refs/remotes/origin/main", "HEAD"]);
    repo.git(["checkout", "-q", "main"]);
    // Pull, fast-forward.
    repo.git(["merge", "--ff-only", "-q", "refs/remotes/origin/main"]);
    // Undo the pull.
    repo.git(["reset", "-q", "--hard", &pushed_at]);
    let repo = repo.write("g.txt", "mine\n").commit("my own commit");
    let (runner, loc) = open(&repo).await;
    assert!(
        !loc.push_replaces_only_own(&runner).await.unwrap(),
        "the remote holds a teammate's commit this branch never pushed"
    );
}

/// The push goes to `origin/<branch>`, and so does its lease, whatever the branch follows. A
/// branch made from `origin/main` follows it; asking about `origin/main` while a teammate's
/// commit sat on `origin/feature` made forcing lead, and the force deleted it.
#[tokio::test]
async fn a_teammates_commit_where_the_push_goes_is_not_replaced_whatever_the_upstream() {
    let repo = pushed();
    let remote = repo.path().join(".git").join("remote.git");
    let mate = repo.path().join(".git").join("mate");
    let mate = mate.to_str().unwrap();
    repo.git(["checkout", "-q", "-b", "feature", "origin/main"]);
    let repo = repo.write("feat.txt", "mine\n").commit("my feature");
    repo.git(["push", "-q", "origin", "feature"]);
    repo.git([
        "clone",
        "-q",
        "-b",
        "feature",
        remote.to_str().unwrap(),
        mate,
    ]);
    std::fs::write(format!("{mate}/theirs.txt"), "theirs\n").unwrap();
    repo.git(["-C", mate, "add", "theirs.txt"]);
    repo.git(["-C", mate, "commit", "-q", "-m", "a teammate's commit"]);
    repo.git(["-C", mate, "push", "-q", "origin", "feature"]);
    repo.git(["checkout", "-q", "main"]);
    let repo = repo.write("m.txt", "on main\n").commit("my main commit");
    repo.git(["push", "-q", "origin", "main"]);
    repo.git(["checkout", "-q", "feature"]);
    let repo = repo.write("feat.txt", "more\n").commit("more feature");
    repo.git(["fetch", "-q", "origin"]);
    let (runner, loc) = open(&repo).await;
    assert!(!loc.push_replaces_only_own(&runner).await.unwrap());
}

/// Pulled a teammate's commit, pushed one of mine on top, then took both off the branch: the
/// remote's tip is mine, but forcing would delete theirs under it.
#[tokio::test]
async fn a_teammates_commit_under_one_pushed_from_here_is_not_replaced() {
    let repo = pushed();
    let base = repo.git(["rev-parse", "HEAD"]);
    let remote = repo.path().join(".git").join("remote.git");
    let mate = repo.path().join(".git").join("mate");
    let mate = mate.to_str().unwrap();
    repo.git(["clone", "-q", "-b", "main", remote.to_str().unwrap(), mate]);
    std::fs::write(format!("{mate}/theirs.txt"), "theirs\n").unwrap();
    repo.git(["-C", mate, "add", "theirs.txt"]);
    repo.git(["-C", mate, "commit", "-q", "-m", "a teammate's commit"]);
    repo.git(["-C", mate, "push", "-q", "origin", "main"]);
    repo.git(["pull", "-q", "--ff-only"]);
    let repo = repo.write("g.txt", "mine\n").commit("my commit");
    repo.git(["push", "-q"]);
    repo.git(["reset", "-q", "--hard", base.trim()]);
    let repo = repo
        .write("g.txt", "mine, again\n")
        .commit("my commit, again");
    let (runner, loc) = open(&repo).await;
    assert!(!loc.push_replaces_only_own(&runner).await.unwrap());
}

/// A shared branch rebased here: the teammate's commit on it is carried along as a new copy,
/// so forcing loses nothing of theirs, and the rebase's own pushed commits were replaced.
#[tokio::test]
async fn a_shared_branch_rebased_here_is_replaced_by_its_own_copies() {
    let repo = pushed();
    let remote = repo.path().join(".git").join("remote.git");
    let mate = repo.path().join(".git").join("mate");
    let mate = mate.to_str().unwrap();
    repo.git(["clone", "-q", "-b", "main", remote.to_str().unwrap(), mate]);
    std::fs::write(format!("{mate}/theirs.txt"), "theirs\n").unwrap();
    repo.git(["-C", mate, "add", "theirs.txt"]);
    repo.git(["-C", mate, "commit", "-q", "-m", "a teammate's commit"]);
    repo.git(["-C", mate, "push", "-q", "origin", "main"]);
    repo.git(["pull", "-q", "--ff-only"]);
    let repo = repo.write("g.txt", "mine\n").commit("my commit");
    repo.git(["push", "-q"]);
    // Reworded: a new commit with the same change, as a rebase or an amend leaves.
    repo.git(["commit", "-q", "--amend", "-m", "my commit, reworded"]);
    let (runner, loc) = open(&repo).await;
    assert!(loc.push_replaces_only_own(&runner).await.unwrap());
}

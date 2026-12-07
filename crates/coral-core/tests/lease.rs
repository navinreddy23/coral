//! A forced push that stands on what was read, and the judgement of whose commits it replaces,
//! against bare repositories on disk.

use std::path::Path;

use coral_core::error::CoralError;
use coral_core::lease::{ForcePlan, Replaces};
use coral_core::process::GitRunner;
use coral_core::remote::{PushFlag, PushResult};
use coral_core::repo::RepoLocation;
use coral_core::testutil::{Teammate, TestRepo, with_origin};

async fn open(repo: &TestRepo) -> (GitRunner, RepoLocation) {
    let runner = GitRunner::discover().await.unwrap();
    let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
    (runner, loc)
}

fn at(origin: &Path, name: &str) -> String {
    let out = std::process::Command::new("git")
        .arg("--git-dir")
        .arg(origin)
        .args(["rev-parse", name])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

/// `feature`, two commits of this clone's own, pushed with an upstream and checked out.
fn pushed_feature() -> (TestRepo, tempfile::TempDir, std::path::PathBuf) {
    let (repo, home, origin) = with_origin();
    repo.git(["checkout", "--quiet", "-b", "feature"]);
    let repo = repo
        .write("a.txt", "a\n")
        .commit("a")
        .write("b.txt", "b\n")
        .commit("b");
    repo.git(["push", "--quiet", "--set-upstream", "origin", "feature"]);
    (repo, home, origin)
}

/// The last commit made again with other content, as an amend after a review does.
fn amend(repo: &TestRepo, contents: &str) {
    std::fs::write(repo.path().join("b.txt"), contents).unwrap();
    repo.git(["commit", "--quiet", "--all", "--amend", "--no-edit"]);
}

async fn plan(repo: &TestRepo) -> ForcePlan {
    plan_at(repo.path()).await
}

async fn plan_at(path: &Path) -> ForcePlan {
    let runner = GitRunner::discover().await.unwrap();
    let loc = RepoLocation::discover(&runner, path).await.unwrap();
    loc.force_plan(&runner, None, None)
        .await
        .unwrap()
        .expect("a plan for the branch checked out")
}

async fn force(repo: &TestRepo, plan: &ForcePlan) -> Result<Vec<PushResult>, CoralError> {
    let (runner, loc) = open(repo).await;
    loc.force_push(&runner, &plan.lease, |_| {}).await
}

/// A teammate who commits under this clone's own email, from another machine.
fn same_person_elsewhere(origin: &Path) -> Teammate {
    Teammate::committing_as(origin, "fixture@coral.test")
}

#[tokio::test]
async fn an_amend_after_pushing_replaces_only_this_clones_own_commit() {
    let (repo, _home, _origin) = pushed_feature();
    let pushed = repo.git(["rev-parse", "feature"]);
    amend(&repo, "b, as reviewed\n");

    let plan = plan(&repo).await;

    assert_eq!(plan.lease.remote, "origin");
    assert_eq!(plan.lease.branch, "feature");
    assert_eq!(plan.lease.expect.as_deref(), Some(pushed.as_str()));
    assert_eq!(plan.lease.tip, repo.git(["rev-parse", "feature"]));
    assert_eq!(plan.replaces, Replaces::OwnOnly { commits: 1 });
}

#[tokio::test]
async fn a_branch_rebased_onto_a_moved_main_replaces_only_its_own_commits() {
    let (repo, _home, _origin) = pushed_feature();
    repo.git(["checkout", "--quiet", "main"]);
    let repo = repo.write("m.txt", "main moved\n").commit("main moved");
    repo.git(["push", "--quiet", "origin", "main"]);
    repo.git(["checkout", "--quiet", "feature"]);
    repo.git(["rebase", "--quiet", "main"]);

    assert_eq!(plan(&repo).await.replaces, Replaces::OwnOnly { commits: 2 });
}

/// A partial clone writes its filter after the fetch URL, which read as another URL than the
/// one it pushes to, and nothing was planned for any branch.
#[tokio::test]
async fn a_partial_clone_is_planned_as_any_other() {
    let (repo, _home, _origin) = pushed_feature();
    repo.git(["config", "remote.origin.partialclonefilter", "blob:none"]);
    amend(&repo, "b, as reviewed\n");

    assert_eq!(plan(&repo).await.replaces, Replaces::OwnOnly { commits: 1 });
}

/// A clone of `origin` by this person, with one commit of its own pushed on `main`.
fn a_clone_that_pushed_on_main(origin: &Path) -> Teammate {
    let clone = same_person_elsewhere(origin);
    clone.write("c.txt", "c\n");
    clone.git(&["add", "c.txt"]);
    clone.git(&["commit", "--quiet", "-m", "c"]);
    clone.git(&["push", "--quiet", "origin", "main"]);
    clone
}

#[tokio::test]
async fn an_amend_on_a_branch_that_came_with_the_clone_replaces_only_its_own_commit() {
    let (_repo, _home, origin) = with_origin();
    // A clone writes its remote-tracking refs with no reflog, so the oldest entry, the push,
    // starts from the cloned commit rather than from nothing.
    let clone = a_clone_that_pushed_on_main(&origin);
    clone.write("c.txt", "c, as reviewed\n");
    clone.git(&["commit", "--quiet", "--all", "--amend", "--no-edit"]);

    assert_eq!(
        plan_at(&clone.path()).await.replaces,
        Replaces::OwnOnly { commits: 1 }
    );
}

#[tokio::test]
async fn a_commit_that_came_with_the_clone_is_not_judged_own() {
    let (repo, _home, origin) = with_origin();
    let repo = repo.write("f.txt", "two\n").commit("second");
    repo.git(["push", "--quiet", "origin", "main"]);
    // Under this clone's own email, so only what the ref held before its first entry can tell.
    let clone = a_clone_that_pushed_on_main(&origin);
    clone.git(&["reset", "--quiet", "--hard", "HEAD~2"]);
    clone.write("d.txt", "afresh\n");
    clone.git(&["add", "d.txt"]);
    clone.git(&["commit", "--quiet", "-m", "afresh"]);

    assert_eq!(plan_at(&clone.path()).await.replaces, Replaces::Unproven);
}

#[tokio::test]
async fn forcing_puts_the_branch_as_it_was_read_on_the_remote() {
    let (repo, _home, origin) = pushed_feature();
    amend(&repo, "b, as reviewed\n");
    let plan = plan(&repo).await;

    let results = force(&repo, &plan).await.unwrap();

    assert_eq!(results[0].flag, PushFlag::Forced, "{results:?}");
    assert_eq!(at(&origin, "refs/heads/feature"), plan.lease.tip);
}

#[tokio::test]
async fn a_teammates_commit_fetched_while_the_question_is_open_is_not_forced_away() {
    let (repo, _home, origin) = pushed_feature();
    amend(&repo, "b, as reviewed\n");
    let plan = plan(&repo).await;

    let other = Teammate::of(&origin);
    other.git(&["checkout", "--quiet", "feature"]);
    other.write("c.txt", "theirs\n");
    other.git(&["add", "c.txt"]);
    other.git(&["commit", "--quiet", "-m", "theirs"]);
    other.git(&["push", "--quiet", "origin", "feature"]);
    let theirs = at(&origin, "refs/heads/feature");
    // What the timer, or the terminal beside the graph, does while the dialog waits.
    repo.git(["fetch", "--quiet", "origin"]);

    let results = force(&repo, &plan).await.unwrap();

    assert_eq!(results[0].flag, PushFlag::Rejected, "{results:?}");
    assert!(results[0].summary.contains("stale info"), "{results:?}");
    assert_eq!(at(&origin, "refs/heads/feature"), theirs);
}

#[tokio::test]
async fn a_branch_moved_here_while_the_question_is_open_is_not_pushed() {
    let (repo, _home, origin) = pushed_feature();
    let pushed = at(&origin, "refs/heads/feature");
    amend(&repo, "b, as reviewed\n");
    let plan = plan(&repo).await;
    repo.git(["reset", "--quiet", "--hard", "main"]);

    let refused = force(&repo, &plan).await.unwrap_err();

    assert!(
        matches!(&refused, CoralError::Refused { detail, .. }
            if detail.contains("feature has moved")),
        "{refused:?}"
    );
    assert_eq!(at(&origin, "refs/heads/feature"), pushed);
}

#[tokio::test]
async fn a_branch_that_follows_another_is_forced_to_its_own_name() {
    let (repo, _home, origin) = with_origin();
    let main = at(&origin, "refs/heads/main");
    repo.git([
        "checkout",
        "--quiet",
        "-b",
        "feature",
        "--track",
        "origin/main",
    ]);
    repo.git(["config", "push.default", "upstream"]);
    let repo = repo.write("a.txt", "a\n").commit("a");
    let (runner, loc) = open(&repo).await;

    let plan = loc
        .force_plan(&runner, Some("origin"), Some("feature"))
        .await
        .unwrap()
        .expect("a plan for the branch named");
    assert_eq!(plan.lease.expect, None, "origin has no feature yet");
    assert_eq!(plan.replaces, Replaces::Unproven);
    force(&repo, &plan).await.unwrap();

    assert_eq!(at(&origin, "refs/heads/main"), main, "main was forced");
    assert_eq!(at(&origin, "refs/heads/feature"), plan.lease.tip);
}

/// Named, as the command line plans it: with no names a push mapping is not planned at all.
#[tokio::test]
async fn a_forcing_push_refspec_in_the_config_does_not_lift_the_lease() {
    let (repo, _home, origin) = pushed_feature();
    repo.git([
        "config",
        "--add",
        "remote.origin.push",
        "+refs/heads/*:refs/heads/*",
    ]);
    amend(&repo, "b, as reviewed\n");
    let (runner, loc) = open(&repo).await;
    let plan = loc
        .force_plan(&runner, Some("origin"), Some("feature"))
        .await
        .unwrap()
        .expect("a plan for the branch named");
    let other = Teammate::of(&origin);
    other.git(&["checkout", "--quiet", "feature"]);
    other.write("c.txt", "theirs\n");
    other.git(&["add", "c.txt"]);
    other.git(&["commit", "--quiet", "-m", "theirs"]);
    other.git(&["push", "--quiet", "origin", "feature"]);
    let theirs = at(&origin, "refs/heads/feature");
    repo.git(["fetch", "--quiet", "origin"]);

    let results = force(&repo, &plan).await.unwrap();

    assert_eq!(results[0].flag, PushFlag::Rejected, "{results:?}");
    assert_eq!(at(&origin, "refs/heads/feature"), theirs);
}

#[tokio::test]
async fn a_teammates_commit_fetched_and_not_pulled_is_not_judged_own() {
    let (repo, _home, origin) = pushed_feature();
    // Under this clone's own email, so only the reflog can tell: it came in by a fetch.
    let other = same_person_elsewhere(&origin);
    other.git(&["checkout", "--quiet", "feature"]);
    other.write("c.txt", "from the laptop\n");
    other.git(&["add", "c.txt"]);
    other.git(&["commit", "--quiet", "-m", "from the laptop"]);
    other.git(&["push", "--quiet", "origin", "feature"]);
    repo.git(["fetch", "--quiet", "origin"]);
    amend(&repo, "b, as reviewed\n");

    assert_eq!(plan(&repo).await.replaces, Replaces::Unproven);
}

#[tokio::test]
async fn a_commit_pulled_from_elsewhere_and_pushed_on_from_here_is_not_judged_own() {
    let (repo, _home, origin) = pushed_feature();
    let other = same_person_elsewhere(&origin);
    other.git(&["checkout", "--quiet", "feature"]);
    other.write("c.txt", "from the laptop\n");
    other.git(&["add", "c.txt"]);
    other.git(&["commit", "--quiet", "-m", "from the laptop"]);
    other.git(&["push", "--quiet", "origin", "feature"]);
    // Pushed from here as well, on top: what came in by the fetch is still not this clone's.
    repo.git(["pull", "--quiet", "--ff-only"]);
    let repo = repo.write("d.txt", "mine\n").commit("mine");
    repo.git(["push", "--quiet", "origin", "feature"]);
    repo.git(["reset", "--quiet", "--hard", "HEAD~2"]);
    amend(&repo, "b, as reviewed\n");

    assert_eq!(plan(&repo).await.replaces, Replaces::Unproven);
}

#[tokio::test]
async fn a_teammates_commit_pulled_and_pushed_from_here_is_not_judged_own() {
    let (repo, _home, origin) = pushed_feature();
    let other = Teammate::of(&origin);
    other.git(&["checkout", "--quiet", "feature"]);
    other.write("c.txt", "theirs\n");
    other.git(&["add", "c.txt"]);
    other.git(&["commit", "--quiet", "-m", "theirs"]);
    let elsewhere = tempfile::tempdir().unwrap();
    let bare = elsewhere.path().join("theirs.git");
    other.git(&["init", "--quiet", "--bare", bare.to_str().unwrap()]);
    other.git(&["push", "--quiet", bare.to_str().unwrap(), "feature"]);
    // From a URL, so no remote-tracking ref records where it came from: only who wrote it can.
    repo.git([
        "pull",
        "--quiet",
        "--no-rebase",
        bare.to_str().unwrap(),
        "feature",
    ]);
    repo.git(["push", "--quiet", "origin", "feature"]);
    repo.git(["reset", "--quiet", "--hard", "HEAD~2"]);
    let repo = repo.write("d.txt", "again\n").commit("again");

    assert_eq!(plan(&repo).await.replaces, Replaces::Unproven);
}

#[tokio::test]
async fn a_merge_of_another_branch_pushed_from_here_is_not_judged_own() {
    let (repo, _home, origin) = pushed_feature();
    let other = Teammate::of(&origin);
    other.git(&["checkout", "--quiet", "-b", "other"]);
    other.write("o.txt", "theirs\n");
    other.git(&["add", "o.txt"]);
    other.git(&["commit", "--quiet", "-m", "theirs"]);
    other.git(&["push", "--quiet", "origin", "other"]);
    repo.git(["fetch", "--quiet", "origin"]);
    repo.git(["merge", "--quiet", "--no-edit", "origin/other"]);
    repo.git(["push", "--quiet", "origin", "feature"]);
    repo.git(["reset", "--quiet", "--hard", "HEAD~1"]);
    amend(&repo, "b, without the merge\n");

    assert_eq!(plan(&repo).await.replaces, Replaces::Unproven);
}

#[tokio::test]
async fn a_reflog_missing_where_the_branch_came_from_is_not_trusted() {
    let (repo, _home, origin) = with_origin();
    let other = same_person_elsewhere(&origin);
    other.git(&["checkout", "--quiet", "-b", "feature"]);
    other.write("c.txt", "from the laptop\n");
    other.git(&["add", "c.txt"]);
    other.git(&["commit", "--quiet", "-m", "from the laptop"]);
    other.git(&["push", "--quiet", "origin", "feature"]);
    repo.git(["fetch", "--quiet", "origin"]);
    repo.git(["checkout", "--quiet", "feature"]);
    let repo = repo.write("d.txt", "mine\n").commit("mine");
    repo.git(["push", "--quiet", "origin", "feature"]);
    // The fetch that created it, gone as an expiry takes the oldest entries: only the length
    // of what is left can show something is missing.
    repo.git(["reflog", "delete", "refs/remotes/origin/feature@{1}"]);
    repo.git(["reset", "--quiet", "--hard", "main"]);
    let repo = repo.write("e.txt", "afresh\n").commit("afresh");

    assert_eq!(plan(&repo).await.replaces, Replaces::Unproven);
}

#[tokio::test]
async fn a_remote_tracking_ref_pruned_and_pushed_again_is_not_trusted_for_others_commits() {
    let (repo, _home, origin) = with_origin();
    let other = Teammate::of(&origin);
    other.git(&["checkout", "--quiet", "-b", "feature"]);
    other.write("c.txt", "theirs\n");
    other.git(&["add", "c.txt"]);
    other.git(&["commit", "--quiet", "-m", "theirs"]);
    other.git(&["push", "--quiet", "origin", "feature"]);
    repo.git(["fetch", "--quiet", "origin"]);
    repo.git(["checkout", "--quiet", "feature"]);
    other.git(&["push", "--quiet", "origin", "--delete", "feature"]);
    // The pruned ref takes its reflog with it, and the push makes a new one that knows only
    // the push: every check of the reflog then passes.
    repo.git(["fetch", "--quiet", "--prune", "origin"]);
    let repo = repo.write("d.txt", "mine\n").commit("mine");
    repo.git(["push", "--quiet", "origin", "feature"]);
    repo.git(["reset", "--quiet", "--hard", "main"]);
    let repo = repo.write("e.txt", "afresh\n").commit("afresh");

    assert_eq!(plan(&repo).await.replaces, Replaces::Unproven);
}

/// The menu's Force has no refusal line to say where the push went, and planned the branch's
/// own name on origin whatever git's push of it does. Under a mapping to `me/*`, or with the
/// branch following another name, that forced over a teammate's branch of the same name.
#[tokio::test]
async fn a_branch_whose_push_goes_elsewhere_is_not_planned() {
    let (repo, _home, _origin) = pushed_feature();
    let (runner, loc) = open(&repo).await;
    repo.git([
        "config",
        "remote.origin.push",
        "refs/heads/*:refs/heads/me/*",
    ]);
    assert_eq!(loc.force_plan(&runner, None, None).await.unwrap(), None);

    repo.git(["config", "--unset", "remote.origin.push"]);
    repo.git(["branch", "--quiet", "--set-upstream-to", "origin/main"]);
    repo.git(["config", "push.default", "upstream"]);
    assert_eq!(loc.force_plan(&runner, None, None).await.unwrap(), None);
}

/// A background gc expires reflog entries from the middle once a forced update has left their
/// commits unreachable, and with them the fetch that brought a commit pushed from another
/// machine under the same email. Every entry left read "update by push".
#[tokio::test]
async fn a_reflog_with_a_gap_is_not_trusted() {
    let (repo, _home, origin) = pushed_feature();
    let other = same_person_elsewhere(&origin);
    other.git(&["checkout", "--quiet", "feature"]);
    other.write("c.txt", "from the laptop\n");
    other.git(&["add", "c.txt"]);
    other.git(&["commit", "--quiet", "-m", "from the laptop"]);
    other.git(&["push", "--quiet", "origin", "feature"]);
    repo.git(["fetch", "--quiet", "origin"]);
    other.write("c.txt", "from the laptop, amended\n");
    other.git(&["commit", "--quiet", "--all", "--amend", "--no-edit"]);
    other.git(&["push", "--quiet", "--force", "origin", "feature"]);
    repo.git(["fetch", "--quiet", "origin"]);
    repo.git(["reset", "--quiet", "--hard", "origin/feature"]);
    let repo = repo.write("u.txt", "u\n").commit("u");
    repo.git(["push", "--quiet", "origin", "feature"]);
    repo.git([
        "reflog",
        "expire",
        "--expire-unreachable=now",
        "--expire=never",
        "refs/remotes/origin/feature",
    ]);
    repo.git(["rebase", "--quiet", "--onto", "HEAD~2", "HEAD~1", "feature"]);
    amend(&repo, "b, as reviewed\n");

    assert_eq!(plan(&repo).await.replaces, Replaces::Unproven);
}

/// git reads a push's source as a ref name before an object id, and a branch named with forty
/// hex digits is a name. One named as the tip was pushed in its place.
#[tokio::test]
async fn a_branch_named_like_the_tip_does_not_change_what_is_pushed() {
    let (repo, _home, origin) = pushed_feature();
    amend(&repo, "b, as reviewed\n");
    let plan = plan(&repo).await;
    let main = repo.git(["rev-parse", "main"]);
    repo.git([
        "update-ref",
        &format!("refs/heads/{}", plan.lease.tip),
        &main,
    ]);

    force(&repo, &plan).await.unwrap();

    assert_eq!(at(&origin, "refs/heads/feature"), plan.lease.tip);
}

/// A teammate's spacing fix, fetched, pulled, and built on with a commit of this clone's own,
/// pushed from here. Rewritten here with a twin of that fix that differs only in whitespace,
/// both go. Patch ids ignore whitespace: matched away as the same change, the teammate's
/// commit would leave only this clone's own, and Force would lead over it.
#[tokio::test]
async fn a_whitespace_twin_of_a_change_here_still_counts_as_replaced() {
    let (repo, _home, origin) = pushed_feature();
    let other = same_person_elsewhere(&origin);
    other.git(&["checkout", "--quiet", "feature"]);
    other.write("w.txt", "x  =  1\n");
    other.git(&["add", "w.txt"]);
    other.git(&["commit", "--quiet", "-m", "spacing"]);
    other.git(&["push", "--quiet", "origin", "feature"]);
    repo.git(["pull", "--quiet", "--ff-only", "origin", "feature"]);
    let repo = repo.write("o.txt", "mine\n").commit("mine");
    repo.git(["push", "--quiet", "origin", "feature"]);
    repo.git(["reset", "--quiet", "--hard", "HEAD~2"]);
    let repo = repo
        .write("w.txt", "x = 1\n")
        .commit("spacing")
        .write("o.txt", "mine, again\n")
        .commit("mine");

    assert_eq!(plan(&repo).await.replaces, Replaces::Unproven);
}

#[tokio::test]
async fn a_shallow_clone_is_not_judged() {
    let (repo, _home, _origin) = pushed_feature();
    amend(&repo, "b, as reviewed\n");
    let root = repo.git(["rev-list", "--max-parents=0", "HEAD"]);
    std::fs::write(repo.path().join(".git/shallow"), format!("{root}\n")).unwrap();

    assert_eq!(plan(&repo).await.replaces, Replaces::Unproven);
}

#[tokio::test]
async fn with_no_reflog_nothing_is_judged_own() {
    let (repo, _home, _origin) = with_origin();
    repo.git(["config", "core.logAllRefUpdates", "false"]);
    repo.git(["checkout", "--quiet", "-b", "feature"]);
    let repo = repo.write("b.txt", "b\n").commit("b");
    repo.git(["push", "--quiet", "--set-upstream", "origin", "feature"]);
    amend(&repo, "b, as reviewed\n");

    assert_eq!(plan(&repo).await.replaces, Replaces::Unproven);
}

#[tokio::test]
async fn nothing_is_planned_without_a_branch_checked_out_or_a_remote_of_that_name() {
    let (repo, _home, _origin) = with_origin();
    let (runner, loc) = open(&repo).await;
    repo.git(["checkout", "--quiet", "--detach"]);

    assert_eq!(loc.force_plan(&runner, None, None).await.unwrap(), None);
    assert_eq!(
        loc.force_plan(&runner, Some("nowhere"), Some("main"))
            .await
            .unwrap(),
        None
    );
}

#[tokio::test]
async fn a_lease_that_names_something_other_than_an_object_is_refused() {
    let (repo, _home, origin) = pushed_feature();
    let pushed = at(&origin, "refs/heads/feature");
    amend(&repo, "b, as reviewed\n");
    let mut plan = plan(&repo).await;
    // A name, which git would resolve to wherever the remote-tracking ref is when it runs:
    // the bare lease again.
    plan.lease.expect = Some("origin/feature".to_owned());

    let refused = force(&repo, &plan).await.unwrap_err();

    assert!(matches!(refused, CoralError::Refused { .. }), "{refused:?}");
    assert_eq!(at(&origin, "refs/heads/feature"), pushed);
}

/// git names a gap only when asked for the entry just past it. With three entries left the
/// oldest pair is whole, and the gap the expiry left is between the two newest.
#[tokio::test]
async fn a_reflog_with_a_gap_between_its_newest_entries_is_not_trusted() {
    let (repo, _home, origin) = pushed_feature();
    let repo = repo.write("q.txt", "q\n").commit("q");
    repo.git(["push", "--quiet", "origin", "feature"]);
    let other = same_person_elsewhere(&origin);
    other.git(&["checkout", "--quiet", "feature"]);
    other.write("c.txt", "from the laptop\n");
    other.git(&["add", "c.txt"]);
    other.git(&["commit", "--quiet", "-m", "from the laptop"]);
    other.git(&["push", "--quiet", "origin", "feature"]);
    repo.git(["fetch", "--quiet", "origin"]);
    other.write("c.txt", "from the laptop, amended\n");
    other.git(&["commit", "--quiet", "--all", "--amend", "--no-edit"]);
    other.git(&["push", "--quiet", "--force", "origin", "feature"]);
    repo.git(["fetch", "--quiet", "origin"]);
    repo.git(["reset", "--quiet", "--hard", "origin/feature"]);
    let repo = repo.write("u.txt", "u\n").commit("u");
    repo.git(["push", "--quiet", "origin", "feature"]);
    repo.git([
        "reflog",
        "expire",
        "--expire-unreachable=now",
        "--expire=never",
        "refs/remotes/origin/feature",
    ]);
    let left = repo.git([
        "reflog",
        "show",
        "--format=%gs",
        "refs/remotes/origin/feature",
    ]);
    assert_eq!(left.lines().count(), 3, "{left}");
    repo.git(["rebase", "--quiet", "--onto", "HEAD~2", "HEAD~1", "feature"]);
    amend(&repo, "b, as reviewed\n");

    assert_eq!(plan(&repo).await.replaces, Replaces::Unproven);
}

/// `log.showSignature` puts a line about each commit's signature into a `--format` log, which
/// no email matches.
#[tokio::test]
async fn an_amend_of_signed_commits_is_judged_with_signatures_shown() {
    let keys = tempfile::tempdir().unwrap();
    let key = keys.path().join("key");
    let made = std::process::Command::new("ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", "", "-C", "test", "-f"])
        .arg(&key)
        .status()
        .unwrap();
    assert!(made.success());
    let (repo, _home, _origin) = with_origin();
    repo.git(["config", "gpg.format", "ssh"]);
    repo.git(["config", "gpg.ssh.program", "ssh-keygen"]);
    repo.git(["config", "user.signingkey", key.to_str().unwrap()]);
    repo.git(["config", "commit.gpgSign", "true"]);
    repo.git(["checkout", "--quiet", "-b", "feature"]);
    let repo = repo.write("b.txt", "b\n").commit("b");
    repo.git(["push", "--quiet", "--set-upstream", "origin", "feature"]);
    amend(&repo, "b, as reviewed\n");
    repo.git(["config", "log.showSignature", "true"]);

    assert_eq!(plan(&repo).await.replaces, Replaces::OwnOnly { commits: 1 });
}

/// `remote.pushDefault` sends the branch to a fork whose fetch writes under `origin/`, so
/// `@{push}` names `origin/feature` though git's push goes to the fork.
#[tokio::test]
async fn a_branch_git_pushes_to_another_remote_is_not_planned() {
    let (repo, home, _origin) = pushed_feature();
    let fork = home.path().join("fork.git");
    repo.git(["init", "--quiet", "--bare", fork.to_str().unwrap()]);
    repo.git(["remote", "add", "fork", fork.to_str().unwrap()]);
    repo.git([
        "config",
        "remote.fork.fetch",
        "+refs/heads/*:refs/remotes/origin/*",
    ]);
    repo.git(["config", "remote.pushDefault", "fork"]);
    amend(&repo, "b, as reviewed\n");
    assert_eq!(
        repo.git(["rev-parse", "--symbolic-full-name", "feature@{push}"]),
        "refs/remotes/origin/feature"
    );
    let (runner, loc) = open(&repo).await;

    assert_eq!(loc.force_plan(&runner, None, None).await.unwrap(), None);
}

#[tokio::test]
async fn a_branch_only_ahead_of_the_remote_replaces_nothing() {
    let (repo, _home, _origin) = pushed_feature();
    let repo = repo.write("c.txt", "c\n").commit("c");

    assert_eq!(plan(&repo).await.replaces, Replaces::Nothing);
}

/// The source is sent as `<id>^{commit}`, which is no name anybody reading the result knows.
#[tokio::test]
async fn a_forced_push_reports_the_branch_it_sent() {
    let (repo, _home, _origin) = pushed_feature();
    amend(&repo, "b, as reviewed\n");
    let plan = plan(&repo).await;

    let results = force(&repo, &plan).await.unwrap();

    assert_eq!(results.len(), 1, "{results:?}");
    assert_eq!(results[0].local, "refs/heads/feature");
}

/// git will not push one ref to a mirror, and its own words for that are a fatal error.
#[tokio::test]
async fn a_mirror_is_not_forced_one_branch() {
    let (repo, _home, origin) = pushed_feature();
    let pushed = at(&origin, "refs/heads/feature");
    amend(&repo, "b, as reviewed\n");
    let plan = plan(&repo).await;
    repo.git(["config", "remote.origin.mirror", "true"]);

    let refused = force(&repo, &plan).await.unwrap_err();

    assert!(matches!(refused, CoralError::Refused { .. }), "{refused:?}");
    assert_eq!(at(&origin, "refs/heads/feature"), pushed);
}

/// Where the remote pushes is read again as the force runs: a push URL added in a terminal
/// while the question was open took the force to a fork the plan had read nothing of.
#[tokio::test]
async fn a_push_url_added_since_the_plan_refuses_the_force() {
    let (repo, home, origin) = pushed_feature();
    let fork = home.path().join("fork.git");
    repo.git([
        "clone",
        "--quiet",
        "--bare",
        origin.to_str().unwrap(),
        fork.to_str().unwrap(),
    ]);
    let pushed = at(&origin, "refs/heads/feature");
    amend(&repo, "b, as reviewed\n");
    let plan = plan(&repo).await;
    for url in [&fork, &origin] {
        repo.git([
            "config",
            "--add",
            "remote.origin.pushurl",
            url.to_str().unwrap(),
        ]);
    }

    let refused = force(&repo, &plan).await.unwrap_err();

    assert!(matches!(refused, CoralError::Refused { .. }), "{refused:?}");
    assert_eq!(at(&fork, "refs/heads/feature"), pushed);
    assert_eq!(at(&origin, "refs/heads/feature"), pushed);
}

/// A personal namespace: git pushes `feature` to `alice/feature` and fetches `alice/*` back as
/// `origin/*`, so `feature@{push}` reads `origin/feature`, the tracking ref of the plan's own
/// name. The force went to the shared `feature`, which nobody asked to move.
#[tokio::test]
async fn a_branch_pushed_into_a_namespace_fetched_back_under_its_own_name_is_not_planned() {
    let (repo, _home, _origin) = pushed_feature();
    let (runner, loc) = open(&repo).await;
    repo.git([
        "config",
        "remote.origin.fetch",
        "+refs/heads/alice/*:refs/remotes/origin/*",
    ]);
    repo.git([
        "config",
        "remote.origin.push",
        "refs/heads/*:refs/heads/alice/*",
    ]);
    let push = repo.git(["rev-parse", "--symbolic-full-name", "feature@{push}"]);
    assert_eq!(push.trim(), "refs/remotes/origin/feature");

    assert_eq!(loc.force_plan(&runner, None, None).await.unwrap(), None);
}

/// The same namespace reached through the upstream rather than a push mapping: `@{push}`
/// under `push.default=upstream` is the upstream's tracking ref, which the fetch files under
/// the branch's own name, and the force went to the shared branch of that name.
#[tokio::test]
async fn a_branch_following_its_namespace_under_push_default_upstream_is_not_planned() {
    let (repo, _home, _origin) = pushed_feature();
    let (runner, loc) = open(&repo).await;
    repo.git(["push", "--quiet", "origin", "feature:alice/feature"]);
    repo.git([
        "config",
        "remote.origin.fetch",
        "+refs/heads/alice/*:refs/remotes/origin/*",
    ]);
    repo.git(["fetch", "--quiet", "origin"]);
    repo.git(["config", "push.default", "upstream"]);
    repo.git(["config", "branch.feature.merge", "refs/heads/alice/feature"]);
    let push = repo.git(["rev-parse", "--symbolic-full-name", "feature@{push}"]);
    assert_eq!(push.trim(), "refs/remotes/origin/feature");

    assert_eq!(loc.force_plan(&runner, None, None).await.unwrap(), None);
    assert_eq!(
        loc.force_plan(&runner, Some("origin"), Some("feature"))
            .await
            .unwrap(),
        None,
        "its tracking ref is another branch's, and so would the lease be"
    );
}

/// A fetch pattern filing outside `refs/`: git's fetch drops what it gives as a funny refname,
/// while `@{upstream}` still reads it as a ref of that name. `revi*w` filed as `origin/featur*`
/// had `@{push}` read `origin/feature` for a branch following `review`, and the force went to
/// `feature` where git's own push goes to `review`.
#[tokio::test]
async fn a_fetch_pattern_filing_outside_refs_is_not_planned_on() {
    let (repo, _home, _origin) = pushed_feature();
    let (runner, loc) = open(&repo).await;
    repo.git(["push", "--quiet", "origin", "feature:review"]);
    repo.git(["config", "push.default", "upstream"]);
    repo.git(["config", "branch.feature.merge", "refs/heads/review"]);
    repo.git(["config", "--unset-all", "remote.origin.fetch"]);
    repo.git([
        "config",
        "--add",
        "remote.origin.fetch",
        "+refs/heads/revi*w:origin/featur*",
    ]);
    repo.git([
        "config",
        "--add",
        "remote.origin.fetch",
        "+refs/heads/*:refs/remotes/origin/*",
    ]);
    repo.git(["fetch", "--quiet", "origin"]);
    let push = repo.git(["rev-parse", "--symbolic-full-name", "feature@{push}"]);
    assert_eq!(push.trim(), "refs/remotes/origin/feature");

    assert_eq!(loc.force_plan(&runner, None, None).await.unwrap(), None);
}

/// A fetch refspec that is no pattern, filing outside `refs/`: git's fetch files `review` as
/// the branch `origin/feature`, while `@{upstream}` gives the name as written, which reads as
/// `refs/remotes/origin/feature` until such a branch is there. The force went to `feature`
/// where git's own push goes to `review`.
#[tokio::test]
async fn a_fetch_refspec_filing_a_branch_as_a_remote_one_is_not_planned_on() {
    let (repo, _home, _origin) = pushed_feature();
    let (runner, loc) = open(&repo).await;
    repo.git(["push", "--quiet", "origin", "feature:review"]);
    repo.git(["fetch", "--quiet", "origin"]);
    repo.git(["config", "push.default", "upstream"]);
    repo.git(["config", "branch.feature.merge", "refs/heads/review"]);
    repo.git(["config", "--unset-all", "remote.origin.fetch"]);
    repo.git([
        "config",
        "--add",
        "remote.origin.fetch",
        "+refs/heads/review:origin/feature",
    ]);
    repo.git([
        "config",
        "--add",
        "remote.origin.fetch",
        "+refs/heads/*:refs/remotes/origin/*",
    ]);
    let push = repo.git(["rev-parse", "--symbolic-full-name", "feature@{push}"]);
    assert_eq!(push.trim(), "refs/remotes/origin/feature");

    assert_eq!(loc.force_plan(&runner, None, None).await.unwrap(), None);
}

/// A remote that pushes somewhere other than it fetches from: its tracking ref is the fetch
/// URL's branch, and nothing here says what the push URL holds.
#[tokio::test]
async fn a_remote_pushing_to_another_url_is_not_planned() {
    let (repo, home, origin) = pushed_feature();
    let (runner, loc) = open(&repo).await;
    let fork = home.path().join("fork.git");
    repo.git([
        "clone",
        "--quiet",
        "--bare",
        origin.to_str().unwrap(),
        fork.to_str().unwrap(),
    ]);
    repo.git([
        "remote",
        "set-url",
        "--push",
        "origin",
        fork.to_str().unwrap(),
    ]);
    amend(&repo, "b2\n");

    assert_eq!(loc.force_plan(&runner, None, None).await.unwrap(), None);
    assert_eq!(
        loc.force_plan(&runner, Some("origin"), Some("feature"))
            .await
            .unwrap(),
        None
    );
}

/// One URL rewritten for pushing by `url.<base>.pushInsteadOf` is the same repository by the
/// user's own rule, as https to fetch and ssh to push are: compared as spelled, it read as a
/// fork, nothing was planned, and a refused push asked nothing at all.
#[tokio::test]
async fn a_remote_pushing_its_url_rewritten_for_pushing_is_planned() {
    let (repo, _home, origin) = pushed_feature();
    let (runner, loc) = open(&repo).await;
    let origin = origin.to_str().unwrap();
    repo.git(["remote", "set-url", "origin", &format!("file://{origin}")]);
    repo.git([
        "config",
        &format!("url.{origin}.pushInsteadOf"),
        &format!("file://{origin}"),
    ]);
    amend(&repo, "b2\n");

    assert!(
        loc.force_plan(&runner, Some("origin"), Some("feature"))
            .await
            .unwrap()
            .is_some()
    );
}

/// Two push URLs, the second the fetch URL: git pushes to both, and only the remote list's
/// last line was kept, which named the fetch URL, so a plan was made for the other as well.
#[tokio::test]
async fn a_remote_pushing_to_its_own_url_and_another_is_not_planned() {
    let (repo, home, origin) = pushed_feature();
    let (runner, loc) = open(&repo).await;
    let fork = home.path().join("fork.git");
    repo.git([
        "clone",
        "--quiet",
        "--bare",
        origin.to_str().unwrap(),
        fork.to_str().unwrap(),
    ]);
    repo.git([
        "remote",
        "set-url",
        "--add",
        "--push",
        "origin",
        fork.to_str().unwrap(),
    ]);
    repo.git([
        "remote",
        "set-url",
        "--add",
        "--push",
        "origin",
        origin.to_str().unwrap(),
    ]);
    amend(&repo, "b2\n");

    assert_eq!(loc.force_plan(&runner, None, None).await.unwrap(), None);
}

/// A fetch of one branch alone leaves the others' tracking refs where they were last put,
/// which neither a fetch nor a push moves again.
#[tokio::test]
async fn a_branch_the_fetch_does_not_file_is_not_planned() {
    let (repo, _home, _origin) = pushed_feature();
    let (runner, loc) = open(&repo).await;
    repo.git([
        "config",
        "remote.origin.fetch",
        "+refs/heads/main:refs/remotes/origin/main",
    ]);
    amend(&repo, "b2\n");

    assert_eq!(loc.force_plan(&runner, None, None).await.unwrap(), None);
    assert_eq!(
        loc.force_plan(&runner, Some("origin"), Some("feature"))
            .await
            .unwrap(),
        None
    );
}

/// Two refspecs filing into the same tracking ref leave it to whichever fetch ran last.
#[tokio::test]
async fn a_tracking_ref_another_refspec_also_fills_is_not_planned() {
    let (repo, _home, _origin) = pushed_feature();
    let (runner, loc) = open(&repo).await;
    repo.git([
        "config",
        "--add",
        "remote.origin.fetch",
        "+refs/heads/alice/*:refs/remotes/origin/*",
    ]);
    amend(&repo, "b2\n");

    assert_eq!(loc.force_plan(&runner, None, None).await.unwrap(), None);
}

/// A fetch that files the branch somewhere of its own, as a second refspec for one branch
/// does, still has the branch's own tracking ref: it is planned.
#[tokio::test]
async fn a_branch_fetched_under_its_own_name_beside_other_refspecs_is_planned() {
    let (repo, _home, _origin) = pushed_feature();
    repo.git([
        "config",
        "--add",
        "remote.origin.fetch",
        "+refs/heads/release:refs/remotes/origin/release-line",
    ]);
    amend(&repo, "b2\n");

    assert_eq!(plan(&repo).await.lease.branch, "feature");
}

/// The remote pointed somewhere else while the question was open, in each of git's ways: the
/// force went to that other repository, wherever the branch there stood as the plan read
/// origin's, and origin, the one asked about, stayed as it was.
#[tokio::test]
async fn a_remote_pointed_elsewhere_since_the_plan_refuses_the_force() {
    for how in ["set-url", "insteadOf", "pushInsteadOf", "again"] {
        let (repo, home, origin) = pushed_feature();
        let fork = home.path().join("fork.git");
        repo.git([
            "clone",
            "--quiet",
            "--bare",
            origin.to_str().unwrap(),
            fork.to_str().unwrap(),
        ]);
        let pushed = at(&origin, "refs/heads/feature");
        amend(&repo, "b, as reviewed\n");
        let plan = plan(&repo).await;
        let (fork_url, origin_url) = (fork.to_str().unwrap(), origin.to_str().unwrap());
        match how {
            "set-url" => repo.git(["remote", "set-url", "origin", fork_url]),
            "again" => {
                repo.git(["remote", "remove", "origin"]);
                repo.git(["remote", "add", "origin", fork_url]);
                repo.git(["fetch", "--quiet", "origin"])
            }
            rule => repo.git(["config", &format!("url.{fork_url}.{rule}"), origin_url]),
        };

        let refused = force(&repo, &plan).await.unwrap_err();

        assert!(
            matches!(refused, CoralError::Refused { .. }),
            "{how}: {refused:?}"
        );
        assert_eq!(at(&fork, "refs/heads/feature"), pushed, "{how}");
        assert_eq!(at(&origin, "refs/heads/feature"), pushed, "{how}");
    }
}

/// `push.default=upstream` pushes only to the remote the branch follows, and git's own push
/// refuses any other: with `remote.pushDefault` naming origin and the branch following a fork
/// whose fetch writes under `origin/`, `@{push}` still read `origin/feature`, and the plan
/// forced a push git would not have sent.
///
/// git reads a destination that is no pattern under `refs/` whatever its spelling, and the
/// fork filing as `remotes/origin/feature` was planned again.
#[tokio::test]
async fn a_branch_whose_push_git_refuses_under_push_default_upstream_is_not_planned() {
    for spec in [
        "+refs/heads/*:refs/remotes/origin/*",
        "+refs/heads/feature:remotes/origin/feature",
    ] {
        let (repo, home, origin) = pushed_feature();
        let fork = home.path().join("fork.git");
        repo.git([
            "clone",
            "--quiet",
            "--bare",
            origin.to_str().unwrap(),
            fork.to_str().unwrap(),
        ]);
        repo.git(["remote", "add", "fork", fork.to_str().unwrap()]);
        repo.git(["config", "remote.fork.fetch", spec]);
        repo.git(["config", "branch.feature.remote", "fork"]);
        repo.git(["config", "remote.pushDefault", "origin"]);
        repo.git(["config", "push.default", "upstream"]);
        amend(&repo, "b, as reviewed\n");
        let (runner, loc) = open(&repo).await;

        assert_eq!(
            loc.force_plan(&runner, None, None).await.unwrap(),
            None,
            "{spec}"
        );
    }
}

/// Another remote's fetch filing into origin's tracking refs leaves the lease reading
/// whichever fetch ran last, as a second refspec of origin's own does.
#[tokio::test]
async fn a_tracking_ref_another_remote_also_fills_is_not_planned() {
    let (repo, home, origin) = pushed_feature();
    let fork = home.path().join("fork.git");
    repo.git([
        "clone",
        "--quiet",
        "--bare",
        origin.to_str().unwrap(),
        fork.to_str().unwrap(),
    ]);
    repo.git(["remote", "add", "fork", fork.to_str().unwrap()]);
    repo.git([
        "config",
        "remote.fork.fetch",
        "+refs/heads/*:refs/remotes/origin/*",
    ]);
    amend(&repo, "b2\n");
    let (runner, loc) = open(&repo).await;

    assert_eq!(loc.force_plan(&runner, None, None).await.unwrap(), None);
}

/// With two `branch.feature.merge` values git's own push refuses, "multiple upstream
/// branches", while `@{push}` still names `origin/feature`: the plan forced a push git would
/// not have sent.
#[tokio::test]
async fn a_branch_with_two_upstreams_is_not_planned() {
    // An empty value is an upstream as git counts them: skipped, the plan forced a push git
    // refused.
    for second in ["refs/heads/main", ""] {
        let (repo, _home, _origin) = pushed_feature();
        repo.git(["config", "--add", "branch.feature.merge", second]);
        amend(&repo, "b, as reviewed\n");
        let (runner, loc) = open(&repo).await;

        assert_eq!(
            loc.force_plan(&runner, None, None).await.unwrap(),
            None,
            "{second:?}"
        );
    }
}

/// git also reads a remote from a file in `.git/remotes`, which the configuration does not
/// list: a fork defined there, filing into `origin/*`, went unseen beside origin.
#[tokio::test]
async fn a_remote_defined_in_a_file_of_its_own_is_not_overlooked() {
    let (repo, home, origin) = pushed_feature();
    let fork = home.path().join("fork.git");
    repo.git([
        "clone",
        "--quiet",
        "--bare",
        origin.to_str().unwrap(),
        fork.to_str().unwrap(),
    ]);
    let remotes = repo.path().join(".git/remotes");
    std::fs::create_dir_all(&remotes).unwrap();
    std::fs::write(
        remotes.join("fork"),
        format!(
            "URL: {}\nPull: +refs/heads/*:refs/remotes/origin/*\n",
            fork.display()
        ),
    )
    .unwrap();
    repo.git(["config", "branch.feature.remote", "fork"]);
    repo.git(["config", "remote.pushDefault", "origin"]);
    repo.git(["config", "push.default", "upstream"]);
    amend(&repo, "b, as reviewed\n");
    let (runner, loc) = open(&repo).await;

    assert_eq!(loc.force_plan(&runner, None, None).await.unwrap(), None);
}

/// A URL that is not UTF-8 and one spelled with its escapes read the same, so the remote
/// pointed from one to the other while the question was open took the force there.
// Not on macOS, whose file system refuses a name that is not UTF-8.
#[cfg(all(unix, not(target_os = "macos")))]
#[tokio::test]
async fn a_remote_pointed_at_a_path_spelled_like_its_escapes_refuses_the_force() {
    use std::os::unix::ffi::OsStrExt as _;
    let (repo, home, origin) = pushed_feature();
    let odd = home.path().join(std::ffi::OsStr::from_bytes(b"x\xff.git"));
    let spelled = home.path().join("x\\xff.git");
    for (to, from) in [(&odd, &origin), (&spelled, &origin)] {
        let mut clone = repo.command(["clone", "--quiet", "--bare"]);
        assert!(clone.arg(from).arg(to).status().unwrap().success());
    }
    let mut point = repo.command(["remote", "set-url", "origin"]);
    assert!(point.arg(&odd).status().unwrap().success());
    repo.git(["fetch", "--quiet", "origin"]);
    let pushed = at(&odd, "refs/heads/feature");
    amend(&repo, "b, as reviewed\n");
    let plan = plan(&repo).await;
    let mut point = repo.command(["remote", "set-url", "origin"]);
    assert!(point.arg(&spelled).status().unwrap().success());

    let refused = force(&repo, &plan).await.unwrap_err();

    assert!(matches!(refused, CoralError::Refused { .. }), "{refused:?}");
    assert_eq!(at(&spelled, "refs/heads/feature"), pushed);
}

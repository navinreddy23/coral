//! Remotes, driven against bare repositories on disk. No network is involved, but every code
//! path — refspecs, progress parsing, porcelain results — is the one used against a real host.

use std::sync::{Arc, Mutex};

use coral_core::error::CoralError;
use coral_core::process::GitRunner;
use coral_core::remote::{PullMode, PushFlag, PushOpts, parse_progress, parse_push};
use coral_core::repo::RepoLocation;
use coral_core::testutil::{Teammate, TestRepo, with_origin};

async fn open(repo: &TestRepo) -> (GitRunner, RepoLocation) {
    let runner = GitRunner::discover().await.unwrap();
    let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
    (runner, loc)
}

fn collector() -> (
    Arc<Mutex<Vec<coral_core::remote::Progress>>>,
    impl FnMut(coral_core::remote::Progress),
) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = {
        let seen = Arc::clone(&seen);
        move |p| {
            seen.lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(p);
        }
    };
    (seen, sink)
}

#[tokio::test]
async fn lists_adds_renames_and_removes_remotes() {
    let repo = TestRepo::new().write("f.txt", "1\n").commit("base");
    let (runner, loc) = open(&repo).await;

    let remotes = loc.remotes(&runner).await.unwrap();
    assert!(remotes.is_empty(), "{remotes:?}");

    loc.remote_add(&runner, "origin", "https://example.com/a.git")
        .await
        .unwrap();
    let remotes = loc.remotes(&runner).await.unwrap();
    assert_eq!(remotes.len(), 1, "one remote, not one per fetch/push line");
    assert_eq!(remotes[0].name, "origin");
    assert_eq!(remotes[0].fetch_url, "https://example.com/a.git");
    assert_eq!(remotes[0].push_urls, [remotes[0].fetch_url.clone()]);
    assert!(remotes[0].pushes_where_it_fetches);

    loc.remote_set_url(&runner, "origin", "https://example.com/b.git")
        .await
        .unwrap();
    assert_eq!(
        loc.remotes(&runner).await.unwrap()[0].fetch_url,
        "https://example.com/b.git"
    );

    loc.remote_rename(&runner, "origin", "upstream")
        .await
        .unwrap();
    assert_eq!(loc.remotes(&runner).await.unwrap()[0].name, "upstream");

    loc.remote_remove(&runner, "upstream").await.unwrap();
    let remotes = loc.remotes(&runner).await.unwrap();
    assert!(remotes.is_empty(), "{remotes:?}");
}

/// A separate push URL must not be reported as a second remote.
#[tokio::test]
async fn a_separate_push_url_is_reported_on_the_same_remote() {
    let repo = TestRepo::new().write("f.txt", "1\n").commit("base");
    let (runner, loc) = open(&repo).await;
    loc.remote_add(&runner, "origin", "https://example.com/read.git")
        .await
        .unwrap();
    repo.git([
        "remote",
        "set-url",
        "--push",
        "origin",
        "ssh://example.com/write.git",
    ]);

    let remotes = loc.remotes(&runner).await.unwrap();
    assert_eq!(remotes.len(), 1);
    assert_eq!(remotes[0].fetch_url, "https://example.com/read.git");
    assert_eq!(remotes[0].push_urls, ["ssh://example.com/write.git"]);
    assert!(!remotes[0].pushes_where_it_fetches);
}

/// git pushes to every push URL a remote has, in order; only the last was kept.
#[tokio::test]
async fn every_push_url_is_listed_in_the_order_git_pushes_to_them() {
    let repo = TestRepo::new().write("a.txt", "a\n").commit("first");
    let runner = GitRunner::discover().await.unwrap();
    let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
    repo.git(["remote", "add", "origin", "/srv/a.git"]);
    repo.git([
        "remote",
        "set-url",
        "--add",
        "--push",
        "origin",
        "/srv/b.git",
    ]);
    repo.git([
        "remote",
        "set-url",
        "--add",
        "--push",
        "origin",
        "/srv/a.git",
    ]);

    let remotes = loc.remotes(&runner).await.unwrap();

    assert_eq!(remotes[0].fetch_url, "/srv/a.git");
    assert_eq!(remotes[0].push_urls, ["/srv/b.git", "/srv/a.git"]);
    assert!(!remotes[0].pushes_where_it_fetches);
}

/// A partial clone's fetch line ends with its filter, `<url> (fetch) [blob:none]`, and the
/// filter was read as the line's kind: the remote fetched from `<url> (fetch)` and so read as
/// pushing somewhere it did not fetch from.
#[tokio::test]
async fn a_partial_clone_s_filter_is_not_part_of_its_url() {
    let repo = TestRepo::new().write("a.txt", "a\n").commit("first");
    let (runner, loc) = open(&repo).await;
    repo.git(["remote", "add", "origin", "/srv/a.git"]);
    repo.git(["config", "remote.origin.partialclonefilter", "blob:none"]);

    let remotes = loc.remotes(&runner).await.unwrap();

    assert_eq!(remotes.len(), 1);
    assert_eq!(remotes[0].fetch_url, "/srv/a.git");
    assert_eq!(remotes[0].push_urls, ["/srv/a.git"]);
    assert!(remotes[0].pushes_where_it_fetches);
}

/// git lists a remote with a push URL and no URL by its name alone, and the push URL was read
/// as where it fetched from: a push to a fork read as one to where the branch came from.
#[tokio::test]
async fn a_remote_with_only_a_push_url_fetches_from_nowhere() {
    let repo = TestRepo::new().write("a.txt", "a\n").commit("first");
    let (runner, loc) = open(&repo).await;
    repo.git(["config", "remote.origin.pushurl", "/srv/fork.git"]);
    repo.git([
        "config",
        "remote.origin.fetch",
        "+refs/heads/*:refs/remotes/origin/*",
    ]);

    let remotes = loc.remotes(&runner).await.unwrap();

    assert_eq!(remotes.len(), 1);
    assert_eq!(remotes[0].fetch_url, "");
    assert_eq!(remotes[0].push_urls, ["/srv/fork.git"]);
    assert!(!remotes[0].pushes_where_it_fetches);
}

/// `url.<base>.pushInsteadOf` rewrites the one URL for pushing, as https to fetch and ssh to
/// push the same repository: the user's own word that it is one place, where comparing the
/// two spellings read it as a fork and nothing was asked after a refused push.
#[tokio::test]
async fn a_remote_pushing_its_one_url_rewritten_pushes_where_it_fetches() {
    let repo = TestRepo::new().write("a.txt", "a\n").commit("first");
    let (runner, loc) = open(&repo).await;
    repo.git(["remote", "add", "origin", "https://example.com/a.git"]);
    repo.git([
        "config",
        "url.ssh://git@example.com/.pushInsteadOf",
        "https://example.com/",
    ]);

    let remotes = loc.remotes(&runner).await.unwrap();

    assert_eq!(remotes[0].push_urls, ["ssh://git@example.com/a.git"]);
    assert!(remotes[0].pushes_where_it_fetches);
}

/// Two URLs and no push URL: git fetches from the first and pushes to both.
#[tokio::test]
async fn a_remote_with_two_urls_pushes_beyond_where_it_fetches() {
    let repo = TestRepo::new().write("a.txt", "a\n").commit("first");
    let (runner, loc) = open(&repo).await;
    repo.git(["remote", "add", "origin", "/srv/a.git"]);
    repo.git(["config", "--add", "remote.origin.url", "/srv/b.git"]);

    let remotes = loc.remotes(&runner).await.unwrap();

    assert!(!remotes[0].pushes_where_it_fetches);
}

/// `git remote -v` prints a URL holding a newline across two lines, and the push URL dropped
/// out of the list: a remote pushing to its own URL and a fork read as pushing nowhere else.
/// git 2.46 reads an empty `remote.<name>.url` as clearing the list, and earlier gits as a URL
/// of nothing; with a `.git/remotes` file beside it git fetches from that file's first URL and
/// pushes to every one. Neither is one URL pushed to as it is fetched from.
#[tokio::test]
async fn a_remote_whose_url_is_emptied_does_not_push_where_it_fetches() {
    let (repo, _home, _origin) = with_origin();
    repo.git(["config", "remote.origin.url", ""]);
    let (runner, loc) = open(&repo).await;

    let remotes = loc.remotes(&runner).await.unwrap();

    let origin = remotes.iter().find(|r| r.name == "origin").expect("listed");
    assert!(!origin.pushes_where_it_fetches, "{origin:?}");
}

#[tokio::test]
async fn a_push_url_holding_a_newline_is_never_taken_for_the_fetch_url() {
    let repo = TestRepo::new().write("a.txt", "a\n").commit("first");
    let (runner, loc) = open(&repo).await;
    repo.git(["remote", "add", "origin", "/srv/a.git"]);
    repo.git(["config", "--add", "remote.origin.pushurl", "/srv/a.git"]);
    repo.git(["config", "--add", "remote.origin.pushurl", "/srv/fork\n"]);

    let remotes = loc.remotes(&runner).await.unwrap();

    assert!(!remotes[0].pushes_where_it_fetches);
}

/// URLs that differ only in bytes that are not UTF-8 read as one URL once decoded lossily.
#[cfg(unix)]
#[tokio::test]
async fn urls_that_differ_only_in_bytes_that_are_not_text_stay_apart() {
    use std::os::unix::ffi::OsStrExt;
    let repo = TestRepo::new().write("a.txt", "a\n").commit("first");
    let (runner, loc) = open(&repo).await;
    let named = |bytes: &[u8]| std::ffi::OsStr::from_bytes(bytes).to_owned();
    repo.git([
        named(b"config"),
        named(b"remote.origin.url"),
        named(b"/srv/r\xfe.git"),
    ]);
    repo.git([
        named(b"config"),
        named(b"remote.origin.pushurl"),
        named(b"/srv/r\xff.git"),
    ]);

    let remotes = loc.remotes(&runner).await.unwrap();

    assert_ne!(remotes[0].push_urls, [remotes[0].fetch_url.clone()]);
    assert!(!remotes[0].pushes_where_it_fetches);
}

/// A URL that is not UTF-8 is shown escaped, `\xff`, which is also how a URL holding a
/// backslash, an x and two f's is written: the two are compared as the bytes they are.
#[cfg(unix)]
#[tokio::test]
async fn a_url_shown_escaped_is_not_the_url_spelled_that_way() {
    use std::os::unix::ffi::OsStrExt;
    let repo = TestRepo::new().write("a.txt", "a\n").commit("first");
    let (runner, loc) = open(&repo).await;
    let named = |bytes: &[u8]| std::ffi::OsStr::from_bytes(bytes).to_owned();
    repo.git([
        named(b"config"),
        named(b"remote.origin.url"),
        named(b"/srv/r\xff.git"),
    ]);
    repo.git([
        named(b"config"),
        named(b"remote.origin.pushurl"),
        named(br"/srv/r\xff.git"),
    ]);

    let remotes = loc.remotes(&runner).await.unwrap();

    assert!(!remotes[0].pushes_where_it_fetches);
}

#[tokio::test]
async fn pushes_a_new_branch_and_reports_it() {
    let (repo, _home, origin) = with_origin();
    let (runner, loc) = open(&repo).await;
    loc.branch_create(&runner, "feature", None, true)
        .await
        .unwrap();
    let repo = repo.write("f.txt", "feature work\n").commit("feature");

    let (seen, sink) = collector();
    let results = loc
        .push(
            &runner,
            &PushOpts {
                remote: Some("origin".into()),
                refspec: Some("feature".into()),
                set_upstream: true,
                ..PushOpts::default()
            },
            sink,
        )
        .await
        .unwrap();

    assert_eq!(results.len(), 1);
    assert_eq!(results[0].flag, PushFlag::New);
    assert_eq!(results[0].remote, "refs/heads/feature");
    assert!(!results[0].flag.is_failure());

    // The branch really is on the other side.
    let listed = repo.git([
        "--git-dir",
        origin.to_str().unwrap(),
        "branch",
        "--list",
        "feature",
    ]);
    assert!(listed.contains("feature"));
    // Progress may be empty for a tiny push, but must never contain a malformed entry.
    assert!(seen.lock().unwrap().iter().all(|p| p.total > 0));
}

/// The window names a branch at both ends. Named at one, git picks the other: under
/// `push.default=upstream` a branch following `origin/main` fast-forwarded main, and a
/// `remote.origin.push` with a `+` forced the branch onto a name of its own, with no lease.
#[tokio::test]
async fn a_branch_named_at_both_ends_goes_there_whatever_the_mappings_say() {
    for (key, value) in [
        ("push.default", "upstream"),
        ("remote.origin.push", "+refs/heads/*:refs/heads/alice/*"),
    ] {
        let (repo, _home, origin) = with_origin();
        let (runner, loc) = open(&repo).await;
        repo.git(["checkout", "--quiet", "-b", "feature", "origin/main"]);
        let repo = repo.write("f.txt", "feature work\n").commit("feature");
        repo.git(["config", key, value]);
        let remote = |rev: &str| {
            repo.git([
                "--git-dir",
                origin.to_str().unwrap(),
                "for-each-ref",
                "--format=%(objectname)",
                rev,
            ])
        };
        let main = remote("refs/heads/main");

        loc.push(
            &runner,
            &PushOpts {
                remote: Some("origin".into()),
                refspec: Some("refs/heads/feature:refs/heads/feature".into()),
                set_upstream: true,
                ..PushOpts::default()
            },
            |_| {},
        )
        .await
        .unwrap();

        assert_eq!(
            remote("refs/heads/feature"),
            repo.git(["rev-parse", "feature"]),
            "{key}"
        );
        assert_eq!(remote("refs/heads/main"), main, "{key}: main moved");
        assert_eq!(remote("refs/heads/alice"), "", "{key}: pushed under alice/");
    }
}

#[tokio::test]
async fn an_up_to_date_push_is_reported_rather_than_failing() {
    let (repo, _home, _origin) = with_origin();
    let (runner, loc) = open(&repo).await;

    let (_, sink) = collector();
    let results = loc
        .push(
            &runner,
            &PushOpts {
                remote: Some("origin".into()),
                refspec: Some("main".into()),
                ..PushOpts::default()
            },
            sink,
        )
        .await
        .unwrap();

    assert_eq!(results[0].flag, PushFlag::UpToDate);
}

/// Forcing a tag that has moved, which a bare lease can never do.
///
/// `--force-with-lease` with no value is compared against the remote-tracking ref, and git
/// keeps none for a tag. Every forced tag push came back "stale info", so a tag that had been
/// moved could not be published from the window at all.
#[tokio::test]
async fn a_moved_tag_can_be_forced_onto_the_remote() {
    let (repo, _home, origin) = with_origin();
    let (runner, loc) = open(&repo).await;
    repo.git(["tag", "v1.0"]);
    let (_, sink) = collector();
    loc.push(
        &runner,
        &PushOpts {
            remote: Some("origin".into()),
            refspec: Some("refs/tags/v1.0".into()),
            ..PushOpts::default()
        },
        sink,
    )
    .await
    .unwrap();

    let repo = repo.write("f.txt", "more\n").commit("second");
    repo.git(["tag", "-f", "v1.0"]);

    let (_, sink) = collector();
    let results = loc
        .push(
            &runner,
            &PushOpts {
                remote: Some("origin".into()),
                refspec: Some("refs/tags/v1.0".into()),
                force_with_lease: true,
                ..PushOpts::default()
            },
            sink,
        )
        .await
        .unwrap();

    assert!(
        !results[0].flag.is_failure(),
        "the forced tag was refused: {results:?}"
    );
    let there = repo.git([
        "--git-dir",
        origin.to_str().unwrap(),
        "rev-parse",
        "refs/tags/v1.0",
    ]);
    let here = repo.git(["rev-parse", "refs/tags/v1.0"]);
    assert_eq!(there.trim(), here.trim(), "the remote took the new one");
}

/// The lease still has to refuse when the tag is not where it was read.
#[tokio::test]
async fn a_lease_naming_the_wrong_value_still_refuses_a_tag() {
    let (repo, _home, _origin) = with_origin();
    let (runner, loc) = open(&repo).await;
    repo.git(["tag", "v1.0"]);
    let (_, sink) = collector();
    loc.push(
        &runner,
        &PushOpts {
            remote: Some("origin".into()),
            refspec: Some("refs/tags/v1.0".into()),
            ..PushOpts::default()
        },
        sink,
    )
    .await
    .unwrap();

    let repo = repo.write("f.txt", "mine\n").commit("mine");
    repo.git(["tag", "-f", "v1.0"]);

    // What the remote holds is not this, so the lease has nothing to stand on and the push
    // must be refused. Naming an expectation is not the same as forcing blindly.
    let stale = format!("--force-with-lease=refs/tags/v1.0:{}", "0".repeat(40));
    let done = repo
        .command(["push", stale.as_str(), "origin", "refs/tags/v1.0"])
        .output()
        .expect("spawn git");
    assert!(
        !done.status.success(),
        "a lease naming the wrong value has to be refused"
    );
}

/// A rejected ref is an outcome the user acts on, not a crash.
#[tokio::test]
async fn a_non_fast_forward_push_reports_the_rejection() {
    let (repo, _home, origin) = with_origin();
    let (runner, loc) = open(&repo).await;

    // Someone else moves the remote branch on.
    let other = Teammate::of(&origin);
    other.write("f.txt", "theirs\n");
    other.git(&["commit", "--quiet", "-am", "their work"]);
    other.git(&["push", "--quiet", "origin", "main"]);

    // We commit on top of the old tip and try to push.
    let repo = repo.write("f.txt", "ours\n").commit("our work");
    let (_, sink) = collector();
    let results = loc
        .push(
            &runner,
            &PushOpts {
                remote: Some("origin".into()),
                refspec: Some("main".into()),
                ..PushOpts::default()
            },
            sink,
        )
        .await
        .unwrap();

    assert!(
        results.iter().any(|r| r.flag == PushFlag::Rejected),
        "{results:?}"
    );
    let _ = repo;
}

/// The whole loop a rejected push puts someone through, end to end.
///
/// Push refused, pull with a rebase that stops on the conflict, resolve it, continue, push
/// again. Every part of this has a test of its own; what this one is about is that they fit
/// together, because in the window they are four buttons pressed in a row.
#[tokio::test]
async fn a_rejected_push_is_settled_by_rebasing_and_pushing_again() {
    let (repo, _home, origin) = with_origin();
    let (runner, loc) = open(&repo).await;

    let other = Teammate::of(&origin);
    other.write("f.txt", "theirs\n");
    other.git(&["commit", "--quiet", "-am", "their work"]);
    other.git(&["push", "--quiet", "origin", "main"]);

    let repo = repo.write("f.txt", "ours\n").commit("our work");
    let opts = || PushOpts {
        remote: Some("origin".into()),
        refspec: Some("main".into()),
        ..PushOpts::default()
    };

    let (_, sink) = collector();
    let refused = loc.push(&runner, &opts(), sink).await.unwrap();
    assert!(refused.iter().any(|r| r.flag == PushFlag::Rejected));

    // Pulling with a rebase replays our commit onto theirs, and the same line stops it.
    let stopped = loc
        .pull(&runner, Some("origin"), PullMode::Rebase, false, |_| {})
        .await
        .unwrap();
    assert!(!stopped.completed, "it stopped on the conflict");
    assert_eq!(stopped.conflicts, vec!["f.txt"]);

    loc.resolve(
        &runner,
        "f.txt",
        &coral_core::conflict::Resolution::Content("theirs\nours\n".into()),
    )
    .await
    .unwrap();
    let done = loc
        .op(&runner, coral_core::ops::OpAction::Continue)
        .await
        .unwrap();
    assert!(done.completed);

    let (_, sink) = collector();
    let accepted = loc.push(&runner, &opts(), sink).await.unwrap();
    assert!(
        accepted.iter().all(|r| r.flag != PushFlag::Rejected),
        "{accepted:?}"
    );
    assert_eq!(
        repo.git(["rev-parse", "HEAD"]),
        repo.git(["rev-parse", "origin/main"]),
        "and the remote is where we are"
    );
}

/// A tag reaches the remote only when it is pushed: `git push` alone sends none.
#[tokio::test]
async fn pushes_one_tag_by_name() {
    let (repo, _home, origin) = with_origin();
    let (runner, loc) = open(&repo).await;
    repo.git([
        "tag",
        "--annotate",
        "v1.0",
        "--message",
        "the first release",
    ]);

    let (_, sink) = collector();
    let results = loc
        .push(
            &runner,
            &PushOpts {
                remote: Some("origin".into()),
                refspec: Some("refs/tags/v1.0".into()),
                ..PushOpts::default()
            },
            sink,
        )
        .await
        .unwrap();

    assert!(results.iter().all(|r| !r.flag.is_failure()), "{results:?}");
    let there = std::process::Command::new("git")
        .args(["ls-remote", "--tags", origin.to_str().unwrap()])
        .output()
        .unwrap();
    let listed = String::from_utf8_lossy(&there.stdout).into_owned();
    assert!(listed.contains("refs/tags/v1.0"), "{listed}");
}

/// The other half of it: every tag at once, which is what the toolbar offers.
#[tokio::test]
async fn pushes_every_tag_at_once() {
    let (repo, _home, origin) = with_origin();
    let (runner, loc) = open(&repo).await;
    repo.git(["tag", "v1.0"]);
    repo.git(["tag", "v1.1"]);

    let (_, sink) = collector();
    loc.push(
        &runner,
        &PushOpts {
            remote: Some("origin".into()),
            tags: true,
            ..PushOpts::default()
        },
        sink,
    )
    .await
    .unwrap();

    let there = std::process::Command::new("git")
        .args(["ls-remote", "--tags", origin.to_str().unwrap()])
        .output()
        .unwrap();
    let listed = String::from_utf8_lossy(&there.stdout).into_owned();
    assert!(listed.contains("refs/tags/v1.0"), "{listed}");
    assert!(listed.contains("refs/tags/v1.1"), "{listed}");
}

#[tokio::test]
async fn fetch_brings_down_new_commits_and_reports_progress() {
    let (repo, _home, origin) = with_origin();
    let (runner, loc) = open(&repo).await;

    // Enough objects that git bothers to report progress.
    let other = Teammate::of(&origin);
    for i in 0..40 {
        other.write(&format!("n{i}.txt"), &format!("{i}\n"));
        other.git(&["add", "--all"]);
        other.git(&["commit", "--quiet", "-m", &format!("commit {i}")]);
    }
    other.git(&["push", "--quiet", "origin", "main"]);

    let before = repo.git(["rev-parse", "origin/main"]);
    let (seen, sink) = collector();
    loc.fetch(&runner, Some("origin"), true, sink)
        .await
        .unwrap();
    let after = repo.git(["rev-parse", "origin/main"]);

    assert_ne!(before, after, "the tracking branch moved");
    let progress = seen.lock().unwrap().clone();
    assert!(
        !progress.is_empty(),
        "a 40-commit fetch should report progress"
    );
    assert!(
        progress
            .iter()
            .all(|p| p.current <= p.total && p.percent <= 100)
    );
    assert!(progress.iter().any(|p| p.done), "a phase should finish");
}

#[tokio::test]
async fn fetch_all_and_prune_drop_a_deleted_branch() {
    let (repo, _home, origin) = with_origin();
    let (runner, loc) = open(&repo).await;

    loc.branch_create(&runner, "temp", None, false)
        .await
        .unwrap();
    loc.push(
        &runner,
        &PushOpts {
            remote: Some("origin".into()),
            refspec: Some("temp".into()),
            ..PushOpts::default()
        },
        |_| {},
    )
    .await
    .unwrap();
    loc.fetch(&runner, Some("origin"), false, |_| {})
        .await
        .unwrap();
    assert!(repo.git(["branch", "-r"]).contains("origin/temp"));

    // Delete it on the other side, then prune.
    repo.git([
        "--git-dir",
        origin.to_str().unwrap(),
        "branch",
        "-D",
        "temp",
    ]);
    loc.fetch(&runner, None, true, |_| {}).await.unwrap();
    assert!(
        !repo.git(["branch", "-r"]).contains("origin/temp"),
        "prune removed it"
    );
}

/// git's pull hands the remote it is given on to fetch with no `--end-of-options` of its own,
/// so one spelled like an option reached fetch as one even behind ours, and
/// `--upload-pack=<command>` ran the command.
#[cfg(unix)]
#[tokio::test]
async fn a_remote_to_pull_spelled_like_an_option_is_refused() {
    let (repo, _home, _origin) = with_origin();
    let mark = repo.path().join("mark");
    let (runner, loc) = open(&repo).await;

    let remote = format!("--upload-pack=touch {};", mark.display());
    let pulled = loc
        .pull(&runner, Some(&remote), PullMode::FfOnly, false, |_| {})
        .await;
    assert!(
        matches!(pulled, Err(CoralError::Refused { .. })),
        "{pulled:?}"
    );
    assert!(!mark.exists());
}

/// A teammate's change to a file with uncommitted work in it stops a pull dead; stashing
/// around it is what lets the pull through with the work kept.
#[tokio::test]
async fn a_pull_stashes_around_uncommitted_work_when_asked() {
    let (repo, _home, origin) = with_origin();
    let repo = repo.write("f.txt", "1\n2\n3\n4\n5\n").commit("lines");
    repo.git(["push", "--quiet", "origin", "main"]);
    let (runner, loc) = open(&repo).await;

    let other = Teammate::of(&origin);
    other.write("f.txt", "ONE\n2\n3\n4\n5\n");
    other.git(&["commit", "--quiet", "-am", "their line"]);
    other.git(&["push", "--quiet", "origin", "main"]);
    std::fs::write(repo.path().join("f.txt"), "1\n2\n3\n4\nFIVE\n").unwrap();

    assert!(
        loc.pull(&runner, Some("origin"), PullMode::FfOnly, false, |_| {})
            .await
            .is_err(),
        "git will not overwrite the uncommitted line"
    );
    let out = loc
        .pull(&runner, Some("origin"), PullMode::FfOnly, true, |_| {})
        .await
        .unwrap();
    assert!(out.completed);
    assert_eq!(
        std::fs::read_to_string(repo.path().join("f.txt")).unwrap(),
        "ONE\n2\n3\n4\nFIVE\n"
    );
    assert_eq!(
        repo.git(["stash", "list"]),
        "",
        "and nothing is left in the stash"
    );
}

/// The toolbar's push of a new branch names it for `--set-upstream`, and named short, a branch
/// with a tag's name was refused as matching more than one.
#[tokio::test]
async fn a_new_branch_with_a_tag_s_name_is_pushed_and_followed() {
    let (repo, _home, _origin) = with_origin();
    repo.git(["tag", "v1.0"]);
    repo.git(["checkout", "-q", "-b", "v1.0"]);
    let repo = repo
        .write("f.txt", "on the branch\n")
        .commit("on the branch");
    let (runner, loc) = open(&repo).await;

    loc.push(
        &runner,
        &PushOpts {
            set_upstream: true,
            ..PushOpts::default()
        },
        |_| {},
    )
    .await
    .unwrap();

    assert_eq!(
        repo.git(["rev-parse", "--abbrev-ref", "v1.0@{upstream}"]),
        "origin/v1.0"
    );
    assert_eq!(
        repo.git(["ls-remote", "origin", "refs/heads/v1.0"])
            .split('\t')
            .next(),
        Some(repo.git(["rev-parse", "refs/heads/v1.0"]).as_str())
    );
}

/// A pull from a named remote takes the remote's branch, not a tag of the same name: git
/// reads a short name as a tag first, and `v1.0` came down at the release tag's commit while
/// the teammate's commit on the branch that refused the push stayed up there.
#[tokio::test]
async fn a_pull_from_a_named_remote_takes_the_branch_not_a_tag_of_its_name() {
    let (repo, _home, origin) = with_origin();
    repo.git(["checkout", "-q", "-b", "v1.0"]);
    repo.git([
        "push",
        "-q",
        "-u",
        "origin",
        "refs/heads/v1.0:refs/heads/v1.0",
    ]);
    let other = Teammate::of(&origin);
    other.write("release.txt", "release\n");
    other.git(&["add", "--all"]);
    other.git(&["commit", "--quiet", "-m", "release work"]);
    other.git(&["tag", "v1.0"]);
    other.git(&["push", "--quiet", "origin", "main", "refs/tags/v1.0"]);
    other.git(&[
        "checkout",
        "--quiet",
        "-b",
        "on-branch",
        "refs/remotes/origin/v1.0",
    ]);
    other.write("bob.txt", "bob\n");
    other.git(&["add", "--all"]);
    other.git(&["commit", "--quiet", "-m", "bob on v1.0"]);
    other.git(&["push", "--quiet", "origin", "on-branch:refs/heads/v1.0"]);
    let (runner, loc) = open(&repo).await;

    loc.pull(&runner, Some("origin"), PullMode::FfOnly, false, |_| {})
        .await
        .unwrap();

    assert_eq!(repo.git(["log", "-1", "--format=%s"]), "bob on v1.0");
    assert!(
        !repo.path().join("release.txt").exists(),
        "nothing of the tag's"
    );
}

#[tokio::test]
async fn pull_fast_forwards_and_refuses_to_diverge() {
    let (repo, _home, origin) = with_origin();
    let (runner, loc) = open(&repo).await;

    let other = Teammate::of(&origin);
    other.write("new.txt", "theirs\n");
    other.git(&["add", "--all"]);
    other.git(&["commit", "--quiet", "-m", "their work"]);
    other.git(&["push", "--quiet", "origin", "main"]);

    let outcome = loc
        .pull(&runner, Some("origin"), PullMode::FfOnly, false, |_| {})
        .await
        .unwrap();
    assert!(outcome.completed);
    assert!(
        repo.path().join("new.txt").exists(),
        "the pull brought the file down"
    );

    // Now diverge and try again: fast-forward must refuse.
    let repo = repo.write("f.txt", "ours\n").commit("our work");
    other.write("another.txt", "more\n");
    other.git(&["add", "--all"]);
    other.git(&["commit", "--quiet", "-m", "more of theirs"]);
    other.git(&["push", "--quiet", "origin", "main"]);

    assert!(
        loc.pull(&runner, Some("origin"), PullMode::FfOnly, false, |_| {})
            .await
            .is_err()
    );
    // Rebasing does integrate them.
    let rebased = loc
        .pull(&runner, Some("origin"), PullMode::Rebase, false, |_| {})
        .await
        .unwrap();
    assert!(rebased.completed);
    assert!(repo.path().join("another.txt").exists());
}

#[test]
fn parses_progress_lines_git_actually_emits() {
    let p = parse_progress(b"Counting objects:  11% (1/9)").unwrap();
    assert_eq!(p.phase, "Counting objects");
    assert_eq!((p.current, p.total, p.percent), (1, 9, 11));
    assert!(!p.remote && !p.done);

    let p =
        parse_progress(b"Writing objects: 100% (9/9), 585 bytes | 585.00 KiB/s, done.").unwrap();
    assert_eq!(p.phase, "Writing objects");
    assert_eq!((p.current, p.total, p.percent), (9, 9, 100));
    assert!(p.done, "the trailing done. marks the end of a phase");

    // Server-side phases arrive prefixed and padded.
    let p = parse_progress(b"remote: Compressing objects: 100% (2/2), done.        ").unwrap();
    assert!(p.remote);
    assert_eq!(p.phase, "Compressing objects");
}

#[test]
fn ignores_stderr_that_is_not_progress() {
    assert!(parse_progress(b"Delta compression using up to 16 threads").is_none());
    assert!(parse_progress(b"To github.com:o/r.git").is_none());
    assert!(parse_progress(b"").is_none());
    assert!(parse_progress(b"error: failed to push some refs").is_none());
    assert!(parse_progress(b"Total 9 (delta 1), reused 0 (delta 0)").is_none());
}

#[test]
fn parses_every_push_flag() {
    // Built line by line: a string literal's line-continuation escape strips leading
    // whitespace, and a leading space *is* the flag for a plain fast-forward.
    let out = [
        "To ../origin.git",
        "*\trefs/heads/new:refs/heads/new\t[new branch]",
        " \trefs/heads/ff:refs/heads/ff\t",
        "+\trefs/heads/forced:refs/heads/forced\t(forced update)",
        "-\t:refs/heads/gone\t[deleted]",
        "=\trefs/heads/same:refs/heads/same\t[up to date]",
        "!\trefs/heads/no:refs/heads/no\t[rejected] (non-fast-forward)",
        "Done",
    ]
    .join("\n");
    let out = out.as_bytes();

    let results = parse_push(out);

    let flags: Vec<_> = results.iter().map(|r| r.flag).collect();
    assert_eq!(
        flags,
        vec![
            PushFlag::New,
            PushFlag::Ok,
            PushFlag::Forced,
            PushFlag::Deleted,
            PushFlag::UpToDate,
            PushFlag::Rejected,
        ],
        "the To header and trailing Done are not results"
    );
    assert!(results[5].flag.is_failure());
    assert!(results[5].summary.contains("non-fast-forward"));
    assert_eq!(results[3].local, "", "a deletion has no local side");
}

/// The first push of a branch has to say where it goes.
///
/// `--set-upstream` on its own fails with "the current branch has no upstream branch", which is
/// exactly the case the flag is for: git needs the remote and the branch named as well.
#[test]
fn a_first_push_sets_its_own_upstream() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let upstream = TestRepo::new().write("a.txt", "1\n").commit("first");
        let bare = tempfile::tempdir().unwrap();
        upstream.git(["init", "--bare", "--quiet", &bare.path().to_string_lossy()]);

        let repo = TestRepo::new().write("a.txt", "1\n").commit("first");
        repo.git(["remote", "add", "origin", &bare.path().to_string_lossy()]);
        repo.git(["checkout", "--quiet", "-b", "topic"]);
        let repo = repo.write("b.txt", "2\n").commit("on the branch");

        let runner = GitRunner::discover().await.unwrap();
        let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();

        let results = loc
            .push(
                &runner,
                &PushOpts {
                    set_upstream: true,
                    ..PushOpts::default()
                },
                |_| {},
            )
            .await
            .unwrap();
        assert!(!results.is_empty(), "nothing was pushed");

        // The branch is on the remote, and tracking it.
        let refs = repo.git(["ls-remote", "--heads", "origin"]);
        assert!(refs.contains("refs/heads/topic"), "the branch is not there");
        assert_eq!(
            repo.git(["rev-parse", "--abbrev-ref", "topic@{upstream}"]),
            "origin/topic"
        );
    });
}

/// Pulling from a remote that is not the branch's upstream.
///
/// `git pull <remote>` works out which branch to integrate from the current branch's
/// upstream, so naming a second remote answered "there is no tracking information for the
/// current branch" and integrated nothing — while the fetch inside it had already succeeded,
/// which made the failure read as a network problem. That is every pull from a mirror, and
/// pulling from a named remote is the only reason to name one.
#[tokio::test]
async fn a_pull_from_a_remote_that_is_not_the_upstream_still_integrates() {
    let (repo, home, origin) = with_origin();
    let (runner, loc) = open(&repo).await;

    // A second remote holding the same history, and a commit that only it has.
    let mirror = home.path().join("mirror.git");
    repo.git(["init", "--quiet", "--bare", mirror.to_str().unwrap()]);
    repo.git([
        "--git-dir",
        mirror.to_str().unwrap(),
        "symbolic-ref",
        "HEAD",
        "refs/heads/main",
    ]);
    repo.git(["remote", "add", "mirror", mirror.to_str().unwrap()]);
    repo.git(["push", "--quiet", "mirror", "main"]);

    let other = Teammate::of(&mirror);
    other.write("f.txt", "from the mirror\n");
    other.git(&["commit", "--quiet", "-am", "the mirror's own commit"]);
    other.git(&["push", "--quiet", "origin", "main"]);

    // The branch still tracks origin, which has not moved.
    let out = loc
        .pull(&runner, Some("mirror"), PullMode::FfOnly, false, |_| {})
        .await
        .expect("a pull from a named remote is not an error");
    assert!(out.completed, "it should have fast-forwarded");

    assert_eq!(
        std::fs::read_to_string(repo.path().join("f.txt")).expect("read"),
        "from the mirror\n",
        "the mirror's commit is the one that landed"
    );
    let _ = origin;
}

/// Seeding an empty repository from a remote by name.
///
/// A branch with no commit on it has no upstream by definition, so this is the case the
/// naming exists for and the one most likely to be someone's first minute with a repository.
#[tokio::test]
async fn a_pull_into_an_unborn_branch_names_it_too() {
    let (source, home, origin) = with_origin();
    let _ = source;

    // A fresh repository with nothing in it, pointed at the same bare one.
    let empty = TestRepo::new();
    empty.git(["remote", "add", "origin", origin.to_str().unwrap()]);
    let (runner, loc) = open(&empty).await;

    let out = loc
        .pull(&runner, Some("origin"), PullMode::FfOnly, false, |_| {})
        .await
        .expect("a pull that seeds a repository is not an error");
    assert!(out.completed, "it should have taken the remote's history");
    assert!(
        empty.path().join("f.txt").exists(),
        "the remote's file is in the working tree"
    );
    let _ = home;
}

#[tokio::test]
async fn a_failed_transfer_says_why_rather_than_reciting_its_progress() {
    // git writes progress to stderr with carriage returns, so the last few kilobytes of a
    // failed fetch are almost entirely "Receiving objects: 41% (76/185)". The sentence that
    // explains the failure is the last thing in there, and reporting the lot buries it past
    // anywhere it will be read.
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    repo.git(["remote", "add", "nowhere", "/does/not/exist/anywhere.git"]);

    let runner = GitRunner::discover().await.unwrap();
    let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
    let failed = loc.fetch(&runner, Some("nowhere"), false, |_| {}).await;

    let message = failed
        .expect_err("a remote that is not there cannot be fetched")
        .to_string();
    assert!(
        !message.contains('\r'),
        "a carriage return means the redraws were kept: {message}"
    );
    assert!(
        message.contains("does not appear to be a git repository")
            || message.contains("Could not read from remote"),
        "the reason survives: {message}"
    );
}

#[tokio::test]
async fn a_shallow_clone_gets_deeper_and_then_whole() {
    use coral_core::remote::Deepen;

    let upstream = TestRepo::new().write("a.txt", "0\n").commit("first");
    let upstream = (1..5).fold(upstream, |r, i| {
        r.write("a.txt", &format!("{i}\n"))
            .commit(&format!("commit {i}"))
    });
    let home = tempfile::tempdir().unwrap();
    let shallow = home.path().join("shallow");
    let status = std::process::Command::new("git")
        .args(["clone", "--quiet", "--depth", "1"])
        .arg(format!("file://{}", upstream.path().display()))
        .arg(&shallow)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .status()
        .unwrap();
    assert!(status.success());

    let runner = GitRunner::discover().await.unwrap();
    let loc = RepoLocation::discover(&runner, &shallow).await.unwrap();
    let count = || {
        let out = std::process::Command::new("git")
            .args(["rev-list", "--count", "HEAD"])
            .current_dir(&shallow)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    };
    assert!(loc.info(&runner).await.unwrap().shallow);
    assert_eq!(count(), "1");
    let before = loc.refs_fingerprint(&runner).await.unwrap();

    loc.deepen(&runner, Some("origin"), Deepen::By { commits: 2 }, |_| {})
        .await
        .unwrap();
    assert_eq!(count(), "3");
    assert_ne!(
        loc.refs_fingerprint(&runner).await.unwrap(),
        before,
        "no ref moved, but the walk is longer, so the cached one must go"
    );

    loc.deepen(&runner, Some("origin"), Deepen::All, |_| {})
        .await
        .unwrap();
    assert_eq!(count(), "5");
    assert!(!loc.info(&runner).await.unwrap().shallow);
}

/// What the window asks for: no remote named. `git fetch --all --deepen` and `--unshallow`
/// pass neither option on to the fetches it starts once there are two remotes, and exit 0.
#[tokio::test]
async fn a_shallow_clone_with_two_remotes_gets_deeper_when_none_is_named() {
    use coral_core::remote::Deepen;

    let upstream = TestRepo::new().write("a.txt", "0\n").commit("first");
    let upstream = (1..5).fold(upstream, |r, i| {
        r.write("a.txt", &format!("{i}\n"))
            .commit(&format!("commit {i}"))
    });
    let home = tempfile::tempdir().unwrap();
    let shallow = home.path().join("shallow");
    let git = |args: &[&str]| {
        let status = std::process::Command::new("git")
            .args(args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .status()
            .unwrap();
        assert!(status.success(), "{args:?}");
    };
    let url = format!("file://{}", upstream.path().display());
    git(&[
        "clone",
        "--quiet",
        "--depth",
        "1",
        &url,
        shallow.to_str().unwrap(),
    ]);
    let dir = shallow.to_str().unwrap();
    git(&["-C", dir, "remote", "add", "fork", &url]);

    let runner = GitRunner::discover().await.unwrap();
    let loc = RepoLocation::discover(&runner, &shallow).await.unwrap();
    let count = || {
        let out = std::process::Command::new("git")
            .args(["rev-list", "--count", "HEAD"])
            .current_dir(&shallow)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    };

    loc.deepen(&runner, None, Deepen::By { commits: 2 }, |_| {})
        .await
        .unwrap();
    assert_eq!(count(), "3", "two deeper, not none and not four");

    loc.deepen(&runner, None, Deepen::All, |_| {})
        .await
        .unwrap();
    assert_eq!(count(), "5");
    assert!(!loc.info(&runner).await.unwrap().shallow);
}

/// A remote or refspec named on the command line after `--` reached git as an option:
/// `coral push origin -- --force` replaced a teammate's commit with no lease, past the refusal
/// of a `+`, and `-- --mirror` deleted their branches.
#[tokio::test]
async fn a_refspec_spelled_like_an_option_is_not_read_as_one() {
    let (repo, _home, origin) = with_origin();
    let (runner, loc) = open(&repo).await;
    repo.git(["commit", "--amend", "--quiet", "-m", "rewritten here"]);
    let there = repo.git(["--git-dir", origin.to_str().unwrap(), "rev-parse", "main"]);

    for refspec in ["--force", "--mirror"] {
        let (_, sink) = collector();
        let _ = loc
            .push(
                &runner,
                &PushOpts {
                    remote: Some("origin".into()),
                    refspec: Some(refspec.to_owned()),
                    ..PushOpts::default()
                },
                sink,
            )
            .await;
        let after = repo.git(["--git-dir", origin.to_str().unwrap(), "rev-parse", "main"]);
        assert_eq!(after, there, "{refspec}");
    }
}

/// A remote named like an option reached git as one: a fetch from `--prune-tags` deleted the
/// tags only here, and asking a remote spelled `--upload-pack=…` for a tag ran the command.
#[tokio::test]
async fn a_remote_spelled_like_an_option_is_not_read_as_one() {
    let (repo, home, _origin) = with_origin();
    let (runner, loc) = open(&repo).await;
    repo.git(["tag", "only-here"]);
    let marker = home.path().join("ran");

    let _ = loc.fetch(&runner, Some("--prune-tags"), true, |_| {}).await;
    let _ = loc
        .remote_tag(
            &runner,
            &format!("--upload-pack=touch {}", marker.display()),
            "v1",
        )
        .await;

    assert_eq!(repo.git(["tag", "--list", "only-here"]), "only-here");
    assert!(!marker.exists(), "the command ran");
}

/// A bare lease stands on wherever the remote-tracking ref is when the push runs, and a `+` in
/// `remote.<name>.push` lifts it: a teammate's commit nobody here had fetched was forced away.
#[tokio::test]
async fn a_branch_is_not_forced_on_a_lease_git_would_read_as_it_runs() {
    let (repo, _home, origin) = with_origin();
    let (runner, loc) = open(&repo).await;
    repo.git(["config", "remote.origin.push", "+refs/heads/*:refs/heads/*"]);
    let there = repo.git(["--git-dir", origin.to_str().unwrap(), "rev-parse", "main"]);
    let repo = repo.write("f.txt", "mine\n").commit("mine");

    for refspec in [
        None,
        Some("refs/heads/main".to_owned()),
        Some("main".to_owned()),
    ] {
        let (_, sink) = collector();
        let refused = loc
            .push(
                &runner,
                &PushOpts {
                    remote: Some("origin".into()),
                    refspec,
                    force_with_lease: true,
                    ..PushOpts::default()
                },
                sink,
            )
            .await
            .unwrap_err();
        assert!(matches!(refused, CoralError::Refused { .. }), "{refused:?}");
    }
    let after = repo.git(["--git-dir", origin.to_str().unwrap(), "rev-parse", "main"]);
    assert_eq!(after, there);
}

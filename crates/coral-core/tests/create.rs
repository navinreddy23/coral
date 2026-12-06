//! Making a repository, against real git.
//!
//! Nothing here reaches the network: a clone is made from a second repository on disk, which
//! exercises the same command and the same destination rule without depending on a host being
//! up.

use std::path::Path;

use coral_core::CoralError;
use coral_core::create::{Cloned, NewRepo, clone, init, is_bundle_file, name_from_url};
use coral_core::process::GitRunner;
use coral_core::repo::RepoLocation;
use coral_core::testutil::TestRepo;

async fn runner() -> GitRunner {
    GitRunner::discover().await.unwrap()
}

#[tokio::test]
async fn a_clone_that_checked_nothing_out_says_so() {
    // git exits 0 here and warns: "remote HEAD refers to nonexistent ref, unable to checkout".
    // What arrives is a directory with a .git in it and no files, which looked exactly like a
    // clone that worked because every line that was not progress was dropped.
    let source = TestRepo::new().write("a.txt", "1\n").commit("base");
    let bare = tempfile::tempdir().unwrap();
    let at = bare.path().join("bare.git");
    let runner = runner().await;
    assert!(
        std::process::Command::new("git")
            .args(["clone", "--bare", "--quiet"])
            .arg(source.path())
            .arg(&at)
            .status()
            .unwrap()
            .success()
    );
    // The bare copy's HEAD names a branch the source never had.
    std::fs::write(at.join("HEAD"), "ref: refs/heads/nowhere\n").unwrap();

    let into = tempfile::tempdir().unwrap();
    let what = Cloned {
        url: at.display().to_string(),
        parent: into.path().to_path_buf(),
        name: Some("copy".to_owned()),
        ssh_key: None,
        depth: None,
        blobless: false,
        sparse: false,
    };
    let made = clone(&runner, &what, |_| {}).await.unwrap();

    assert!(
        made.notes.iter().any(|n| n.contains("unable to checkout")),
        "{:?}",
        made.notes
    );
    // And nothing else: "Cloning into '…'" and "done." are on the same stream and say nothing
    // the window does not already show, so they would only crowd out the line that matters.
    assert!(
        made.notes.iter().all(|n| n.starts_with("warning:")),
        "{:?}",
        made.notes
    );
}

#[tokio::test]
async fn creates_a_repository_git_can_open() {
    let dir = tempfile::tempdir().unwrap();
    let runner = runner().await;
    let where_ = dir.path().join("fresh");

    let made = init(
        &runner,
        &NewRepo {
            path: where_.clone(),
            branch: Some("main".to_owned()),
            lfs: false,
        },
    )
    .await
    .unwrap();

    assert_eq!(made, where_);
    let loc = RepoLocation::discover(&runner, &made).await.unwrap();
    let info = loc.info(&runner).await.unwrap();
    assert!(matches!(info.head, coral_core::repo::Head::Unborn { .. }));
}

#[tokio::test]
async fn puts_the_first_branch_where_it_was_asked_to() {
    let dir = tempfile::tempdir().unwrap();
    let runner = runner().await;
    let path = dir.path().join("named");

    init(
        &runner,
        &NewRepo {
            path: path.clone(),
            branch: Some("trunk".to_owned()),
            lfs: false,
        },
    )
    .await
    .unwrap();

    let head = std::fs::read_to_string(path.join(".git/HEAD")).unwrap();
    assert!(head.contains("refs/heads/trunk"), "{head}");
}

#[tokio::test]
async fn refuses_to_create_one_on_top_of_another() {
    // git would answer "reinitialized existing repository", which is a success message for
    // something nobody asked for.
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    let runner = runner().await;

    let refused = init(
        &runner,
        &NewRepo {
            path: repo.path().to_path_buf(),
            branch: None,
            lfs: false,
        },
    )
    .await;

    assert!(matches!(
        refused,
        Err(coral_core::CoralError::AlreadyARepository(_))
    ));
}

#[tokio::test]
async fn clones_into_the_directory_git_would_have_chosen() {
    let source = TestRepo::new().write("a.txt", "1\n").commit("base");
    let dir = tempfile::tempdir().unwrap();
    let runner = runner().await;

    let url = format!("{}/.git", source.path().display());
    let what = Cloned {
        url: url.clone(),
        parent: dir.path().to_path_buf(),
        name: None,
        ssh_key: None,
        depth: None,
        blobless: false,
        sparse: false,
    };
    // The caller is told where it will land before it lands, so it can say so.
    assert_eq!(
        what.destination(),
        dir.path().join(name_from_url(&url, false))
    );

    let made = clone(&runner, &what, |_| {}).await.unwrap().at;
    assert_eq!(made, what.destination());
    assert!(made.join("a.txt").exists());
}

#[tokio::test]
async fn clones_under_the_name_it_was_given() {
    let source = TestRepo::new().write("a.txt", "1\n").commit("base");
    let dir = tempfile::tempdir().unwrap();
    let runner = runner().await;

    let made = clone(
        &runner,
        &Cloned {
            url: format!("{}/.git", source.path().display()),
            parent: dir.path().to_path_buf(),
            name: Some("called-this".to_owned()),
            ssh_key: None,
            depth: None,
            blobless: false,
            sparse: false,
        },
        |_| {},
    )
    .await
    .unwrap()
    .at;

    assert_eq!(made, dir.path().join("called-this"));
    assert!(made.join("a.txt").exists());
}

#[tokio::test]
async fn refuses_to_clone_over_a_repository_that_is_already_there() {
    let source = TestRepo::new().write("a.txt", "1\n").commit("base");
    let existing = TestRepo::new().write("b.txt", "1\n").commit("base");
    let runner = runner().await;

    let refused = clone(
        &runner,
        &Cloned {
            url: format!("{}/.git", source.path().display()),
            parent: existing.path().parent().unwrap().to_path_buf(),
            name: Some(
                existing
                    .path()
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned(),
            ),
            ssh_key: None,
            depth: None,
            blobless: false,
            sparse: false,
        },
        |_| {},
    )
    .await;

    assert!(matches!(
        refused,
        Err(coral_core::CoralError::AlreadyARepository(_))
    ));
    // And the repository that was there is untouched.
    assert!(existing.path().join("b.txt").exists());
}

#[tokio::test]
async fn a_clone_given_a_key_keeps_using_it_afterwards() {
    // The key has to outlive the clone. Passing it only through the environment would
    // authenticate the fetch of the clone itself and then leave the repository with nothing,
    // so the next pull would fall back to whichever key the agent offers first.
    let source = TestRepo::new().write("a.txt", "1\n").commit("base");
    let dir = tempfile::tempdir().unwrap();
    let runner = runner().await;

    let made = clone(
        &runner,
        &Cloned {
            url: format!("{}/.git", source.path().display()),
            parent: dir.path().to_path_buf(),
            name: Some("with-key".to_owned()),
            ssh_key: Some("/home/someone/.ssh/id_work".to_owned()),
            depth: None,
            blobless: false,
            sparse: false,
        },
        |_| {},
    )
    .await
    .unwrap()
    .at;

    let loc = RepoLocation::discover(&runner, &made).await.unwrap();
    let scopes = loc
        .ssh_scopes(&runner, coral_core::config::AppConfig::default())
        .await
        .unwrap();
    assert_eq!(scopes.local.key(), Some("/home/someone/.ssh/id_work"));
    // And by the one builder, so `IdentitiesOnly=yes` cannot be lost to a second spelling.
    assert_eq!(
        scopes.effective.command,
        Some(coral_core::ssh::command_for("/home/someone/.ssh/id_work"))
    );
}

#[tokio::test]
async fn a_clone_given_no_key_writes_no_command() {
    // An empty `core.sshCommand` still shadows whatever the user configured by hand, so the
    // absence has to be a real absence.
    let source = TestRepo::new().write("a.txt", "1\n").commit("base");
    let dir = tempfile::tempdir().unwrap();
    let runner = runner().await;

    let made = clone(
        &runner,
        &Cloned {
            url: format!("{}/.git", source.path().display()),
            parent: dir.path().to_path_buf(),
            name: Some("no-key".to_owned()),
            ssh_key: None,
            depth: None,
            blobless: false,
            sparse: false,
        },
        |_| {},
    )
    .await
    .unwrap()
    .at;

    let written = std::fs::read_to_string(made.join(".git/config")).unwrap();
    assert!(!written.contains("sshCommand"), "{written}");
}

#[tokio::test]
async fn a_clone_reports_progress_rather_than_going_quiet() {
    // The point of streaming. A clone of anything large used to be a buffered wait with no
    // sign of life, and the counters git already writes were read by nobody.
    let source = TestRepo::new().write("a.txt", "1\n").commit("base");
    for n in 0..40 {
        std::fs::write(source.path().join(format!("f{n}.txt")), format!("{n}\n")).unwrap();
    }
    source.git(["add", "-A"]);
    source.git(["commit", "-qm", "many files"]);

    let dir = tempfile::tempdir().unwrap();
    let runner = runner().await;
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let collect = std::sync::Arc::clone(&seen);

    clone(
        &runner,
        &Cloned {
            // `file://` rather than a path: a plain local clone hardlinks the object store and
            // counts nothing, so it would prove only that the callback compiles.
            url: format!("file://{}/.git", source.path().display()),
            parent: dir.path().to_path_buf(),
            name: Some("watched".to_owned()),
            ssh_key: None,
            depth: None,
            blobless: false,
            sparse: false,
        },
        move |p| collect.lock().unwrap().push(p),
    )
    .await
    .unwrap();

    let progress = seen.lock().unwrap();
    assert!(!progress.is_empty(), "no progress was reported at all");
    // Every record has to be usable as a fraction, or a bar drawn from it is a lie.
    assert!(
        progress.iter().all(|p| p.total > 0 && p.current <= p.total),
        "{progress:?}"
    );
    assert!(
        progress.iter().any(|p| p.percent == 100),
        "the last record of a phase should reach the end: {progress:?}"
    );
}

#[tokio::test]
async fn a_cancelled_clone_leaves_nothing_behind() {
    // Cancelling is dropping the future, which kills git where it stands. Nothing after the
    // await runs, so the half-made repository is removed by a guard rather than by cleanup
    // code that never gets to execute.
    let source = TestRepo::new().write("a.txt", "1\n").commit("base");
    let dir = tempfile::tempdir().unwrap();
    let runner = runner().await;
    let into = dir.path().join("abandoned");

    let what = Cloned {
        url: format!("{}/.git", source.path().display()),
        parent: dir.path().to_path_buf(),
        name: Some("abandoned".to_owned()),
        ssh_key: None,
        depth: None,
        blobless: false,
        sparse: false,
    };
    let work = clone(&runner, &what, |_| {});
    // Dropped without ever being polled to completion, which is what an abort does.
    drop(work);

    assert!(
        !into.exists(),
        "a cancelled clone left {} behind",
        into.display()
    );
}

#[tokio::test]
async fn a_clone_into_a_directory_that_is_already_there_does_not_delete_it() {
    // The guard must never take work that was not ours. git refuses to clone into a non-empty
    // directory, and removing it because the clone failed would destroy whatever was in it.
    let source = TestRepo::new().write("a.txt", "1\n").commit("base");
    let dir = tempfile::tempdir().unwrap();
    let occupied = dir.path().join("occupied");
    std::fs::create_dir_all(&occupied).unwrap();
    std::fs::write(occupied.join("theirs.txt"), "not ours\n").unwrap();

    let runner = runner().await;
    let refused = clone(
        &runner,
        &Cloned {
            url: format!("{}/.git", source.path().display()),
            parent: dir.path().to_path_buf(),
            name: Some("occupied".to_owned()),
            ssh_key: None,
            depth: None,
            blobless: false,
            sparse: false,
        },
        |_| {},
    )
    .await;

    assert!(
        refused.is_err(),
        "git should refuse a non-empty destination"
    );
    assert!(
        occupied.join("theirs.txt").exists(),
        "the directory that was already there must survive"
    );
}

#[tokio::test]
async fn a_clone_abandoned_part_way_through_leaves_nothing_behind() {
    // Not the same as dropping the future before it is ever polled: by the time somebody
    // presses Stop, git has made the directory and filled some of it, and the removal has to
    // happen after the child is dead rather than racing it.
    let source = TestRepo::new().write("a.txt", "1\n").commit("base");
    // Enough that the clone is still going when it is cut. Random rather than generated,
    // because anything from a pattern packs down to nothing and finishes before there is
    // anything to abandon. Through getrandom rather than /dev/urandom, which Windows has no
    // equivalent of.
    for n in 0..8 {
        let mut filler = vec![0_u8; 8 * 1024 * 1024];
        getrandom::fill(&mut filler).expect("a random source");
        std::fs::write(source.path().join(format!("bulk{n}.bin")), filler).unwrap();
    }
    source.git(["add", "-A"]);
    source.git(["commit", "-qm", "bulk"]);

    let dir = tempfile::tempdir().unwrap();
    let runner = runner().await;
    let what = Cloned {
        // `file://`, so git packs and transfers rather than hardlinking the object store.
        url: format!("file://{}/.git", source.path().display()),
        parent: dir.path().to_path_buf(),
        name: Some("abandoned".to_owned()),
        ssh_key: None,
        depth: None,
        blobless: false,
        sparse: false,
    };

    let cut = tokio::time::timeout(
        std::time::Duration::from_millis(400),
        clone(&runner, &what, |_| {}),
    )
    .await;
    assert!(
        cut.is_err(),
        "the clone finished before it could be stopped"
    );

    // The guard runs as the future is dropped; the child dies first, so nothing is writing.
    //
    // Unix only, and not because the test is awkward there. GroupGuard in process.rs kills the
    // process group, and it is implemented for unix alone, so on Windows git's own children —
    // a clone runs index-pack below itself — outlive the kill and go on holding the directory
    // open, which Windows will not let anything remove. Cancelling on Windows therefore leaves
    // the partial clone behind. Reaching git's children there needs a job object, which is a
    // piece of work in its own right.
    #[cfg(unix)]
    {
        let into = dir.path().join("abandoned");
        assert!(
            !into.exists(),
            "a clone stopped part way through left {} behind",
            into.display()
        );
    }
}

#[tokio::test]
async fn a_shallow_clone_takes_the_tip_and_grafts_the_rest() {
    // The point of offering this: somebody who wants to read the current tree of something
    // enormous should not wait for its whole history. The engine already grafts a shallow
    // clone at its boundary, so what arrives is a repository Coral can draw.
    let source = TestRepo::new().write("a.txt", "1\n").commit("one");
    let source = source.write("a.txt", "2\n").commit("two");
    let source = source.write("a.txt", "3\n").commit("three");
    let dir = tempfile::tempdir().unwrap();
    let runner = runner().await;

    let made = clone(
        &runner,
        &Cloned {
            // `file://`, since a plain path clone ignores the depth and hardlinks the lot.
            url: format!("file://{}/.git", source.path().display()),
            parent: dir.path().to_path_buf(),
            name: Some("shallow".to_owned()),
            ssh_key: None,
            depth: Some(1),
            blobless: false,
            sparse: false,
        },
        |_| {},
    )
    .await
    .unwrap()
    .at;

    assert!(made.join(".git/shallow").exists(), "it is a shallow clone");
    let count = std::process::Command::new("git")
        .args(["-C", made.to_str().unwrap(), "rev-list", "--count", "HEAD"])
        .output()
        .unwrap();
    let count = String::from_utf8_lossy(&count.stdout).trim().to_owned();
    assert_eq!(count, "1", "one commit, not three");
    // The clone takes the machine's own core.autocrlf, which git for Windows sets to true, so
    // what is under test is the content rather than the line ending it arrived with.
    let tip = std::fs::read_to_string(made.join("a.txt")).unwrap();
    assert_eq!(tip.replace("\r\n", "\n"), "3\n");
}

#[tokio::test]
async fn a_blobless_clone_keeps_the_whole_history() {
    // The difference from a shallow one, and the reason both are offered: this takes every
    // commit and leaves the file contents on the server, so the graph is complete and only
    // reading an old file needs the network.
    let source = TestRepo::new().write("a.txt", "1\n").commit("one");
    let source = source.write("a.txt", "2\n").commit("two");
    let dir = tempfile::tempdir().unwrap();
    let runner = runner().await;

    let made = clone(
        &runner,
        &Cloned {
            url: format!("file://{}/.git", source.path().display()),
            parent: dir.path().to_path_buf(),
            name: Some("partial".to_owned()),
            ssh_key: None,
            depth: None,
            blobless: true,
            sparse: false,
        },
        |_| {},
    )
    .await
    .unwrap()
    .at;

    assert!(
        !made.join(".git/shallow").exists(),
        "history is not cut off"
    );
    let count = std::process::Command::new("git")
        .args(["-C", made.to_str().unwrap(), "rev-list", "--count", "HEAD"])
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&count.stdout).trim(), "2");
    // The promise that makes it partial rather than merely smaller.
    let config = std::fs::read_to_string(made.join(".git/config")).unwrap();
    assert!(config.contains("partialclonefilter"), "{config}");
}

/// git refuses a source it can take no name from, `.git` alone: named nothing, the clone went
/// into the folder chosen for it rather than a new one inside it.
#[tokio::test]
async fn a_source_that_names_no_folder_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let into = dir.path().join("into");
    let runner = GitRunner::discover().await.unwrap();
    for name in [None, Some(String::new())] {
        let what = Cloned {
            url: ".git".to_owned(),
            parent: into.clone(),
            name,
            ssh_key: None,
            depth: None,
            blobless: false,
            sparse: false,
        };

        let made = clone(&runner, &what, |_| {}).await;

        assert!(matches!(made, Err(CoralError::Refused { .. })), "{made:?}");
        assert!(!into.exists());
    }
}

/// A bundle is a file git finds at the name or with `.bundle`; a repository, or a file naming
/// one as a worktree's `.git` does, is not.
#[test]
fn a_bundle_file_is_told_from_a_repository() {
    let source = TestRepo::new().write("a.txt", "a\n").commit("first");
    let dir = tempfile::tempdir().unwrap();
    let bundle = dir.path().join("b.bundle");
    source.git([
        "bundle",
        "create",
        "--quiet",
        bundle.to_str().unwrap(),
        "--all",
    ]);
    let linked = dir.path().join("linked");
    source.git([
        "worktree",
        "add",
        "--quiet",
        "-b",
        "w",
        linked.to_str().unwrap(),
    ]);

    assert!(is_bundle_file(&bundle));
    assert!(is_bundle_file(&dir.path().join("b")));
    assert!(!is_bundle_file(source.path()));
    assert!(!is_bundle_file(&linked.join(".git")));
    assert!(!is_bundle_file(Path::new(
        "https://example.invalid/x.bundle"
    )));
    let what = Cloned {
        url: bundle.to_str().unwrap().to_owned(),
        parent: dir.path().join("into"),
        name: None,
        ssh_key: None,
        depth: None,
        blobless: false,
        sparse: false,
    };
    assert_eq!(what.destination(), dir.path().join("into/b"));
}

/// git takes only its own spaces off a name, so a source named by a no-break space names its
/// folder that way: refused as naming nothing, it could not be cloned.
#[tokio::test]
async fn a_source_named_by_a_space_git_keeps_is_cloned_by_that_name() {
    let source = TestRepo::new().write("a.txt", "1\n").commit("base");
    let dir = tempfile::tempdir().unwrap();
    let named = dir.path().join("\u{a0}");
    std::fs::rename(source.path(), &named).unwrap();
    let into = dir.path().join("into");
    let runner = GitRunner::discover().await.unwrap();
    let what = Cloned {
        url: named.display().to_string(),
        parent: into.clone(),
        name: None,
        ssh_key: None,
        depth: None,
        blobless: false,
        sparse: false,
    };

    let made = clone(&runner, &what, |_| {}).await;

    assert!(made.is_ok(), "{made:?}");
    assert!(into.join("\u{a0}/a.txt").exists());
}

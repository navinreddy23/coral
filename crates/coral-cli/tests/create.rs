//! Making a repository from the terminal.
//!
//! These exist as much for the engine as for the CLI: cloning had no headless test surface at
//! all, so the only way to exercise it end to end was to drive the window at a real host.

use std::ffi::OsString;

use coral_core::testutil::TestRepo;

fn argv(args: &[&str]) -> Vec<OsString> {
    std::iter::once("coral")
        .chain(args.iter().copied())
        .map(OsString::from)
        .collect()
}

#[tokio::test]
async fn init_makes_a_repository_git_can_open() {
    let dir = tempfile::tempdir().unwrap();
    let at = dir.path().join("fresh");

    let out = coral_cli::run(argv(&[
        "--json",
        "init",
        at.to_str().unwrap(),
        "--branch",
        "trunk",
    ]))
    .await;

    assert_eq!(out.json["ok"], true, "{}", out.json);
    assert!(at.join(".git").is_dir());
    let head = std::fs::read_to_string(at.join(".git/HEAD")).unwrap();
    assert!(head.contains("refs/heads/trunk"), "{head}");
}

#[tokio::test]
async fn init_refuses_to_write_over_a_repository() {
    let existing = TestRepo::new().write("a.txt", "1\n").commit("base");

    let out = coral_cli::run(argv(&["--json", "init", existing.path().to_str().unwrap()])).await;

    assert_eq!(out.json["ok"], false, "{}", out.json);
    assert_eq!(out.json["error"]["code"], "already_a_repository");
}

#[tokio::test]
async fn clone_lands_where_it_said_it_would() {
    let source = TestRepo::new().write("a.txt", "1\n").commit("base");
    let dir = tempfile::tempdir().unwrap();

    let out = coral_cli::run(argv(&[
        "--json",
        "clone",
        &format!("{}/.git", source.path().display()),
        "--into",
        dir.path().to_str().unwrap(),
        "--name",
        "landed",
        "--quiet",
    ]))
    .await;

    assert_eq!(out.json["ok"], true, "{}", out.json);
    let landed = dir.path().join("landed");
    assert_eq!(out.json["result"]["path"], landed.to_str().unwrap());
    assert!(landed.join("a.txt").exists());
}

#[tokio::test]
async fn clone_records_the_key_it_was_given() {
    // The window can choose a key; so can the terminal, and both go through the one builder,
    // so the `IdentitiesOnly=yes` and the `-F none` that make a pin a pin cannot be lost to a
    // second spelling of the command.
    let source = TestRepo::new().write("a.txt", "1\n").commit("base");
    let dir = tempfile::tempdir().unwrap();

    let out = coral_cli::run(argv(&[
        "--json",
        "clone",
        &format!("{}/.git", source.path().display()),
        "--into",
        dir.path().to_str().unwrap(),
        "--name",
        "keyed",
        "--ssh-key",
        "/home/someone/.ssh/id_work",
        "--quiet",
    ]))
    .await;

    assert_eq!(out.json["ok"], true, "{}", out.json);
    let written = std::fs::read_to_string(dir.path().join("keyed/.git/config")).unwrap();
    assert!(
        written.contains(&coral_core::ssh::command_for("/home/someone/.ssh/id_work")),
        "{written}"
    );
}

#[tokio::test]
async fn a_clone_that_cannot_reach_its_source_fails_and_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();

    let out = coral_cli::run(argv(&[
        "--json",
        "clone",
        "/does/not/exist/anywhere.git",
        "--into",
        dir.path().to_str().unwrap(),
        "--name",
        "nothing",
        "--quiet",
    ]))
    .await;

    assert_eq!(out.json["ok"], false, "{}", out.json);
    assert!(
        !dir.path().join("nothing").exists(),
        "a failed clone left a directory behind"
    );
}

#[tokio::test]
async fn clone_can_take_only_the_recent_history() {
    // The reason this is offered at all: somebody who wants to read the current tree of
    // something enormous should not wait for its whole history first.
    let source = TestRepo::new().write("a.txt", "1\n").commit("one");
    let source = source.write("a.txt", "2\n").commit("two");
    let dir = tempfile::tempdir().unwrap();

    let out = coral_cli::run(argv(&[
        "--json",
        "clone",
        // `file://`, since a plain path clone hardlinks the object store and ignores a depth.
        &format!("file://{}/.git", source.path().display()),
        "--into",
        dir.path().to_str().unwrap(),
        "--name",
        "shallow",
        "--depth",
        "1",
        "--quiet",
    ]))
    .await;

    assert_eq!(out.json["ok"], true, "{}", out.json);
    assert!(dir.path().join("shallow/.git/shallow").exists());
}

#[tokio::test]
async fn clone_can_leave_the_file_contents_on_the_server() {
    let source = TestRepo::new().write("a.txt", "1\n").commit("one");
    let dir = tempfile::tempdir().unwrap();

    let out = coral_cli::run(argv(&[
        "--json",
        "clone",
        &format!("file://{}/.git", source.path().display()),
        "--into",
        dir.path().to_str().unwrap(),
        "--name",
        "partial",
        "--blobless",
        "--quiet",
    ]))
    .await;

    assert_eq!(out.json["ok"], true, "{}", out.json);
    let config = std::fs::read_to_string(dir.path().join("partial/.git/config")).unwrap();
    assert!(config.contains("partialclonefilter"), "{config}");
    assert!(
        !dir.path().join("partial/.git/shallow").exists(),
        "history is whole; only the blobs are absent"
    );
}

// `at` as a path from the folder the tests run in, as a user types one.
// Not on Windows, whose runners keep the temporary folder on another drive than the tests, and
// no relative path crosses drives.
#[cfg(not(windows))]
fn from_here(at: &std::path::Path) -> std::path::PathBuf {
    let here = std::env::current_dir().unwrap();
    let up = here.components().skip(1).map(|_| "..");
    up.chain(
        at.components()
            .skip(1)
            .map(|c| c.as_os_str().to_str().unwrap()),
    )
    .collect()
}

/// git runs the clone in the folder it clones into, and was handed the clone's folder as typed
/// from the one before: given `--repo work`, it landed in `work/work/lib`, and the path said was
/// one where nothing was.
#[cfg(not(windows))]
#[tokio::test]
async fn clone_into_a_folder_named_relative_lands_in_it() {
    let source = TestRepo::new().write("a.txt", "1\n").commit("base");
    let dir = tempfile::tempdir().unwrap();
    // Deeper than the folder the tests run in, so its `..` stop short of the root, where any
    // number more lands in the same place.
    let mut work = dir.path().to_path_buf();
    for _ in std::env::current_dir().unwrap().components() {
        work.push("d");
    }
    work.push("work");
    std::fs::create_dir_all(&work).unwrap();

    let out = coral_cli::run(argv(&[
        "--json",
        "--repo",
        from_here(&work).to_str().unwrap(),
        "clone",
        source.path().to_str().unwrap(),
        "--name",
        "lib",
        "--quiet",
    ]))
    .await;

    assert_eq!(out.json["ok"], true, "{}", out.json);
    assert!(work.join("lib/a.txt").exists());
    let said = out.json["result"]["path"].as_str().unwrap();
    assert!(std::path::Path::new(said).join("a.txt").exists(), "{said}");
}

/// `--repo` naming a `.git` is the repository holding it, as every other command reads it: a
/// repository made from there went inside `.git`.
#[tokio::test]
async fn init_or_clone_from_a_git_folder_lands_beside_it() {
    let project = TestRepo::new().write("a.txt", "1\n").commit("base");
    let source = TestRepo::new().write("b.txt", "1\n").commit("base");
    let dot_git = project.path().join(".git");

    let made = coral_cli::run(argv(&[
        "--json",
        "--repo",
        dot_git.to_str().unwrap(),
        "init",
        "fresh",
    ]))
    .await;
    let cloned = coral_cli::run(argv(&[
        "--json",
        "--repo",
        dot_git.to_str().unwrap(),
        "clone",
        source.path().to_str().unwrap(),
        "--name",
        "lib",
        "--quiet",
    ]))
    .await;

    assert_eq!(made.json["ok"], true, "{}", made.json);
    assert_eq!(cloned.json["ok"], true, "{}", cloned.json);
    assert!(project.path().join("fresh/.git").is_dir());
    assert!(project.path().join("lib/b.txt").exists());
    assert!(!dot_git.join("fresh").exists() && !dot_git.join("lib").exists());
}

/// git makes a folder named by spaces when asked to, a no-break space among them: dropped as no
/// name, the clone went to the folder named after its source.
#[tokio::test]
async fn clone_named_by_spaces_lands_in_the_folder_named() {
    let source = TestRepo::new().write("a.txt", "1\n").commit("base");
    let dir = tempfile::tempdir().unwrap();
    // Windows drops the spaces a name ends in, so there is no folder named by one alone there.
    let names: &[&str] = if cfg!(windows) {
        &["\u{a0}"]
    } else {
        &[" ", "\u{a0}"]
    };
    for &name in names {
        let out = coral_cli::run(argv(&[
            "--json",
            "--repo",
            dir.path().to_str().unwrap(),
            "clone",
            source.path().to_str().unwrap(),
            "--name",
            name,
            "--quiet",
        ]))
        .await;

        assert_eq!(out.json["ok"], true, "{name:?}: {}", out.json);
        assert!(dir.path().join(name).join("a.txt").exists(), "{name:?}");
    }
}

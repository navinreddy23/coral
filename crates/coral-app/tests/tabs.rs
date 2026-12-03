//! Which path a tab is opened for.
//!
//! A file chooser answers with whatever directory was showing, which is often somewhere inside
//! the repository. Every tab, and every entry on the start page, is named for this path.

use coral_app_lib::tabs::root_of;
use coral_core::testutil::TestRepo;

#[tokio::test(flavor = "multi_thread")]
async fn a_path_inside_a_repository_resolves_to_its_root() {
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    let deep = repo.path().join("nested").join("deep");
    std::fs::create_dir_all(&deep).unwrap();

    let root = root_of(&deep.display().to_string()).await.unwrap();
    assert_eq!(
        std::fs::canonicalize(root).unwrap(),
        std::fs::canonicalize(repo.path()).unwrap(),
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bare_repository_is_its_own_root() {
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    let bare = repo.path().join("bare.git");
    repo.git(["clone", "--quiet", "--bare", ".", bare.to_str().unwrap()]);

    let root = root_of(&bare.display().to_string()).await.unwrap();
    assert_eq!(
        std::fs::canonicalize(root).unwrap(),
        std::fs::canonicalize(&bare).unwrap(),
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_directory_that_is_not_in_a_repository_has_no_root() {
    let plain = tempfile::tempdir().unwrap();
    assert!(root_of(&plain.path().display().to_string()).await.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_that_is_not_itself_a_repository_does_not_open_the_one_around_it() {
    // A submodule taken out with `git submodule deinit` leaves an empty folder, and so does a
    // repository whose `.git` was removed. git looks upward from there, and the tab showed the
    // repository around it — its graph, its tags, its actions — under the folder's name.
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    let emptied = repo.path().join("lib");
    std::fs::create_dir_all(&emptied).unwrap();

    let opened = coral_app_lib::commands::open_repo(emptied.display().to_string()).await;
    let refused = opened.expect_err("a folder with no repository of its own is not opened");
    assert!(
        refused.message.contains("not a git repository"),
        "{}",
        refused.message
    );

    // The repository itself, and its `.git` chosen in a file picker, still open.
    let root = repo.path().display().to_string();
    assert!(coral_app_lib::commands::open_repo(root).await.is_ok());
    let dot_git = repo.path().join(".git").display().to_string();
    assert!(coral_app_lib::commands::open_repo(dot_git).await.is_ok());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bare_repository_and_a_linked_working_tree_still_open() {
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    let bare = repo.path().join("bare.git");
    repo.git(["clone", "--quiet", "--bare", ".", bare.to_str().unwrap()]);
    let linked = repo.path().join("linked");
    repo.git([
        "worktree",
        "add",
        "--quiet",
        "-b",
        "topic",
        linked.to_str().unwrap(),
    ]);

    for path in [bare, linked] {
        let opened = coral_app_lib::commands::open_repo(path.display().to_string()).await;
        assert!(
            opened.is_ok(),
            "{}: {:?}",
            path.display(),
            opened.err().map(|e| e.message)
        );
    }
}

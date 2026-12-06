//! A path typed in a subfolder is the subfolder's, as the shell reads it, though git runs at the
//! top level.

use std::path::Path;

use coral_core::testutil::TestRepo;

/// Runs the binary from `dir` with no `--repo`, as someone in that folder of a terminal would.
fn coral_in(dir: &Path, args: &[&str]) -> std::process::Output {
    let home = tempfile::tempdir().unwrap();
    std::process::Command::new(env!("CARGO_BIN_EXE_coral"))
        .current_dir(dir)
        .arg("--json")
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("HOME", home.path())
        .env("XDG_CONFIG_HOME", home.path())
        .env("GIT_AUTHOR_NAME", "Coral Fixture")
        .env("GIT_AUTHOR_EMAIL", "fixture@coral.test")
        .env("GIT_COMMITTER_NAME", "Coral Fixture")
        .env("GIT_COMMITTER_EMAIL", "fixture@coral.test")
        .output()
        .unwrap()
}

/// `top` and `sub/x`, committed, with a patch called `fix.patch` beside each: the top one
/// changes `top`, the one in `sub` changes `sub/x`.
fn two_patches_of_one_name() -> TestRepo {
    let repo = TestRepo::new()
        .write("top", "base\n")
        .write("sub/x", "base\n")
        .commit("base");
    std::fs::write(repo.path().join("top"), "A\n").unwrap();
    let top = repo.git(["diff"]);
    repo.git(["checkout", "--quiet", "--", "top"]);
    std::fs::write(repo.path().join("sub/x"), "B\n").unwrap();
    let sub = repo.git(["diff"]);
    repo.git(["checkout", "--quiet", "--", "sub/x"]);
    // The output comes back without its last newline, which a patch cannot do without.
    std::fs::write(repo.path().join("fix.patch"), format!("{top}\n")).unwrap();
    std::fs::write(repo.path().join("sub/fix.patch"), format!("{sub}\n")).unwrap();
    repo
}

#[test]
fn a_patch_named_in_a_subfolder_is_that_folder_s() {
    let repo = two_patches_of_one_name();

    let out = coral_in(
        &repo.path().join("sub"),
        &["apply-patch", "--file", "fix.patch", "--no-commit"],
    );

    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        std::fs::read_to_string(repo.path().join("sub/x")).unwrap(),
        "B\n"
    );
    assert_eq!(
        std::fs::read_to_string(repo.path().join("top")).unwrap(),
        "base\n"
    );
}

#[test]
fn a_patch_written_from_a_subfolder_lands_there() {
    let repo = TestRepo::new().write("sub/x", "one\n").commit("first");

    let out = coral_in(&repo.path().join("sub"), &["patch", "--out", "."]);

    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let written = |dir: &Path| {
        std::fs::read_dir(dir)
            .unwrap()
            .filter(|e| {
                e.as_ref()
                    .unwrap()
                    .path()
                    .extension()
                    .is_some_and(|x| x == "patch")
            })
            .count()
    };
    assert_eq!(written(&repo.path().join("sub")), 1);
    assert_eq!(written(repo.path()), 0);
}

#[test]
fn a_working_tree_added_from_a_subfolder_goes_there() {
    let repo = TestRepo::new().write("sub/x", "one\n").commit("first");

    let out = coral_in(
        &repo.path().join("sub"),
        &["worktree-add", "wt", "--branch", "nb"],
    );

    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(repo.path().join("sub/wt/.git").exists());
    assert!(!repo.path().join("wt").exists());
}

/// One working tree called `wt` at the top level and one in `sub`: from `sub`, the top level's
/// went.
#[test]
fn a_working_tree_removed_from_a_subfolder_is_the_one_there() {
    let repo = TestRepo::new().write("sub/x", "one\n").commit("first");
    repo.git(["worktree", "add", "--quiet", "--detach", "wt"]);
    repo.git(["worktree", "add", "--quiet", "--detach", "sub/wt"]);

    let out = coral_in(&repo.path().join("sub"), &["worktree-remove", "wt"]);

    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!repo.path().join("sub/wt").exists());
    assert!(repo.path().join("wt/.git").exists());
}

use std::ffi::OsString;

use coral_core::testutil::TestRepo;

fn argv(repo: &TestRepo, args: &[&str]) -> Vec<OsString> {
    ["coral", "--repo", repo.path().to_str().unwrap()]
        .into_iter()
        .chain(args.iter().copied())
        .map(OsString::from)
        .collect()
}

/// `coral signing-set --key` changes the key and nothing else. The settings it did not name were
/// written as unset: commits stopped being signed, and an ssh key was handed to openpgp.
#[tokio::test]
async fn setting_the_key_leaves_every_other_setting_as_it_was() {
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    repo.git(["config", "gpg.format", "ssh"]);
    repo.git(["config", "user.signingkey", "/keys/old.pub"]);
    repo.git(["config", "commit.gpgsign", "true"]);

    coral_cli::run(argv(&repo, &["signing-set", "--key", "/keys/new.pub"])).await;

    let local = |key: &str| repo.git(["config", "--local", "--get", key]);
    assert_eq!(local("user.signingkey"), "/keys/new.pub");
    assert_eq!(local("gpg.format"), "ssh");
    assert_eq!(local("commit.gpgsign"), "true");
}

/// The working tree's own `config.worktree` sets the format git signs with here, over the
/// repository's file: a key set with no format named was refused as one for the file's.
#[tokio::test]
async fn a_key_is_set_for_the_format_git_signs_with_where_the_working_tree_sets_it() {
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    repo.git(["config", "extensions.worktreeConfig", "true"]);
    repo.git(["config", "--local", "gpg.format", "openpgp"]);
    repo.git(["config", "--worktree", "gpg.format", "ssh"]);

    let out = coral_cli::run(argv(
        &repo,
        &["--json", "signing-set", "--key", "/keys/new.pub"],
    ))
    .await;

    assert_eq!(out.json["ok"], true, "{}", out.json);
    let local = |key: &str| repo.git(["config", "--local", "--get", key]);
    assert_eq!(local("user.signingkey"), "/keys/new.pub");
    assert_eq!(
        local("gpg.format"),
        "openpgp",
        "the repository's file keeps its own"
    );
}

/// A format misspelt was read as openpgp, and replaced the ssh one the repository had.
#[tokio::test]
async fn a_format_git_does_not_have_is_refused_and_changes_nothing() {
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    repo.git(["config", "gpg.format", "ssh"]);

    let out = coral_cli::run(argv(&repo, &["--json", "signing-set", "--format", "sssh"])).await;

    assert_eq!(out.json["ok"], false, "{}", out.json);
    assert_eq!(
        repo.git(["config", "--local", "--get", "gpg.format"]),
        "ssh"
    );
}

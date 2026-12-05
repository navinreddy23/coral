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

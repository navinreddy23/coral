//! Saving a repository's signing settings from the window's form.

use coral_app_lib::signing::signing_set_repo;
use coral_core::config::AppConfig;
use coral_core::process::GitRunner;
use coral_core::repo::RepoLocation;
use coral_core::signing::{SigningFormat, SigningOverrides, SigningScopes};
use coral_core::testutil::TestRepo;

async fn read(repo: &TestRepo) -> SigningScopes {
    let runner = GitRunner::discover().await.unwrap();
    let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
    loc.signing_scopes(&runner, AppConfig::default())
        .await
        .unwrap()
}

fn local(repo: &TestRepo, key: &str) -> Option<String> {
    let out = repo
        .command(["config", "--local", "--get", key])
        .output()
        .unwrap();
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

/// The form showed the format the repository inherits and the program it names for it, and a
/// terminal set another format before Save: the program emptied was filed under that format,
/// whose own program, never shown, went, and the one emptied stayed.
#[tokio::test(flavor = "multi_thread")]
async fn a_program_emptied_goes_from_the_format_the_form_showed() {
    let repo = TestRepo::new().write("f.txt", "one\n").commit("first");
    repo.git(["config", "gpg.program", "gpg2"]);
    repo.git(["config", "gpg.ssh.program", "/opt/fido/ssh-keygen"]);
    repo.git(["config", "gpg.x509.program", "/opt/smime/gpgsm"]);
    let scopes = read(&repo).await;
    let shown = scopes.effective.format;
    let (shown_key, other, other_key) = match shown {
        SigningFormat::OpenPgp => ("gpg.program", "ssh", "gpg.ssh.program"),
        SigningFormat::Ssh => ("gpg.ssh.program", "x509", "gpg.x509.program"),
        SigningFormat::X509 => ("gpg.x509.program", "ssh", "gpg.ssh.program"),
    };
    let other_program = local(&repo, other_key);
    repo.git(["config", "gpg.format", other]);

    let emptied = SigningOverrides {
        program: None,
        ..scopes.local.clone()
    };
    signing_set_repo(
        repo.path().display().to_string(),
        emptied,
        Some(scopes.local.clone()),
        shown,
    )
    .await
    .unwrap();

    assert_eq!(local(&repo, shown_key), None);
    assert_eq!(local(&repo, other_key), other_program);
    assert_eq!(local(&repo, "gpg.format").as_deref(), Some(other));
}

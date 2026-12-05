//! Which key ssh offered, in the activity log of the action that ran it.
//!
//! The relay is this crate's own binary, started as `ssh` through the link an action's trail
//! puts first on git's PATH. Here it stands in front of the system's ssh, sent to a port on
//! loopback that refuses, so the test needs neither a server nor the network. Signing in, with
//! the keys a real server took, is `tests/ssh/run.sh`'s.

use coral_app_lib as app;
use coral_app_lib::trail::{Watch, lines, unwatched_note};
use coral_core::sshlog::{OfferedKey, SshConnection, SshOutcome};
#[cfg(unix)]
use coral_core::testutil::TestRepo;

#[cfg(unix)]
fn ssh_on_path() -> bool {
    std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join("ssh").is_file()))
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_fetch_logs_what_its_ssh_did_between_starting_and_failing() {
    if !ssh_on_path() {
        eprintln!("no ssh on PATH; nothing to stand in front of");
        return;
    }
    coral_core::relay::configure(env!("CARGO_BIN_EXE_coral-app").into());
    let repo = TestRepo::new().write("a.txt", "a\n").commit("first");
    repo.git([
        "remote",
        "add",
        "origin",
        "ssh://git@127.0.0.1:1/project.git",
    ]);
    // ssh by name, so it reaches the link; none of the user's own configuration.
    repo.git([
        "config",
        "core.sshCommand",
        "ssh -F none -o BatchMode=yes -o ConnectTimeout=5",
    ]);
    let path = repo.path().display().to_string();

    let failed = app::actions::run_action(
        &path,
        app::actions::Action::Fetch {
            remote: Some("origin".to_owned()),
            background: false,
        },
    )
    .await
    .expect_err("nothing listens on port 1");
    assert!(
        failed.message.contains("Connection refused"),
        "ssh's own reason still reaches the error: {}",
        failed.message
    );

    let said: Vec<String> = app::activity::entries(Some(&path))
        .into_iter()
        .map(|e| e.message)
        .collect();
    let at = |text: &str| said.iter().position(|m| m.contains(text));
    let started = at("started").expect("started");
    // No user: ssh names it only once it is authenticating, which a refused connection
    // never reaches.
    let ssh = at("ssh 127.0.0.1:1:").unwrap_or_else(|| panic!("a line for ssh: {said:?}"));
    let ended = at("failed").expect("failed");
    assert!(started < ssh && ssh < ended, "{said:?}");
    assert!(
        said[ssh].contains("no answer: ssh: connect to host 127.0.0.1 port 1: Connection refused"),
        "{}",
        said[ssh]
    );
}

fn signed_in(name: &str, fingerprint: &str) -> SshConnection {
    let key = OfferedKey {
        name: name.to_owned(),
        kind: "ED25519".to_owned(),
        fingerprint: fingerprint.to_owned(),
        agent: false,
        token: false,
    };
    SshConnection {
        host: "background.example.org".to_owned(),
        port: Some(22),
        user: Some("git".to_owned()),
        command: Some("git-upload-pack 'p.git'".to_owned()),
        jump_to: None,
        offered: vec![key.clone()],
        outcome: SshOutcome::SignedIn { key },
    }
}

#[test]
fn a_background_fetch_says_which_key_once_and_again_only_when_it_changes() {
    let work = signed_in("/keys/work", "SHA256:work");
    assert_eq!(
        lines("/work/one", std::slice::from_ref(&work), Watch::Changes).len(),
        1,
        "the first time"
    );
    assert_eq!(
        lines("/work/one", std::slice::from_ref(&work), Watch::Changes),
        Vec::new(),
        "the same again"
    );
    let other = signed_in("/keys/other", "SHA256:other");
    assert_eq!(
        lines("/work/one", &[other], Watch::Changes).len(),
        1,
        "a different key"
    );
    assert_eq!(
        lines("/work/one", std::slice::from_ref(&work), Watch::Everything).len(),
        1,
        "asked for, it is always said"
    );

    let refused = SshConnection {
        outcome: SshOutcome::Refused,
        ..work
    };
    let said = lines("/work/one", std::slice::from_ref(&refused), Watch::Changes);
    assert_eq!(said.len(), 1, "a failure is always said");
    assert_eq!(said[0].0, app::activity::Level::Warn);
    assert_eq!(
        lines("/work/one", &[refused], Watch::Changes).len(),
        1,
        "every time"
    );
}

#[test]
fn two_repositories_on_one_host_with_different_keys_each_say_theirs_once() {
    // Found by review: one entry per account between them, so each background fetch of either
    // changed it, and every one wrote a line.
    let work = signed_in("/keys/work", "SHA256:work-two");
    let home = signed_in("/keys/home", "SHA256:home-two");
    for (round, said) in [1, 0, 0].into_iter().enumerate() {
        let work = lines("/work/two", std::slice::from_ref(&work), Watch::Changes);
        let home = lines("/home/two", std::slice::from_ref(&home), Watch::Changes);
        assert_eq!((work.len(), home.len()), (said, said), "round {round}");
    }
}

#[test]
fn where_ssh_cannot_be_watched_the_log_names_the_configured_key() {
    let pinned = coral_core::ssh::command_for("/keys/work");
    let said = unwatched_note(&pinned, false).expect("said");
    assert!(said.contains("pins /keys/work"), "{said}");
    let said = unwatched_note("ssh", false).expect("said");
    assert!(said.contains("ssh agent"), "{said}");
    // Named without IdentitiesOnly, the key is one of those offered, not the only one.
    let said = unwatched_note("ssh -i /keys/loose", false).expect("said");
    assert!(!said.contains("pins"), "{said}");
    assert!(said.contains("names /keys/loose"), "{said}");
    assert!(said.contains("other keys too"), "{said}");
}

#[test]
fn an_empty_trail_behind_plain_ssh_means_ssh_was_not_used() {
    assert_eq!(unwatched_note("ssh", true), None);
    assert_eq!(
        unwatched_note(&coral_core::ssh::command_for("/k"), true),
        None
    );
    let said = unwatched_note("/usr/bin/ssh -i /keys/work", true).expect("by its path");
    assert!(said.contains("/usr/bin/ssh"), "{said}");
    assert!(said.contains("names /keys/work"), "{said}");
}

//! Reading back which key ssh offered and which one signed in.
//!
//! The logs under `fixtures/sshlog` are OpenSSH 10.2's own `-v -E` output, captured against a
//! throwaway sshd on loopback with generated keys; only the scratch directory, the user name
//! and the port were replaced afterwards.

use coral_core::sshlog::{SshConnection, SshOutcome, parse};

fn read(name: &str) -> Vec<SshConnection> {
    let path = format!(
        "{}/tests/fixtures/sshlog/{name}.log",
        env!("CARGO_MANIFEST_DIR")
    );
    parse(&std::fs::read_to_string(path).unwrap())
}

fn only(name: &str) -> SshConnection {
    let mut found = read(name);
    assert_eq!(found.len(), 1, "{name} is one connection");
    found.remove(0)
}

fn names(c: &SshConnection) -> Vec<&str> {
    c.offered.iter().map(|k| k.name.as_str()).collect()
}

#[test]
fn a_pinned_key_is_offered_alone_and_signs_in() {
    let c = only("pinned");
    assert_eq!(c.host, "127.0.0.1");
    assert_eq!(c.port, Some(2222));
    assert_eq!(c.user.as_deref(), Some("me"));
    assert_eq!(c.command.as_deref(), Some("git-upload-pack '/project.git'"));
    assert_eq!(names(&c), ["/FIX/keys/bob"]);
    let bob = &c.offered[0];
    assert_eq!(bob.kind, "ED25519");
    assert_eq!(
        bob.fingerprint,
        "SHA256:Q0V4yr6U7ux+1F0R9XDZxCTv2sIuFz0/klQyaRnaTks"
    );
    assert!(!bob.agent);
    assert_eq!(c.outcome, SshOutcome::SignedIn { key: bob.clone() });
}

#[test]
fn the_agent_offers_in_its_own_order_and_the_second_key_signs_in() {
    // carol is refused, bob is taken: both are the agent's, named by their comments.
    let c = only("agent");
    assert_eq!(names(&c), ["fixture-carol", "fixture-bob"]);
    assert!(c.offered.iter().all(|k| k.agent));
    let SshOutcome::SignedIn { key } = &c.outcome else {
        panic!("{:?}", c.outcome)
    };
    assert_eq!(key.name, "fixture-bob");
}

/// A log that ends with a key offered and no answer is ssh stopped part way, not a server
/// that said no: a key test stopped at its limit there told the user the key was refused.
#[test]
fn a_key_offered_and_never_answered_is_not_refused() {
    let c = only("cut");
    assert_eq!(names(&c), ["/FIX/keys/carol"]);
    let SshOutcome::Unanswered { key } = &c.outcome else {
        panic!("{:?}", c.outcome)
    };
    assert_eq!(key.name, "/FIX/keys/carol");
}

/// A server that hangs up after too many keys has refused them, though ssh never gets to say
/// "Permission denied".
#[test]
fn a_server_that_hangs_up_on_too_many_keys_refused_them() {
    let c = only("toomany");
    assert_eq!(c.outcome, SshOutcome::Refused);
}

#[test]
fn a_key_the_host_does_not_know_is_refused() {
    let c = only("refused");
    assert_eq!(names(&c), ["/FIX/keys/carol"]);
    assert_eq!(c.outcome, SshOutcome::Refused);
}

#[test]
fn a_key_signed_in_as_the_wrong_account_still_signed_in() {
    // The host takes alice and then has no such repository for her: the transport succeeded,
    // and only the log says it was alice. This is the case the activity line exists for.
    let c = only("pinned-wrong");
    let SshOutcome::SignedIn { key } = &c.outcome else {
        panic!("{:?}", c.outcome)
    };
    assert_eq!(key.name, "/FIX/keys/alice");
}

#[test]
fn a_key_with_a_passphrase_and_nobody_to_type_it_is_taken_but_cannot_sign() {
    let c = only("locked");
    let SshOutcome::CouldNotSign { key } = &c.outcome else {
        panic!("{:?}", c.outcome)
    };
    assert_eq!(key.name, "/FIX/keys/locked");
}

#[test]
fn a_path_with_spaces_in_it_is_read_whole() {
    let c = only("spaced");
    assert_eq!(names(&c), ["/FIX/key dir/spaced key"]);
    assert_eq!(c.offered[0].kind, "ECDSA");
}

#[test]
fn a_missing_key_file_leaves_only_the_default_files_tried() {
    // ssh warns about the file on stderr, which the log never sees, then falls back to the
    // default names, none of which exist here. Each is a file it tried, with no fingerprint.
    let c = only("missing");
    assert_eq!(c.offered.len(), 5, "{:?}", names(&c));
    assert!(c.offered.iter().all(|k| k.fingerprint.is_empty()));
    assert!(names(&c).iter().all(|n| n.starts_with("/home/me/.ssh/id_")));
    assert_eq!(c.outcome, SshOutcome::Refused);
}

#[test]
fn a_host_that_does_not_answer_says_why() {
    let c = only("noanswer");
    assert_eq!(c.offered, Vec::new());
    assert_eq!(
        c.outcome,
        SshOutcome::NoAnswer {
            reason: Some("ssh: connect to host 127.0.0.1 port 1: Connection refused".to_owned())
        }
    );
}

#[test]
fn a_connection_cut_off_before_it_was_answered_has_no_reason() {
    // A cancel kills ssh outright, mid-handshake, and the log stops where it was.
    let log = "debug1: OpenSSH_10.2p1 Ubuntu-2ubuntu3.8, OpenSSL 3.5.5 27 Jan 2026\n\
               debug1: Connecting to gitlab.com [172.65.251.78] port 22.\n";
    let found = parse(log);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].host, "gitlab.com");
    assert_eq!(found[0].port, Some(22));
    assert_eq!(found[0].outcome, SshOutcome::NoAnswer { reason: None });
}

#[test]
fn the_master_of_a_shared_connection_signs_in_and_the_next_one_rides_on_it() {
    let master = only("mux-master");
    assert!(matches!(master.outcome, SshOutcome::SignedIn { .. }));
    let client = only("mux-client");
    assert_eq!(client.offered, Vec::new());
    assert_eq!(client.outcome, SshOutcome::Reused);
}

#[test]
fn a_push_says_it_was_for_receive_pack() {
    let c = only("push");
    assert_eq!(
        c.command.as_deref(),
        Some("git-receive-pack '/project.git'")
    );
}

#[test]
fn one_file_written_twice_is_two_connections() {
    // `-E` appends, so a process id ssh is given twice holds both runs.
    let both = format!(
        "{}{}",
        std::fs::read_to_string(format!(
            "{}/tests/fixtures/sshlog/refused.log",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap(),
        std::fs::read_to_string(format!(
            "{}/tests/fixtures/sshlog/pinned.log",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap()
    );
    let found = parse(&both);
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].outcome, SshOutcome::Refused);
    assert!(matches!(found[1].outcome, SshOutcome::SignedIn { .. }));
}

#[test]
fn the_order_before_openssh_8_names_the_kind_first() {
    // 7.x put the fingerprint in the middle and the file last, and its acceptance named the
    // algorithm rather than the key.
    let log = "OpenSSH_7.6p1 Ubuntu-4ubuntu0.7, OpenSSL 1.0.2n  7 Dec 2017\n\
               debug1: Connecting to github.com [140.82.121.4] port 22.\n\
               debug1: Authenticating to github.com:22 as 'git'\n\
               debug1: Offering public key: RSA SHA256:AbCdEf /home/me/.ssh/id_rsa\n\
               debug1: Server accepts key: pkalg rsa-sha2-512 blen 279\n\
               debug1: Authentication succeeded (publickey).\n\
               Authenticated to github.com ([140.82.121.4]:22).\n";
    let c = &parse(log)[0];
    assert_eq!(c.offered[0].name, "/home/me/.ssh/id_rsa");
    assert_eq!(c.offered[0].kind, "RSA");
    assert_eq!(c.offered[0].fingerprint, "SHA256:AbCdEf");
    // 7.6 names no method on its "Authenticated to" line; "Authentication succeeded" does.
    let SshOutcome::SignedIn { key } = &c.outcome else {
        panic!("{:?}", c.outcome)
    };
    assert_eq!(key.name, "/home/me/.ssh/id_rsa");
}

#[test]
fn a_file_read_whole_signs_in_without_an_acceptance_logged() {
    // Keys with no `.pub` beside them are signed with straight away. An earlier key the server
    // would have taken, had the agent signed with it, is not the one that signed in.
    let log = "debug1: OpenSSH_9.6p1 Ubuntu-3ubuntu13.5, OpenSSL 3.0.13 30 Jan 2024\n\
               debug1: Connecting to example.org [192.0.2.1] port 22.\n\
               debug1: Authenticating to example.org:22 as 'git'\n\
               debug1: Offering public key: work ED25519 SHA256:Wk agent\n\
               debug1: Server accepts key: work ED25519 SHA256:Wk agent\n\
               sign_and_send_pubkey: signing failed for ED25519 \"work\" from agent: agent refused operation\n\
               debug1: Trying private key: /home/me/.ssh/id_ed25519\n\
               Authenticated to example.org ([192.0.2.1]:22) using \"publickey\".\n";
    let c = &parse(log)[0];
    assert_eq!(names(c), ["work", "/home/me/.ssh/id_ed25519"]);
    let SshOutcome::SignedIn { key } = &c.outcome else {
        panic!("{:?}", c.outcome)
    };
    assert_eq!(key.name, "/home/me/.ssh/id_ed25519");
}

#[test]
fn the_activity_line_says_who_which_keys_and_how_it_ended() {
    assert_eq!(
        only("agent").summary(),
        "ssh me@127.0.0.1:2222 for git-upload-pack '/project.git': offered fixture-carol from \
         the agent (ED25519 SHA256:KiS0vYTozRrvuOnoJ17bmdlWP9xLK9rS0LMsU2bdS3o), then \
         fixture-bob from the agent (ED25519 SHA256:Q0V4yr6U7ux+1F0R9XDZxCTv2sIuFz0/klQyaRnaTks); \
         signed in with fixture-bob."
    );
    assert_eq!(
        only("refused").summary(),
        // Refused before it could say what it was for: the command goes after signing in.
        "ssh me@127.0.0.1:2222: offered /FIX/keys/carol \
         (ED25519 SHA256:KiS0vYTozRrvuOnoJ17bmdlWP9xLK9rS0LMsU2bdS3o); the server refused every key."
    );
    assert_eq!(
        only("mux-client").summary(),
        "ssh: reused a connection already open, so no key was offered."
    );
    // One key, the one that signed in: its path, which is long, is said once.
    let pinned = only("pinned").summary();
    assert!(pinned.ends_with("); signed in with it."), "{pinned}");
    assert_eq!(pinned.matches("/FIX/keys/").count(), 1, "{pinned}");
}

#[test]
fn a_proxy_jump_is_two_connections_and_says_which_is_the_jump() {
    // The connection to the host git asked for runs through the jump and has no
    // "Connecting to" of its own; the jump's ssh forwards to it and runs no command.
    let through = only("proxied");
    assert_eq!(through.host, "127.0.0.2");
    assert_eq!(through.port, Some(2222));
    assert_eq!(
        through.command.as_deref(),
        Some("git-upload-pack '/project.git'")
    );
    assert!(matches!(through.outcome, SshOutcome::SignedIn { .. }));
    let jump = only("jump");
    assert_eq!(jump.host, "127.0.0.1");
    assert_eq!(jump.jump_to.as_deref(), Some("127.0.0.2:2222"));
    assert_eq!(jump.command, None);
    assert_eq!(
        jump.summary(),
        "ssh me@127.0.0.1:2222 as the jump to 127.0.0.2:2222: offered /FIX/keys/bob (ED25519 \
         SHA256:+Lzv/870l2i5xUhfe1Ckzkes2PYh5WtFGnKrDOaNo8M); signed in with it."
    );
}

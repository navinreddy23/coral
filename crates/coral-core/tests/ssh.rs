//! Per-repository ssh keys, inheriting from the app level the way signing does.

use coral_core::config::AppConfig;
use coral_core::process::GitRunner;
use coral_core::repo::RepoLocation;
use coral_core::ssh::{
    InheritedSsh, KeyToTry, SignsIn, SshConfig, SshOverrides, SshVerdict, command_for,
    default_directory, expanded, inherited, key_at, key_in_command, keys_in,
};
#[cfg(unix)]
use coral_core::sshlog::SshOutcome;
use coral_core::testutil::TestRepo;
use std::path::Path;

// git puts `**/` ahead of a `gitdir:` pattern that does not start at a root, so a folder's own
// name matches it however it is reached: through `/var` as `/private/var` on macOS, where a
// pattern from the whole path as given never matched, or by a short name on Windows.
fn gitdir_of(path: &std::path::Path) -> String {
    path.file_name().unwrap().to_string_lossy().into_owned()
}

// A path written into a config file: there a `\` starts an escape, and git on Windows reads `/`.
fn in_config(path: &Path) -> String {
    path.display().to_string().replace('\\', "/")
}

fn run<F, T>(f: F) -> T
where
    F: std::future::Future<Output = T>,
{
    tokio::runtime::Runtime::new().unwrap().block_on(f)
}

async fn located(repo: &TestRepo) -> (GitRunner, RepoLocation) {
    let runner = GitRunner::discover().await.unwrap();
    let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
    (runner, loc)
}

fn fixture() -> TestRepo {
    TestRepo::new().write("a.txt", "a\n").commit("first")
}

#[test]
fn the_command_pins_ssh_to_one_key_and_only_that_key() {
    // Two flags, and neither is enough alone.
    //
    // `IdentitiesOnly` keeps the agent from offering everything it holds. `-F none` keeps the
    // user's own config from adding a key beside the chosen one: `-i` and a host block's
    // `IdentityFile` accumulate rather than the first winning, and the agent then reorders
    // them. Measured against a real host, the command without `-F none` authenticated as the
    // account belonging to the config's key, silently, every time.
    let command = command_for("/home/dev/.ssh/id_work");
    assert!(command.contains("IdentitiesOnly=yes"), "{command}");
    assert!(command.contains("-F none"), "{command}");
    assert!(command.contains("id_work"), "{command}");
}

#[test]
fn a_pinned_key_is_still_read_back_out_of_the_command_that_pins_it() {
    // The pane shows which key a repository uses by parsing it back out. A flag added in front
    // of `-i` must not be mistaken for the key.
    let command = command_for("/home/dev/.ssh/id_work");
    assert_eq!(
        key_in_command(&command).as_deref(),
        Some("/home/dev/.ssh/id_work"),
        "{command}"
    );
}

#[test]
fn the_key_is_read_back_out_of_a_command_whatever_the_quoting() {
    for (command, wanted) in [
        (
            "ssh -i '/home/dev/.ssh/id_ed25519' -o IdentitiesOnly=yes",
            "/home/dev/.ssh/id_ed25519",
        ),
        (
            "ssh -i \"/home/dev/my keys/id\" -o IdentitiesOnly=yes",
            "/home/dev/my keys/id",
        ),
        ("ssh -i /home/dev/.ssh/plain", "/home/dev/.ssh/plain"),
    ] {
        assert_eq!(
            key_in_command(command).as_deref(),
            Some(wanted),
            "{command}"
        );
    }
    // A command the user wrote themselves that names no key is not an error, and not a key.
    assert_eq!(key_in_command("ssh -o StrictHostKeyChecking=no"), None);
    assert_eq!(key_in_command(""), None);
}

#[test]
fn an_i_inside_a_path_is_not_the_flag() {
    // Read back cut short, the pane showed another key, and saving the form again wrote it.
    for key in [
        "/home/me/.ssh/gitlab-infra",
        "/home/jean-ives/.ssh/id_ed25519",
    ] {
        assert_eq!(
            key_in_command(&command_for(key)).as_deref(),
            Some(key),
            "{key}"
        );
    }
    assert_eq!(
        key_in_command("ssh -F /home/jean-ives/cfg -i /k/work").as_deref(),
        Some("/k/work")
    );
    assert_eq!(
        key_in_command("ssh -i/k/attached -o IdentitiesOnly=yes").as_deref(),
        Some("/k/attached"),
        "run on to the flag, as ssh allows"
    );
    assert_eq!(
        key_in_command(r"ssh -i C:\Users\dev\.ssh\id_work").as_deref(),
        Some(r"C:\Users\dev\.ssh\id_work"),
        "a Windows path typed without quotes keeps its separators"
    );
    assert_eq!(key_in_command("/opt/jean-ives/bin/ssh -p 2222"), None);
}

/// A key under a path with an apostrophe still pins, and still reads back.
///
/// `GIT_SSH_COMMAND` and `core.sshCommand` are shell syntax, not argv. A home directory
/// belonging to anyone called O'Brien ended the quoting early and left ssh a line the shell
/// could not parse, so every fetch and push with that key failed.
#[test]
fn an_apostrophe_in_the_key_path_survives_both_ways() {
    let command = command_for("/home/o'brien/.ssh/id_work");

    assert_eq!(
        key_in_command(&command).as_deref(),
        Some("/home/o'brien/.ssh/id_work"),
        "{command}"
    );

    // And a shell reads the command as the words meant, the path whole among them.
    let out = std::process::Command::new("sh")
        .arg("-c")
        .arg(format!("for a in {command}; do echo \"$a\"; done"))
        .output()
        .expect("spawn sh");
    assert!(
        String::from_utf8_lossy(&out.stdout).contains("/home/o'brien/.ssh/id_work\n"),
        "{command}"
    );
}

#[test]
fn a_key_pair_is_the_private_file_whose_public_half_sits_beside_it() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("id_ed25519"), "PRIVATE").unwrap();
    std::fs::write(
        dir.path().join("id_ed25519.pub"),
        "ssh-ed25519 AAAAC3Nza dev@workstation\n",
    )
    .unwrap();
    // A public key with no private half is somebody else's; it cannot be used to sign in.
    std::fs::write(dir.path().join("theirs.pub"), "ssh-rsa AAAA them@host\n").unwrap();
    // And a stray file is not a key at all.
    std::fs::write(dir.path().join("known_hosts"), "github.com ssh-rsa AAAA\n").unwrap();

    let keys = keys_in(dir.path());
    assert_eq!(keys.len(), 1, "{keys:?}");
    assert_eq!(keys[0].kind, "ssh-ed25519");
    assert_eq!(keys[0].comment, "dev@workstation");
    assert!(keys[0].path.ends_with("id_ed25519"));
    assert!(
        keys[0]
            .public_path
            .as_deref()
            .is_some_and(|p| p.ends_with("id_ed25519.pub"))
    );
}

const OPENSSH: &str = "-----BEGIN OPENSSH PRIVATE KEY-----\nb3BlbnNzaC1rZXktdjEAAAAA\n-----END OPENSSH PRIVATE KEY-----\n";

fn private_key(at: &Path) {
    std::fs::write(at, OPENSSH).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(at, std::fs::Permissions::from_mode(0o600)).unwrap();
    }
}

#[test]
fn a_key_chosen_from_anywhere_is_described_by_the_public_half_beside_it() {
    let dir = tempfile::tempdir().unwrap();
    let key = dir.path().join("work key");
    private_key(&key);
    std::fs::write(
        dir.path().join("work key.pub"),
        "ssh-ed25519 AAAAC3Nza me@laptop\n",
    )
    .unwrap();

    let found = key_at(&key).unwrap();
    assert_eq!(found.path, key.display().to_string());
    assert_eq!(found.kind, "ssh-ed25519");
    assert_eq!(found.comment, "me@laptop");
    assert!(
        found
            .public_path
            .is_some_and(|p| p.ends_with("work key.pub"))
    );
    assert!(!found.too_open);
}

#[test]
fn a_key_with_no_public_half_is_still_a_key() {
    // The case the picker exists for: a key copied somewhere on its own.
    let dir = tempfile::tempdir().unwrap();
    let key = dir.path().join("deploy");
    private_key(&key);
    let found = key_at(&key).unwrap();
    assert_eq!(found.public_path, None);
    assert_eq!(found.comment, "");
    assert_eq!(found.kind, "private key");

    let rsa = dir.path().join("old_rsa");
    std::fs::write(&rsa, "-----BEGIN RSA PRIVATE KEY-----\nMIIE\n").unwrap();
    assert_eq!(key_at(&rsa).unwrap().kind, "ssh-rsa");

    // Windows editors save with a byte order mark and CRLF; neither hides the header.
    let crlf = dir.path().join("crlf");
    std::fs::write(
        &crlf,
        "\u{feff}-----BEGIN OPENSSH PRIVATE KEY-----\r\nb3Bl\r\n",
    )
    .unwrap();
    assert!(key_at(&crlf).is_ok());
}

#[test]
fn choosing_the_public_half_means_the_private_one_beside_it() {
    let dir = tempfile::tempdir().unwrap();
    let key = dir.path().join("id_work");
    private_key(&key);
    std::fs::write(dir.path().join("id_work.pub"), "ssh-ed25519 AAAA w@h\n").unwrap();
    let found = key_at(&dir.path().join("id_work.pub")).unwrap();
    assert_eq!(found.path, key.display().to_string());

    let lonely = dir.path().join("theirs.pub");
    std::fs::write(&lonely, "ssh-rsa AAAA them@host\n").unwrap();
    let refused = key_at(&lonely).unwrap_err().to_string();
    assert!(refused.contains("public half"), "{refused}");
}

#[test]
fn what_is_not_a_private_key_is_refused_and_says_why() {
    let dir = tempfile::tempdir().unwrap();
    let missing = key_at(&dir.path().join("nope")).unwrap_err().to_string();
    assert!(missing.contains("does not exist"), "{missing}");

    let ppk = dir.path().join("work.ppk");
    std::fs::write(
        &ppk,
        "PuTTY-User-Key-File-3: ssh-ed25519\nEncryption: none\n",
    )
    .unwrap();
    let putty = key_at(&ppk).unwrap_err().to_string();
    assert!(putty.contains("PuTTYgen"), "{putty}");

    let hosts = dir.path().join("known_hosts");
    std::fs::write(&hosts, "github.com ssh-ed25519 AAAA\n").unwrap();
    let other = key_at(&hosts).unwrap_err().to_string();
    assert!(other.contains("not a private key"), "{other}");

    // A public key's PEM form is not a private key either.
    let pem = dir.path().join("pub.pem");
    std::fs::write(&pem, "-----BEGIN PUBLIC KEY-----\nMIIB\n").unwrap();
    assert!(key_at(&pem).is_err());

    assert!(key_at(dir.path()).is_err(), "a directory is not a key");
}

#[test]
fn a_typed_tilde_path_is_found_in_the_home_folder() {
    let home = dirs::home_dir().unwrap();
    let missing = key_at(Path::new("~/.coral-no-such-key"))
        .unwrap_err()
        .to_string();
    assert!(
        missing.contains(&home.join(".coral-no-such-key").display().to_string()),
        "{missing}"
    );
}

#[cfg(unix)]
#[test]
fn a_key_others_can_read_is_flagged_because_ssh_will_refuse_it() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let key = dir.path().join("copied");
    private_key(&key);
    std::fs::set_permissions(&key, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(key_at(&key).unwrap().too_open);
}

#[test]
fn a_leading_tilde_is_expanded_because_quoting_stops_the_shell_doing_it() {
    let home = Path::new("/home/dev");
    let at = |rest: &str| home.join(rest).display().to_string();
    assert_eq!(expanded("~/.ssh/id", Some(home)), at(".ssh/id"));
    assert_eq!(expanded("~", Some(home)), home.display().to_string());
    // `~other` is another user's home, which is not ours to guess.
    assert_eq!(expanded("~other/k", Some(home)), "~other/k");
    assert_eq!(expanded("~/k", None), "~/k");
    assert_eq!(expanded("/abs/k", Some(home)), "/abs/k");
}

#[test]
fn a_windows_key_path_is_written_as_it_was_chosen() {
    // Rewriting the separators made the path read back from the command a different string
    // from the one the file dialog gave, so the lists showed one key twice. git's own sh reads
    // backslashes inside single quotes as they are.
    let chosen = r"C:\Users\O'Brien\my keys\id";
    assert_eq!(
        key_in_command(&command_for(chosen)).as_deref(),
        Some(chosen)
    );
    assert_eq!(
        expanded(r"~\.ssh\id", Some(Path::new(r"C:\Users\me"))),
        Path::new(r"C:\Users\me")
            .join(r".ssh\id")
            .display()
            .to_string()
    );
}

#[test]
fn keys_live_in_the_home_folder_even_where_home_is_not_set() {
    let home = dirs::home_dir().unwrap();
    assert_eq!(default_directory(), home.join(".ssh"));
    assert!(default_directory().is_absolute());
}

#[test]
fn the_app_level_reads_where_there_is_no_repository() {
    // What a clone starts on, and a clone has no repository yet to read it from.
    let repo = fixture();
    let app = tempfile::NamedTempFile::new().unwrap();
    let at = AppConfig(Some(app.path()));
    let nowhere = tempfile::tempdir().unwrap();
    run(async {
        let (runner, loc) = located(&repo).await;
        let before = coral_core::ssh::app_level(&runner, nowhere.path(), at)
            .await
            .unwrap();
        assert!(before.use_agent, "nothing set is the agent");
        loc.set_ssh_global(
            &runner,
            at,
            &SshConfig {
                use_agent: false,
                private_key: "/keys/app".to_owned(),
                ..SshConfig::default()
            },
        )
        .await
        .unwrap();
        let after = coral_core::ssh::app_level(&runner, nowhere.path(), at)
            .await
            .unwrap();
        assert_eq!(after.private_key, "/keys/app");
        assert!(!after.use_agent);
    });
}

#[test]
fn a_repository_overrides_the_app_level_and_can_be_cleared_back_to_it() {
    let repo = fixture();
    let app = tempfile::NamedTempFile::new().unwrap();
    let at = AppConfig(Some(app.path()));

    run(async {
        let (runner, loc) = located(&repo).await;

        loc.set_ssh_global(
            &runner,
            at,
            &SshConfig {
                use_agent: false,
                private_key: "/keys/app".to_owned(),
                public_key: "/keys/app.pub".to_owned(),
                command: None,
                credential_helper: String::new(),
            },
        )
        .await
        .unwrap();

        let scopes = loc.ssh_scopes(&runner, at).await.unwrap();
        assert_eq!(scopes.global.private_key, "/keys/app");
        assert_eq!(
            scopes.effective.private_key, "/keys/app",
            "with no override, the app level is what happens"
        );
        assert!(scopes.local.is_empty());

        loc.set_ssh_local(
            &runner,
            &SshOverrides {
                signs_in: SignsIn::Key {
                    path: "/keys/this-repo".to_owned(),
                },
                public_key: Some("/keys/this-repo.pub".to_owned()),
                credential_helper: None,
            },
        )
        .await
        .unwrap();

        let scopes = loc.ssh_scopes(&runner, at).await.unwrap();
        assert_eq!(scopes.effective.private_key, "/keys/this-repo");
        assert_eq!(
            scopes.global.private_key, "/keys/app",
            "the app level is unchanged by a repository overriding it"
        );
        assert_eq!(scopes.local.key(), Some("/keys/this-repo"));

        // Clearing every override goes back to inheriting, which is a different state from
        // pinning whatever happened to be inherited.
        loc.set_ssh_local(&runner, &SshOverrides::default())
            .await
            .unwrap();
        let scopes = loc.ssh_scopes(&runner, at).await.unwrap();
        assert!(scopes.local.is_empty(), "{:?}", scopes.local);
        assert_eq!(scopes.effective.private_key, "/keys/app");
    });
}

/// Following every repository's settings again drops each helper the repository lists: only
/// the last went, and the empty one left ahead of it still turned the app level's helper away.
#[test]
fn following_the_app_level_again_drops_every_helper_the_repository_lists() {
    let repo = fixture();
    repo.git(["config", "--local", "credential.helper", ""]);
    repo.git(["config", "--local", "--add", "credential.helper", "store"]);

    run(async {
        let (runner, loc) = located(&repo).await;
        loc.set_ssh_local(&runner, &SshOverrides::default())
            .await
            .unwrap();
    });

    let left = repo
        .command(["config", "--local", "--get-all", "credential.helper"])
        .output()
        .unwrap();
    assert!(
        !left.status.success(),
        "{:?}",
        String::from_utf8_lossy(&left.stdout)
    );
}

/// A helper only a file the repository includes lists is that file's: following the app level
/// again asked to clear it, and the include rule refused the whole of it, pinned key and all.
#[test]
fn following_the_app_level_leaves_a_helper_only_an_include_lists() {
    let repo = fixture();
    std::fs::write(
        repo.path().join(".git/team.inc"),
        "[credential]\n\thelper = store\n",
    )
    .unwrap();
    repo.git(["config", "--local", "include.path", "team.inc"]);
    let pinned = command_for("/k/pin");
    repo.git(["config", "--local", "core.sshCommand", &pinned]);

    run(async {
        let (runner, loc) = located(&repo).await;
        loc.set_ssh_local(&runner, &SshOverrides::default())
            .await
            .unwrap();
    });

    let own = repo
        .command([
            "config",
            "--local",
            "--no-includes",
            "--get",
            "core.sshCommand",
        ])
        .output()
        .unwrap();
    assert!(!own.status.success(), "the pinned key goes");
    assert_eq!(repo.git(["config", "--get", "credential.helper"]), "store");
}

/// A public key only a file the repository includes sets is that file's, and nothing git
/// runs: following the app level asked to clear it too, and the include rule refused the whole
/// save, the repository's own pinned key left in place.
#[test]
fn following_the_app_level_leaves_a_public_key_only_an_include_sets() {
    let repo = fixture();
    std::fs::write(
        repo.path().join(".git/team.inc"),
        "[coral]\n\tsshPublicKey = /k/team.pub\n",
    )
    .unwrap();
    repo.git(["config", "--local", "include.path", "team.inc"]);
    repo.git([
        "config",
        "--local",
        "core.sshCommand",
        &command_for("/k/pin"),
    ]);

    run(async {
        let (runner, loc) = located(&repo).await;
        loc.set_ssh_local(&runner, &SshOverrides::default())
            .await
            .unwrap();
    });

    let own = repo
        .command([
            "config",
            "--local",
            "--no-includes",
            "--get",
            "core.sshCommand",
        ])
        .output()
        .unwrap();
    assert!(!own.status.success(), "the pinned key goes");
    assert_eq!(
        repo.git(["config", "--get", "coral.sshPublicKey"]),
        "/k/team.pub"
    );
}

/// A command an included file sets is the one git goes on running after the repository's own
/// is cleared: following the app level, from the form or not, said it was saved, and every
/// push still signed in with the include's key. A public key emptied in the form is asked for
/// as plainly, and came back with the next read.
#[test]
fn a_choice_an_included_file_would_overrule_is_refused_naming_it() {
    for change in ["inherit", "public key", "inherit unread"] {
        let repo = fixture();
        std::fs::write(
            repo.path().join(".git/team.inc"),
            "[core]\n\tsshCommand = ssh -F none -i /k/team\n[coral]\n\tsshPublicKey = /k/team.pub\n",
        )
        .unwrap();
        repo.git(["config", "--local", "include.path", "team.inc"]);
        repo.git(["config", "--local", "credential.helper", "cache"]);
        let config = repo.path().join(".git/config");
        let before = std::fs::read_to_string(&config).unwrap();

        let refused = run(async {
            let (runner, loc) = located(&repo).await;
            let read = loc
                .ssh_scopes(&runner, AppConfig::default())
                .await
                .unwrap()
                .local;
            match change {
                "inherit" => {
                    let edited = SshOverrides {
                        signs_in: SignsIn::Inherit,
                        ..read.clone()
                    };
                    loc.edit_ssh_local(&runner, &read, &edited).await
                }
                "public key" => {
                    let edited = SshOverrides {
                        public_key: None,
                        ..read.clone()
                    };
                    loc.edit_ssh_local(&runner, &read, &edited).await
                }
                _ => loc.set_ssh_local(&runner, &SshOverrides::default()).await,
            }
        })
        .unwrap_err();

        assert!(
            refused.to_string().contains("team.inc"),
            "{change}: {refused}"
        );
        assert_eq!(
            std::fs::read_to_string(&config).unwrap(),
            before,
            "{change}"
        );
    }
}

/// A helper emptied in the form where only an included file lists one: the save said it was
/// done, and git went on asking that file's helper, which the next read showed again. Refused
/// as an emptied public key is, naming the file.
#[test]
fn a_helper_emptied_where_only_an_include_lists_one_is_refused_naming_it() {
    let repo = fixture();
    std::fs::write(
        repo.path().join(".git/team.inc"),
        "[credential]\n\thelper = team-helper\n",
    )
    .unwrap();
    repo.git(["config", "--local", "include.path", "team.inc"]);
    let config = repo.path().join(".git/config");
    let before = std::fs::read_to_string(&config).unwrap();

    let refused = run(async {
        let (runner, loc) = located(&repo).await;
        let read = loc
            .ssh_scopes(&runner, AppConfig::default())
            .await
            .unwrap()
            .local;
        assert_eq!(read.credential_helper.as_deref(), Some("team-helper"));
        let edited = SshOverrides {
            credential_helper: None,
            ..read.clone()
        };
        loc.edit_ssh_local(&runner, &read, &edited).await
    })
    .unwrap_err();

    assert!(refused.to_string().contains("team.inc"), "{refused}");
    assert_eq!(std::fs::read_to_string(&config).unwrap(), before);
}

/// The form showed a helper an included file lists, and a terminal has added one to the
/// repository's own file since: emptied, the save dropped the terminal's helper, which the form
/// never showed, kept the included one that was emptied, and said it was done.
#[test]
fn a_helper_emptied_once_a_terminal_has_added_one_since_is_refused() {
    let repo = fixture();
    std::fs::write(
        repo.path().join(".git/team.inc"),
        "[credential]\n\thelper = team-helper\n",
    )
    .unwrap();
    repo.git(["config", "--local", "include.path", "team.inc"]);
    let config = repo.path().join(".git/config");

    let (refused, before) = run(async {
        let (runner, loc) = located(&repo).await;
        let read = loc
            .ssh_scopes(&runner, AppConfig::default())
            .await
            .unwrap()
            .local;
        assert_eq!(read.credential_helper.as_deref(), Some("team-helper"));
        repo.git(["config", "--local", "--add", "credential.helper", "mine"]);
        let before = std::fs::read_to_string(&config).unwrap();
        let edited = SshOverrides {
            credential_helper: None,
            ..read.clone()
        };
        (loc.edit_ssh_local(&runner, &read, &edited).await, before)
    });

    let refused = refused.unwrap_err();
    assert!(refused.to_string().contains("mine"), "{refused}");
    assert_eq!(std::fs::read_to_string(&config).unwrap(), before);
}

/// An include holding only git's empty entry, which turns the helpers before it away and is
/// none itself: emptied past it, the repository asks no helper, as the form says. Counted as
/// a helper, the save was refused naming a file with nothing in it to change.
#[test]
fn a_helper_emptied_past_an_include_that_only_resets_the_list_is_saved() {
    let repo = fixture();
    std::fs::write(
        repo.path().join(".git/team.inc"),
        "[credential]\n\thelper =\n",
    )
    .unwrap();
    repo.git(["config", "--local", "include.path", "team.inc"]);
    repo.git(["config", "--local", "credential.helper", "store"]);

    run(async {
        let (runner, loc) = located(&repo).await;
        let read = loc
            .ssh_scopes(&runner, AppConfig::default())
            .await
            .unwrap()
            .local;
        assert_eq!(read.credential_helper.as_deref(), Some("store"));
        let edited = SshOverrides {
            credential_helper: None,
            ..read.clone()
        };
        loc.edit_ssh_local(&runner, &read, &edited).await.unwrap();
    });

    assert_eq!(local(&repo, "credential.helper"), None);
}

/// The repository's own helper emptied beside one an include ahead of it lists: the own one
/// goes, and the include's, asked before it all along, stays. As at the app level, where this
/// was saved while the repository refused it naming the include.
#[test]
fn a_helper_emptied_beside_one_an_include_ahead_lists_is_saved() {
    let repo = fixture();
    std::fs::write(
        repo.path().join(".git/team.inc"),
        "[credential]\n\thelper = team-helper\n",
    )
    .unwrap();
    repo.git(["config", "--local", "include.path", "team.inc"]);
    repo.git(["config", "--local", "credential.helper", "store"]);

    run(async {
        let (runner, loc) = located(&repo).await;
        let read = loc
            .ssh_scopes(&runner, AppConfig::default())
            .await
            .unwrap()
            .local;
        assert_eq!(read.credential_helper.as_deref(), Some("store"));
        let edited = SshOverrides {
            credential_helper: None,
            ..read.clone()
        };
        loc.edit_ssh_local(&runner, &read, &edited).await.unwrap();
    });

    assert_eq!(local(&repo, "credential.helper"), None);
}

/// An include holding only the empty entry, added after the form was read and read after the
/// repository's own helper: git asks none past it, so the save empties what is left.
#[test]
fn a_helper_emptied_with_a_reset_included_last_since_is_saved() {
    let repo = fixture();
    repo.git(["config", "--local", "credential.helper", "store"]);

    run(async {
        let (runner, loc) = located(&repo).await;
        let read = loc
            .ssh_scopes(&runner, AppConfig::default())
            .await
            .unwrap()
            .local;
        assert_eq!(read.credential_helper.as_deref(), Some("store"));
        std::fs::write(
            repo.path().join(".git/team.inc"),
            "[credential]\n\thelper =\n",
        )
        .unwrap();
        repo.git(["config", "--local", "include.path", "team.inc"]);
        let edited = SshOverrides {
            credential_helper: None,
            ..read.clone()
        };
        loc.edit_ssh_local(&runner, &read, &edited).await.unwrap();
    });

    assert_eq!(local(&repo, "credential.helper"), None);
}

/// At the app level, where only a file it includes lists the helper, emptying it is refused
/// naming that file, as at the repository: the save could not reach the helper git asks.
#[test]
fn an_app_level_helper_emptied_where_only_an_include_lists_one_is_refused_naming_it() {
    let repo = fixture();
    let dir = tempfile::tempdir().unwrap();
    let team = dir.path().join("team.inc");
    std::fs::write(&team, "[credential]\n\thelper = team-helper\n").unwrap();
    let app = dir.path().join("app.config");
    std::fs::write(&app, format!("[include]\n\tpath = {}\n", in_config(&team))).unwrap();
    let at = AppConfig(Some(&app));
    let nowhere = tempfile::tempdir().unwrap();
    let before = std::fs::read_to_string(&app).unwrap();

    let refused = run(async {
        let (runner, loc) = located(&repo).await;
        let read = coral_core::ssh::app_level(&runner, nowhere.path(), at)
            .await
            .unwrap();
        assert_eq!(read.credential_helper, "team-helper");
        let edited = SshConfig {
            credential_helper: String::new(),
            ..read.clone()
        };
        loc.edit_ssh_global(&runner, at, &read, &edited).await
    })
    .unwrap_err();

    assert!(refused.to_string().contains("team.inc"), "{refused}");
    assert_eq!(std::fs::read_to_string(&app).unwrap(), before);
}

/// Every helper is asked in turn, so one an include after the repository's own lists is still
/// asked once they go: dropping them was refused as though the include's were the only one.
#[test]
fn following_the_app_level_drops_its_helpers_ahead_of_an_include_that_lists_one() {
    let repo = fixture();
    std::fs::write(
        repo.path().join(".git/team.inc"),
        "[credential]\n\thelper = team-helper\n",
    )
    .unwrap();
    repo.git(["config", "--local", "credential.helper", "cache"]);
    repo.git(["config", "--local", "include.path", "team.inc"]);
    let pinned = command_for("/k/pin");
    repo.git(["config", "--local", "core.sshCommand", &pinned]);

    run(async {
        let (runner, loc) = located(&repo).await;
        loc.set_ssh_local(&runner, &SshOverrides::default())
            .await
            .unwrap();
    });

    assert_eq!(
        helpers_in(&repo.path().join(".git/config")),
        Vec::<String>::new()
    );
    assert_eq!(
        repo.git(["config", "--get-all", "credential.helper"]),
        "team-helper"
    );
    let own = repo
        .command([
            "config",
            "--local",
            "--no-includes",
            "--get",
            "core.sshCommand",
        ])
        .output()
        .unwrap();
    assert!(!own.status.success(), "the pinned key goes");
}

/// git reads `~/.config/git/config` ahead of `~/.gitconfig`, while `--global` reads and writes
/// `~/.gitconfig` alone once it exists. A key the first sets for some repositories, through a
/// conditional include, was lost to a save in the second: every work repository signed in with
/// the personal key. One `~/.gitconfig` sets already takes that one's place, and stays the
/// user's to change; with no `~/.gitconfig`, the first is the file a save writes. Unix alone:
/// Windows finds the home folder through more than `HOME`.
#[cfg(unix)]
#[test]
fn an_app_level_save_is_refused_where_git_reads_the_xdg_file_ahead_of_it() {
    let work = "[includeIf \"gitdir:~/work/\"]\n\tpath = ~/work.inc\n";
    let helper = "[credential]\n\thelper = cache\n";
    let pinned = "[credential]\n\thelper = cache\n[core]\n\tsshCommand = ssh -i /k/old\n";
    let set = "[core]\n\tsshCommand = ssh -i /k/xdg\n";
    // The last: `~/.gitconfig` a link to the other, one file under both names, and its own
    // command cleared as asked rather than refused as set ahead of itself.
    for (own, linked, xdg, outcome) in [
        (Some(helper), false, work, "refused"),
        (Some(pinned), false, work, "saved"),
        (None, false, set, "cleared"),
        (None, true, set, "cleared"),
    ] {
        let home = tempfile::tempdir().unwrap();
        let at = home.path();
        std::fs::create_dir_all(at.join(".config/git")).unwrap();
        std::fs::write(at.join(".config/git/config"), xdg).unwrap();
        std::fs::write(
            at.join("work.inc"),
            "[core]\n\tsshCommand = ssh -i /k/work\n",
        )
        .unwrap();
        if let Some(own) = own {
            std::fs::write(at.join(".gitconfig"), own).unwrap();
        }
        if linked {
            std::os::unix::fs::symlink(".config/git/config", at.join(".gitconfig")).unwrap();
        }

        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "an_app_level_save_with_home_moved", "--ignored"])
            .env("HOME", at)
            .env_remove("XDG_CONFIG_HOME")
            .env_remove("GIT_CONFIG_GLOBAL")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("CORAL_TEST_HOME_MOVED", outcome)
            .output()
            .unwrap();

        let said = String::from_utf8_lossy(&out.stdout);
        assert!(
            out.status.success() && said.contains("1 passed"),
            "{outcome}: {said}"
        );
        let written = if own.is_some() {
            ".gitconfig"
        } else {
            ".config/git/config"
        };
        let now = std::fs::read_to_string(at.join(written)).unwrap();
        assert_eq!(
            now == own.unwrap_or(xdg),
            outcome == "refused",
            "{outcome}: {now}"
        );
    }
}

/// The save [`an_app_level_save_is_refused_where_git_reads_the_xdg_file_ahead_of_it`] makes,
/// in a process of its own with `HOME` moved: the user's own configuration is reached no other
/// way from a test.
#[test]
#[ignore = "run with HOME moved, by the test above"]
fn an_app_level_save_with_home_moved() {
    let Ok(outcome) = std::env::var("CORAL_TEST_HOME_MOVED") else {
        return;
    };
    let repo = fixture();
    let saved = run(async {
        let (runner, loc) = located(&repo).await;
        let config = SshConfig {
            use_agent: outcome == "cleared",
            private_key: "/k/personal".to_owned(),
            public_key: String::new(),
            command: None,
            credential_helper: "cache".to_owned(),
        };
        loc.set_ssh_global(&runner, AppConfig(None), &config).await
    });
    match saved {
        Err(refused) => assert!(
            outcome == "refused" && refused.to_string().contains("work.inc"),
            "{refused}"
        ),
        Ok(()) => assert_ne!(outcome, "refused"),
    }
}

#[test]
fn using_the_agent_says_nothing_rather_than_saying_something_empty() {
    // An empty `core.sshCommand` still shadows whatever the user configured by hand, so the
    // agent case has to unset the key rather than write a blank one.
    let repo = fixture();
    let app = tempfile::NamedTempFile::new().unwrap();
    let at = AppConfig(Some(app.path()));

    run(async {
        let (runner, loc) = located(&repo).await;
        loc.set_ssh_global(
            &runner,
            at,
            &SshConfig {
                use_agent: true,
                private_key: "/keys/ignored".to_owned(),
                ..SshConfig::default()
            },
        )
        .await
        .unwrap();

        let scopes = loc.ssh_scopes(&runner, at).await.unwrap();
        assert!(scopes.global.use_agent);
        assert_eq!(scopes.global.command, None, "no command is written at all");
        assert_eq!(scopes.global.private_key, "");
    });
}

#[test]
fn one_repository_can_use_the_agent_where_every_other_is_pinned() {
    // Ticking "the agent" here used to clear the override, and the repository went on
    // inheriting the app's key under a pane that said it used the agent.
    let repo = fixture();
    let app = tempfile::NamedTempFile::new().unwrap();
    let at = AppConfig(Some(app.path()));

    run(async {
        let (runner, loc) = located(&repo).await;
        loc.set_ssh_global(
            &runner,
            at,
            &SshConfig {
                use_agent: false,
                private_key: "/keys/app".to_owned(),
                ..SshConfig::default()
            },
        )
        .await
        .unwrap();

        loc.set_ssh_local(
            &runner,
            &SshOverrides {
                signs_in: SignsIn::Agent,
                ..SshOverrides::default()
            },
        )
        .await
        .unwrap();
        let scopes = loc.ssh_scopes(&runner, at).await.unwrap();
        assert!(scopes.effective.use_agent, "{:?}", scopes.effective);
        assert_eq!(scopes.effective.private_key, "");
        assert_eq!(
            scopes.local.signs_in,
            SignsIn::Agent,
            "read back as the agent, here"
        );
        assert!(!scopes.local.is_empty(), "an override, not inheriting");
        assert_eq!(
            scopes.global.private_key, "/keys/app",
            "every other repository"
        );

        // And clearing it inherits the pin again.
        loc.set_ssh_local(&runner, &SshOverrides::default())
            .await
            .unwrap();
        let scopes = loc.ssh_scopes(&runner, at).await.unwrap();
        assert_eq!(scopes.effective.private_key, "/keys/app");
        assert!(scopes.local.is_empty());
    });

    let listed = repo.git(["config", "--local", "--list"]);
    assert!(
        !listed.contains("core.sshcommand"),
        "cleared, not blank: {listed}"
    );
}

#[test]
fn a_profile_that_named_a_key_beside_the_agent_reads_as_the_agent() {
    // 1.9.5 could save both; the agent won.
    let both: SshOverrides = serde_json::from_str(
        r#"{"privateKey":"/keys/ignored","useAgent":true,"publicKey":null,"credentialHelper":null}"#,
    )
    .unwrap();
    assert_eq!(both.signs_in, SignsIn::Agent);
}

#[test]
fn a_profile_saved_now_reads_back_as_it_was() {
    let saved = SshOverrides {
        signs_in: SignsIn::Command {
            command: "ssh -p 2222".to_owned(),
        },
        public_key: None,
        credential_helper: Some("store".to_owned()),
    };
    let text = serde_json::to_string(&saved).unwrap();
    assert_eq!(serde_json::from_str::<SshOverrides>(&text).unwrap(), saved);
}

#[test]
fn a_profile_saved_before_the_agent_choice_still_reads() {
    // profiles.json written by 1.9.4 has no `useAgent`.
    let old: SshOverrides = serde_json::from_str(
        r#"{"privateKey":"/keys/work","publicKey":null,"credentialHelper":null}"#,
    )
    .unwrap();
    assert_eq!(old.key(), Some("/keys/work"));
}

#[test]
fn an_ssh_command_coral_was_started_with_is_reported() {
    // git reads `GIT_SSH_COMMAND` before either level, and `GIT_SSH` after both.
    assert_eq!(inherited(None, None), None);
    assert_eq!(
        inherited(
            Some("ssh -i /keys/env".into()),
            Some("/usr/bin/plink".into())
        ),
        Some(InheritedSsh::Command {
            command: "ssh -i /keys/env".to_owned()
        }),
        "the command wins over the program, as it does in git"
    );
    assert_eq!(
        inherited(None, Some("/usr/bin/plink".into())),
        Some(InheritedSsh::Program {
            program: "/usr/bin/plink".to_owned()
        })
    );
}

#[test]
fn what_git_runs_follows_git_s_own_order() {
    use coral_core::ssh::SshScopes;
    let pinned = SshScopes {
        effective: SshConfig {
            command: Some(command_for("/keys/app")),
            ..SshConfig::default()
        },
        ..SshScopes::default()
    };
    assert_eq!(pinned.runs(), command_for("/keys/app"));
    let overridden = SshScopes {
        inherited: Some(InheritedSsh::Command {
            command: "ssh -i /keys/env".to_owned(),
        }),
        ..pinned.clone()
    };
    assert_eq!(overridden.runs(), "ssh -i /keys/env");
    let program_under_a_pin = SshScopes {
        inherited: Some(InheritedSsh::Program {
            program: "/usr/bin/plink".to_owned(),
        }),
        ..pinned
    };
    assert_eq!(program_under_a_pin.runs(), command_for("/keys/app"));
    let program_alone = SshScopes {
        inherited: Some(InheritedSsh::Program {
            program: "/usr/bin/plink".to_owned(),
        }),
        ..SshScopes::default()
    };
    // A shell line, as every other answer is: git runs GIT_SSH without a shell, and the key
    // test hands this to one, which split PuTTY's usual C:\Program Files path at the space.
    assert_eq!(program_alone.runs(), "'/usr/bin/plink'");
    let program_with_a_space = SshScopes {
        inherited: Some(InheritedSsh::Program {
            program: r"C:\Program Files\PuTTY\plink.exe".to_owned(),
        }),
        ..SshScopes::default()
    };
    assert_eq!(
        program_with_a_space.runs(),
        r"'C:\Program Files\PuTTY\plink.exe'"
    );
    assert_eq!(SshScopes::default().runs(), "ssh");
}

#[test]
fn the_settings_are_written_where_git_itself_reads_them() {
    // Not a private store: the point of using git's own configuration is that the command line
    // beside Coral behaves the same way.
    let repo = fixture();
    let app = tempfile::NamedTempFile::new().unwrap();

    run(async {
        let (runner, loc) = located(&repo).await;
        loc.set_ssh_local(
            &runner,
            &SshOverrides {
                signs_in: SignsIn::Key {
                    path: "/keys/only-here".to_owned(),
                },
                public_key: None,
                credential_helper: None,
            },
        )
        .await
        .unwrap();
        let _ = &app;
    });

    let configured = repo.git(["config", "--local", "--get", "core.sshCommand"]);
    assert!(configured.contains("/keys/only-here"), "{configured}");
    assert!(configured.contains("IdentitiesOnly=yes"), "{configured}");
}

/// What ssh itself resolves the identity list to, without connecting to anything.
///
/// `ssh -G` prints the fully resolved configuration for a host — every `Host` block and every
/// `Include` already applied — and exits. That makes the one thing this module has to get
/// right testable with no server, no network and no real key: which identities end up in the
/// list, and how many.
///
/// Run through a shell, because that is how git invokes `core.sshCommand`: it hands the string
/// to a shell and appends the host and the remote command to it.
#[cfg(unix)]
fn resolved_identities(command: &str, host: &str) -> Vec<String> {
    let out = std::process::Command::new("sh")
        .arg("-c")
        .arg(format!("{command} -G {host}"))
        .output()
        .expect("run ssh -G");
    assert!(
        out.status.success(),
        "ssh -G failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| line.strip_prefix("identityfile "))
        .map(|path| path.trim().to_owned())
        .collect()
}

/// A generated key pair, and the path to its private half.
///
/// Generated rather than checked in. A private key in a repository is a private key on the
/// internet, however clearly it is labelled a fixture.
#[cfg(unix)]
fn dummy_key(at: &std::path::Path) -> String {
    let out = std::process::Command::new("ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", "", "-C", "coral-fixture", "-f"])
        .arg(at)
        .output()
        .expect("run ssh-keygen");
    assert!(
        out.status.success(),
        "ssh-keygen: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    at.display().to_string()
}

/// An ssh config pinning one key for one host, which is what anybody with two accounts on the
/// same host ends up writing.
///
/// Passed with `-F` rather than placed in a home directory: ssh takes the path of the user's
/// own config from the passwd entry and not from `$HOME`, so a test cannot move it. `-F` is
/// the same file at the same level, which is what makes it a fair stand-in.
#[cfg(unix)]
fn a_config_that_pins(dir: &std::path::Path, key: &str, host: &str) -> String {
    let at = dir.join("config");
    std::fs::write(
        &at,
        format!(
            "Host {host}\n    HostName {host}\n    User git\n    IdentityFile {key}\n    \
             IdentitiesOnly yes\n"
        ),
    )
    .unwrap();
    at.display().to_string()
}

#[cfg(unix)]
#[test]
fn a_pinned_key_is_the_only_key_even_where_the_user_has_pinned_another() {
    // The bug this exists for. `-i` and a `Host` block's `IdentityFile` do not compete: they
    // accumulate into one list, and `IdentitiesOnly=yes` only restricts ssh to that list, which
    // by then holds both. Whichever the agent happens to hold first is offered first, so the
    // pin authenticates as the other account, silently.
    let dir = tempfile::tempdir().unwrap();
    let theirs = dummy_key(&dir.path().join("theirs"));
    let chosen = dummy_key(&dir.path().join("chosen"));
    let host = "git.example.test";
    let theirs_config = a_config_that_pins(dir.path(), &theirs, host);

    let alone = resolved_identities(&format!("ssh -F {theirs_config}"), host);
    assert_eq!(alone, vec![theirs.clone()], "the config on its own");

    // What Coral used to write. Both survive, which is the whole fault.
    let hazard = format!("ssh -F {theirs_config} -i '{chosen}' -o IdentitiesOnly=yes");
    let both = resolved_identities(&hazard, host);
    assert!(
        both.contains(&theirs) && both.contains(&chosen),
        "without -F none the config's key stays in the list: {both:?}"
    );

    // What Coral writes now, with the user's config in play exactly as it would be.
    let pinned = command_for(&chosen).replacen("ssh ", &format!("ssh -F {theirs_config} "), 1);
    assert_eq!(
        resolved_identities(&pinned, host),
        vec![chosen],
        "a pinned key must be the only identity ssh will offer"
    );
}

#[cfg(unix)]
#[test]
fn the_agent_default_leaves_the_user_config_entirely_alone() {
    // The price of pinning is that `~/.ssh/config` is not read at all, so it must be paid only
    // by somebody who actually pinned one. The default writes no command, and this is what says
    // their ProxyJump, their port and their aliases still apply.
    let dir = tempfile::tempdir().unwrap();
    let theirs = dummy_key(&dir.path().join("theirs"));
    let host = "git.example.test";
    let theirs_config = a_config_that_pins(dir.path(), &theirs, host);

    let identities = resolved_identities(&format!("ssh -F {theirs_config}"), host);
    assert_eq!(identities, vec![theirs]);

    // And the rest of the block is honoured, which is the part a pin gives up.
    let out = std::process::Command::new("sh")
        .arg("-c")
        .arg(format!("ssh -F {theirs_config} -G {host}"))
        .output()
        .unwrap();
    let resolved = String::from_utf8_lossy(&out.stdout);
    assert!(resolved.contains("user git"), "{resolved}");
}

/// A stand-in for ssh, named `ssh` so the test logs through it: it writes one of the logs
/// captured from a real sshd to the file `-E` names, then serves the repository on this
/// machine, or fails the way that server did.
#[cfg(unix)]
fn fake_ssh(dir: &Path, log: &str, fails: Option<&str>) -> String {
    use coral_core::testutil::executable;
    let fixture = format!(
        "{}/tests/fixtures/sshlog/{log}.log",
        env!("CARGO_MANIFEST_DIR")
    );
    let ending = match fails {
        Some(said) => format!("echo '{said}' >&2; exit 128"),
        None => "exec sh -c \"$*\"".to_owned(),
    };
    let script = format!(
        "#!/bin/sh\nlog=\nwhile [ $# -gt 0 ]; do\n  case \"$1\" in\n    -E) log=$2; shift 2 ;;\n    \
         -o|-p|-i|-F|-l) shift 2 ;;\n    -*) shift ;;\n    *) break ;;\n  esac\ndone\nshift\n\
         [ -n \"$log\" ] && cat '{fixture}' >> \"$log\"\n{ending}\n"
    );
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let ssh = bin.join("ssh");
    executable(&ssh, script);
    ssh.display().to_string()
}

#[cfg(unix)]
/// A repository whose `origin` is a bare one on this machine, reached by an ssh URL.
fn served() -> (TestRepo, tempfile::TempDir) {
    let repo = fixture();
    let bare = tempfile::tempdir().unwrap();
    let at = bare.path().join("project.git");
    repo.git(["clone", "-q", "--bare", ".", at.to_str().unwrap()]);
    repo.git([
        "remote",
        "add",
        "origin",
        &format!("ssh://git@example.invalid{}", at.display()),
    ]);
    (repo, bare)
}

async fn origin(loc: &RepoLocation, runner: &GitRunner) -> coral_core::remote::Remote {
    loc.remotes(runner)
        .await
        .unwrap()
        .into_iter()
        .find(|r| r.name == "origin")
        .unwrap()
}

/// Whether git would run an ssh named in this process's environment over any configuration.
///
/// The tests that try the key "as configured" stand aside then: that would be the developer's
/// own command, and their own keys, which no test is to use.
fn ssh_from_the_environment() -> bool {
    let set = ["GIT_SSH_COMMAND", "GIT_SSH"]
        .iter()
        .any(|v| std::env::var_os(v).is_some());
    if set {
        eprintln!("skipped: GIT_SSH_COMMAND or GIT_SSH is set, and would be what is tried");
    }
    set
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_key_that_reads_the_repository_says_so_and_which_key_it_was() {
    if ssh_from_the_environment() {
        return;
    }
    let (repo, bare) = served();
    let fake = fake_ssh(bare.path(), "pinned", None);
    repo.git(["config", "core.sshCommand", &fake]);
    let (runner, loc) = located(&repo).await;
    let remote = origin(&loc, &runner).await;
    let scopes = loc.ssh_scopes(&runner, AppConfig::default()).await.unwrap();
    assert_eq!(scopes.remotes, ["origin"]);

    let test = loc
        .test_ssh(&runner, &remote, &KeyToTry::AsConfigured)
        .await
        .unwrap();
    assert_eq!(
        test.command, fake,
        "what was configured, before Coral asked it to log"
    );
    assert_eq!(
        test.verdict,
        SshVerdict::Reads {
            head: Some("main".to_owned())
        }
    );
    assert_eq!(test.connections.len(), 1);
    let SshOutcome::SignedIn { key } = &test.connections[0].outcome else {
        panic!("{:?}", test.connections)
    };
    assert_eq!(key.name, "/FIX/keys/bob");
    assert_eq!(test.detail, "");
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn signed_in_as_an_account_that_cannot_read_it_is_the_wrong_key() {
    if ssh_from_the_environment() {
        return;
    }
    let (repo, bare) = served();
    let fake = fake_ssh(
        bare.path(),
        "pinned-wrong",
        Some("ERROR: The project you were looking for could not be found."),
    );
    repo.git(["config", "core.sshCommand", &fake]);
    let (runner, loc) = located(&repo).await;
    let remote = origin(&loc, &runner).await;

    let test = loc
        .test_ssh(&runner, &remote, &KeyToTry::AsConfigured)
        .await
        .unwrap();
    assert_eq!(test.verdict, SshVerdict::CannotRead);
    assert!(
        test.detail.contains("could not be found"),
        "{}",
        test.detail
    );
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_key_the_server_refuses_is_refused() {
    if ssh_from_the_environment() {
        return;
    }
    let (repo, bare) = served();
    let fake = fake_ssh(
        bare.path(),
        "refused",
        Some("git@example.invalid: Permission denied (publickey)."),
    );
    repo.git(["config", "core.sshCommand", &fake]);
    let (runner, loc) = located(&repo).await;
    let remote = origin(&loc, &runner).await;

    let test = loc
        .test_ssh(&runner, &remote, &KeyToTry::AsConfigured)
        .await
        .unwrap();
    assert_eq!(test.verdict, SshVerdict::Refused);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_remote_that_is_not_reached_over_ssh_has_no_key_to_try() {
    let repo = fixture();
    let elsewhere = tempfile::tempdir().unwrap();
    repo.git([
        "remote",
        "add",
        "origin",
        elsewhere.path().to_str().unwrap(),
    ]);
    let (runner, loc) = located(&repo).await;
    let remote = origin(&loc, &runner).await;
    let test = loc
        .test_ssh(&runner, &remote, &KeyToTry::Agent)
        .await
        .unwrap();
    assert_eq!(test.verdict, SshVerdict::NotSsh);
    assert_eq!(test.connections, Vec::new());
    let scopes = loc.ssh_scopes(&runner, AppConfig::default()).await.unwrap();
    assert_eq!(
        scopes.remotes,
        Vec::<String>::new(),
        "nothing here to try a key on"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_key_tried_against_a_host_that_does_not_answer_never_gets_to_offer_it() {
    // The system's own ssh, pinned to a key that does not exist and nothing of the user's,
    // against a port on loopback that refuses: no server and no network.
    let has_ssh = std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join("ssh").is_file()));
    if !has_ssh {
        return;
    }
    let repo = fixture();
    repo.git([
        "remote",
        "add",
        "origin",
        "ssh://git@127.0.0.1:1/project.git",
    ]);
    let (runner, loc) = located(&repo).await;
    let remote = origin(&loc, &runner).await;
    let test = loc
        .test_ssh(
            &runner,
            &remote,
            &KeyToTry::Key {
                path: "/nonexistent/key".to_owned(),
            },
        )
        .await
        .unwrap();
    assert_eq!(test.verdict, SshVerdict::NoConnection);
    assert!(
        test.command.contains("/nonexistent/key"),
        "{}",
        test.command
    );
    assert_eq!(test.connections.len(), 1);
}

#[test]
fn what_a_command_amounts_to() {
    use coral_core::ssh::signs_in;
    let key = |path: &str| SignsIn::Key {
        path: path.to_owned(),
    };
    let own = |command: &str| SignsIn::Command {
        command: command.to_owned(),
    };
    assert_eq!(signs_in(None), SignsIn::Inherit);
    assert_eq!(signs_in(Some("ssh")), SignsIn::Agent);
    assert_eq!(signs_in(Some(&command_for("/keys/a b"))), key("/keys/a b"));
    assert_eq!(signs_in(Some(&command_for("/keys/a;b"))), key("/keys/a;b"));
    // Read back trimmed, Coral's own pin of a name with a space at its end was not its pin.
    assert_eq!(
        signs_in(Some(&command_for("/keys/edge "))),
        key("/keys/edge ")
    );
    // Only Coral's own pin is a key. Anything less lets `~/.ssh/config` or the agent offer
    // another key first, which a test of the key alone would not show; anything the shell
    // reads more into is not the path it seems to name.
    for written in [
        "  ",
        "ssh -i /keys/old -o IdentitiesOnly=yes",
        "ssh -i /keys/old",
        "ssh -i/keys/run-on",
        "ssh -F none -i /k;touch${IFS}x -o IdentitiesOnly=yes",
        "ssh -F none -i `whoami` -o IdentitiesOnly=yes",
        "ssh -F none -i $HOME/k -o IdentitiesOnly=yes",
        "ssh -o ServerAliveInterval=30",
        "ssh -F none",
        "ssh -i /keys/a -p 2222",
        "ssh -i /keys/a -i /keys/b",
        "ssh -F ~/.ssh/work_config -i /keys/a",
        "plink -batch",
        "/usr/bin/ssh",
    ] {
        assert_eq!(signs_in(Some(written)), own(written), "{written}");
    }
}

#[test]
fn a_command_written_by_hand_that_names_no_key_is_its_own_not_the_agent() {
    let repo = fixture();
    repo.git(["config", "core.sshCommand", "ssh -o ServerAliveInterval=30"]);
    run(async {
        let (runner, loc) = located(&repo).await;
        let scopes = loc.ssh_scopes(&runner, AppConfig::default()).await.unwrap();
        assert_eq!(
            scopes.local.signs_in,
            SignsIn::Command {
                command: "ssh -o ServerAliveInterval=30".to_owned()
            }
        );
        assert!(!scopes.effective.use_agent, "{:?}", scopes.effective);
        assert_eq!(scopes.effective.private_key, "");
        if !ssh_from_the_environment() {
            assert_eq!(scopes.runs(), "ssh -o ServerAliveInterval=30");
        }
    });
}

/// git runs whatever `core.sshCommand` says, even nothing: set but empty, every fetch over
/// ssh failed while the pane said the agent signed in and its test ran a plain `ssh`.
#[test]
fn an_empty_ssh_command_is_what_git_runs_until_it_is_replaced() {
    let repo = fixture();
    repo.git(["config", "core.sshCommand", ""]);
    run(async {
        let (runner, loc) = located(&repo).await;
        let scopes = loc.ssh_scopes(&runner, AppConfig::default()).await.unwrap();
        if ssh_from_the_environment() {
            return;
        }
        assert_eq!(
            scopes.local.signs_in,
            SignsIn::Command {
                command: String::new()
            }
        );
        assert!(!scopes.effective.use_agent, "{:?}", scopes.effective);
        assert_eq!(scopes.runs(), "");

        loc.set_ssh_local(&runner, &SshOverrides::default())
            .await
            .unwrap();
    });
    let unset = repo
        .command(["config", "--local", "--get", "core.sshCommand"])
        .status()
        .unwrap();
    assert_eq!(unset.code(), Some(1), "inheriting says nothing");
}

/// A test of the key alone passed where the repository's own `ssh -i K` offered another key
/// first: the pane named the key, and the test ran Coral's pin of it instead.
#[test]
fn a_pin_short_of_corals_own_is_tested_as_it_is_written() {
    let repo = fixture();
    let written = "ssh -i /keys/old -o IdentitiesOnly=yes";
    repo.git(["config", "core.sshCommand", written]);
    run(async {
        let (runner, loc) = located(&repo).await;
        let scopes = loc.ssh_scopes(&runner, AppConfig::default()).await.unwrap();
        if ssh_from_the_environment() {
            return;
        }
        assert_eq!(scopes.effective.private_key, "", "{:?}", scopes.effective);
        assert_eq!(scopes.runs(), written);
    });
}

#[test]
fn saving_another_setting_keeps_a_command_written_by_hand() {
    // The form sends back what it read; written out again in Coral's words, a hand-written
    // command became a plain `ssh` and an older pin became a newer one.
    for written in [
        "ssh -o ServerAliveInterval=30",
        "ssh -i /keys/old -o IdentitiesOnly=yes",
    ] {
        let repo = fixture();
        repo.git(["config", "core.sshCommand", written]);
        run(async {
            let (runner, loc) = located(&repo).await;
            let read = loc.ssh_scopes(&runner, AppConfig::default()).await.unwrap();
            loc.set_ssh_local(
                &runner,
                &SshOverrides {
                    credential_helper: Some("store".to_owned()),
                    ..read.local
                },
            )
            .await
            .unwrap();
        });
        assert_eq!(
            repo.git(["config", "--local", "--get", "core.sshCommand"]),
            written
        );
        assert_eq!(
            repo.git(["config", "--local", "--get", "credential.helper"]),
            "store"
        );
    }
}

#[test]
fn choosing_the_agent_over_a_command_written_by_hand_replaces_it() {
    let repo = fixture();
    repo.git(["config", "core.sshCommand", "ssh -o ServerAliveInterval=30"]);
    run(async {
        let (runner, loc) = located(&repo).await;
        loc.set_ssh_local(
            &runner,
            &SshOverrides {
                signs_in: SignsIn::Agent,
                ..SshOverrides::default()
            },
        )
        .await
        .unwrap();
    });
    assert_eq!(
        repo.git(["config", "--local", "--get", "core.sshCommand"]),
        "ssh"
    );
}

#[test]
fn the_app_level_keeps_a_command_of_the_users_own() {
    let repo = fixture();
    let app = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(
        app.path(),
        "[core]\n\tsshCommand = ssh -o ServerAliveInterval=30\n",
    )
    .unwrap();
    let at = AppConfig(Some(app.path()));
    run(async {
        let (runner, loc) = located(&repo).await;
        let scopes = loc.ssh_scopes(&runner, at).await.unwrap();
        assert!(
            !scopes.global.use_agent,
            "not the agent: {:?}",
            scopes.global
        );
        assert_eq!(scopes.global.private_key, "");
        loc.set_ssh_global(
            &runner,
            at,
            &SshConfig {
                credential_helper: "store".to_owned(),
                ..scopes.global
            },
        )
        .await
        .unwrap();
        let scopes = loc.ssh_scopes(&runner, at).await.unwrap();
        assert_eq!(
            scopes.global.command.as_deref(),
            Some("ssh -o ServerAliveInterval=30")
        );
        assert_eq!(scopes.global.credential_helper, "store");
    });
}

/// The form sends back the command it read, and one changed since in a terminal was put back
/// as it had been, or set again after being unset, by a save of something else.
#[test]
fn a_command_changed_since_the_form_read_it_is_not_put_back() {
    for since in [Some("ssh -o ServerAliveInterval=60"), None] {
        let repo = fixture();
        repo.git(["config", "core.sshCommand", "ssh -o ServerAliveInterval=30"]);
        let app = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(
            app.path(),
            "[core]\n\tsshCommand = ssh -o ServerAliveInterval=30\n",
        )
        .unwrap();
        let at = AppConfig(Some(app.path()));
        let read = run(async {
            let (runner, loc) = located(&repo).await;
            loc.ssh_scopes(&runner, at).await.unwrap()
        });
        if let Some(command) = since {
            repo.git(["config", "core.sshCommand", command]);
            let file = format!("[core]\n\tsshCommand = {command}\n");
            std::fs::write(app.path(), file).unwrap();
        } else {
            repo.git(["config", "--unset", "core.sshCommand"]);
            std::fs::write(app.path(), "").unwrap();
        }

        run(async {
            let (runner, loc) = located(&repo).await;
            loc.set_ssh_local(
                &runner,
                &SshOverrides {
                    credential_helper: Some("store".to_owned()),
                    ..read.local
                },
            )
            .await
            .unwrap();
            loc.set_ssh_global(
                &runner,
                at,
                &SshConfig {
                    credential_helper: "store".to_owned(),
                    ..read.global
                },
            )
            .await
            .unwrap();
        });

        let local = repo
            .command(["config", "--local", "--get", "core.sshCommand"])
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&local.stdout).trim(),
            since.unwrap_or_default(),
            "this repository, {since:?}"
        );
        let file = std::fs::read_to_string(app.path()).unwrap();
        assert_eq!(
            file.contains("sshCommand"),
            since.is_some(),
            "every repository, {since:?}: {file}"
        );
        if let Some(command) = since {
            assert!(file.contains(command), "{file}");
        }
    }
}

/// The app level is every repository's. Read with its includes, git took an `includeIf` for
/// the repository open as the app level's own, and a save wrote that one repository's
/// command into the file every other repository reads.
#[test]
fn a_command_included_only_for_this_repository_is_not_the_app_levels() {
    let repo = fixture();
    let dir = tempfile::tempdir().unwrap();
    let included = dir.path().join("ssh.inc");
    std::fs::write(
        &included,
        "[core]\n\tsshCommand = ssh -o ServerAliveInterval=30\n",
    )
    .unwrap();
    let app = dir.path().join("app.gitconfig");
    // A pattern ending in `/` matches everything under it, `.git` included.
    std::fs::write(
        &app,
        format!(
            "[includeIf \"gitdir:{}/\"]\n\tpath = {}\n",
            gitdir_of(repo.path()),
            in_config(&included)
        ),
    )
    .unwrap();
    let at = AppConfig(Some(&app));
    run(async {
        let (runner, loc) = located(&repo).await;
        let scopes = loc.ssh_scopes(&runner, at).await.unwrap();
        assert_eq!(scopes.global.command, None, "{:?}", scopes.global);
    });
}

/// Set to nothing at the app level is a command git runs and fails on, not the agent: it read
/// the same as nothing set, so the form could not send it back, and any save unset it.
#[test]
fn the_app_levels_command_set_to_nothing_is_kept_by_a_save() {
    let repo = fixture();
    let app = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(app.path(), "[core]\n\tsshCommand =\n").unwrap();
    let at = AppConfig(Some(app.path()));
    run(async {
        let (runner, loc) = located(&repo).await;
        let read = loc.ssh_scopes(&runner, at).await.unwrap().global;
        assert!(!read.use_agent, "{read:?}");
        assert_eq!(read.command.as_deref(), Some(""));
        loc.set_ssh_global(
            &runner,
            at,
            &SshConfig {
                credential_helper: "store".to_owned(),
                ..read
            },
        )
        .await
        .unwrap();
        let after = loc.ssh_scopes(&runner, at).await.unwrap().global;
        assert_eq!(after.command.as_deref(), Some(""), "{after:?}");
    });
}

/// A plain `ssh` at the app level reads as the agent, and the agent saves as nothing: a save
/// for any reason unset a command written over a system-wide one.
#[test]
fn the_app_levels_plain_ssh_stays_when_the_agent_is_saved() {
    let repo = fixture();
    let app = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(app.path(), "[core]\n\tsshCommand = ssh\n").unwrap();
    let at = AppConfig(Some(app.path()));
    run(async {
        let (runner, loc) = located(&repo).await;
        let scopes = loc.ssh_scopes(&runner, at).await.unwrap();
        assert!(scopes.global.use_agent, "{:?}", scopes.global);
        loc.set_ssh_global(
            &runner,
            at,
            &SshConfig {
                credential_helper: "store".to_owned(),
                ..scopes.global
            },
        )
        .await
        .unwrap();
    });
    let file = std::fs::read_to_string(app.path()).unwrap();
    assert!(file.contains("sshCommand = ssh\n"), "{file}");
}

/// The form sends back the command it read; with the key field cleared, that command was
/// Coral's pin of the key, and saving kept it.
#[test]
fn clearing_the_app_levels_key_unpins_it() {
    let repo = fixture();
    let app = tempfile::NamedTempFile::new().unwrap();
    let at = AppConfig(Some(app.path()));
    run(async {
        let (runner, loc) = located(&repo).await;
        loc.set_ssh_global(
            &runner,
            at,
            &SshConfig {
                use_agent: false,
                private_key: "/keys/app".to_owned(),
                ..SshConfig::default()
            },
        )
        .await
        .unwrap();
        let read = loc.ssh_scopes(&runner, at).await.unwrap().global;
        assert_eq!(read.private_key, "/keys/app");

        loc.set_ssh_global(
            &runner,
            at,
            &SshConfig {
                private_key: String::new(),
                ..read
            },
        )
        .await
        .unwrap();

        let after = loc.ssh_scopes(&runner, at).await.unwrap().global;
        assert_eq!(after.command, None, "{after:?}");
        assert!(after.use_agent);
    });
}

/// A URL is handed to `ls-remote` after `--end-of-options`: one that starts with a dash is
/// otherwise an option, and `--upload-pack` runs what follows it through the shell.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_remote_url_that_starts_with_a_dash_is_not_read_as_an_option() {
    let repo = TestRepo::new().write("a.txt", "a").commit("first");
    repo.git([
        "config",
        "remote.odd.url",
        "--upload-pack=touch${IFS}ran;:x",
    ]);
    let (runner, loc) = located(&repo).await;
    let remote = loc
        .remotes(&runner)
        .await
        .unwrap()
        .into_iter()
        .find(|r| r.name == "odd")
        .unwrap();

    let _ = loc.test_ssh(&runner, &remote, &KeyToTry::Agent).await;

    assert!(
        !repo.path().join("ran").exists(),
        "the URL ran as a command"
    );
}

/// A command in a file the app level includes, as a split dotfile setup keeps one, is the app
/// level's: read alone, the file said nothing, the key test ran a bare `ssh`, and git ran the
/// included command.
#[test]
fn a_command_in_a_file_the_app_level_includes_is_the_app_levels() {
    let repo = fixture();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("ssh.inc"),
        "[core]\n\tsshCommand = ssh -o ServerAliveInterval=30\n",
    )
    .unwrap();
    let app = dir.path().join("app.gitconfig");
    std::fs::write(&app, "[include]\n\tpath = ssh.inc\n").unwrap();
    let at = AppConfig(Some(&app));
    run(async {
        let (runner, loc) = located(&repo).await;
        let scopes = loc.ssh_scopes(&runner, at).await.unwrap();
        assert_eq!(
            scopes.global.command.as_deref(),
            Some("ssh -o ServerAliveInterval=30")
        );
    });
}

/// The same for the repository's own file, which was read as setting nothing and labelled as
/// what every repository uses.
#[test]
fn a_command_in_a_file_the_repository_includes_is_the_repositorys() {
    let repo = fixture();
    let dir = tempfile::tempdir().unwrap();
    let included = dir.path().join("ssh.inc");
    std::fs::write(&included, "[core]\n\tsshCommand = work-ssh\n").unwrap();
    repo.git(["config", "include.path", included.to_str().unwrap()]);
    let app = dir.path().join("app.gitconfig");
    std::fs::write(&app, "").unwrap();
    run(async {
        let (runner, loc) = located(&repo).await;
        let scopes = loc
            .ssh_scopes(&runner, AppConfig(Some(&app)))
            .await
            .unwrap();
        assert_eq!(
            scopes.local.signs_in,
            SignsIn::Command {
                command: "work-ssh".to_owned()
            }
        );
    });
}

fn helpers_in(file: &Path) -> Vec<String> {
    let out = std::process::Command::new("git")
        .args(["config", "--file"])
        .arg(file)
        .args(["--get-all", "credential.helper"])
        .output()
        .unwrap();
    String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect()
}

/// `credential.helper` is a list git asks in turn, and an empty entry clears the ones above
/// it, as Git Credential Manager writes it; a save of the key made it its last entry alone.
#[test]
fn a_save_of_the_app_level_keeps_every_credential_helper_it_lists() {
    let repo = fixture();
    let app = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(
        app.path(),
        "[credential]\n\thelper =\n\thelper = /opt/gcm/git-credential-manager\n",
    )
    .unwrap();
    let at = AppConfig(Some(app.path()));
    run(async {
        let (runner, loc) = located(&repo).await;
        let scopes = loc.ssh_scopes(&runner, at).await.unwrap();
        loc.set_ssh_global(
            &runner,
            at,
            &SshConfig {
                use_agent: false,
                private_key: "/keys/work".to_owned(),
                ..scopes.global
            },
        )
        .await
        .unwrap();
    });
    assert_eq!(
        helpers_in(app.path()),
        ["", "/opt/gcm/git-credential-manager"]
    );
}

#[test]
fn a_save_of_the_repository_keeps_every_credential_helper_it_lists() {
    let repo = fixture();
    repo.git([
        "config",
        "--add",
        "credential.helper",
        "cache --timeout=3600",
    ]);
    repo.git(["config", "--add", "credential.helper", "store"]);
    run(async {
        let (runner, loc) = located(&repo).await;
        let read = loc.ssh_scopes(&runner, AppConfig::default()).await.unwrap();
        loc.set_ssh_local(
            &runner,
            &SshOverrides {
                signs_in: SignsIn::Key {
                    path: "/keys/work".to_owned(),
                },
                ..read.local
            },
        )
        .await
        .unwrap();
    });
    assert_eq!(
        helpers_in(&repo.path().join(".git/config")),
        ["cache --timeout=3600", "store"]
    );
}

/// A helper added in a terminal since the form was read comes after the one it showed: the
/// change went in place of the newer one, and the one the user replaced stayed.
#[test]
fn a_helper_changed_in_the_form_replaces_the_one_it_read_not_one_added_since() {
    let repo = fixture();
    repo.git(["config", "--local", "credential.helper", "store"]);
    run(async {
        let (runner, loc) = located(&repo).await;
        let read = loc
            .ssh_scopes(&runner, AppConfig::default())
            .await
            .unwrap()
            .local;
        repo.git(["config", "--local", "--add", "credential.helper", "cache"]);
        let edited = SshOverrides {
            credential_helper: Some("manager".to_owned()),
            ..read.clone()
        };
        loc.edit_ssh_local(&runner, &read, &edited).await.unwrap();
    });
    assert_eq!(
        helpers_in(&repo.path().join(".git/config")),
        ["manager", "cache"]
    );
}

/// A form that showed no helper replaces none: one a terminal added since it was read is the
/// newer word, and the helper typed into the form went in its place.
#[test]
fn a_helper_typed_where_the_form_showed_none_keeps_one_added_since() {
    let repo = fixture();
    run(async {
        let (runner, loc) = located(&repo).await;
        let read = loc
            .ssh_scopes(&runner, AppConfig::default())
            .await
            .unwrap()
            .local;
        repo.git(["config", "--local", "credential.helper", "cache"]);
        let edited = SshOverrides {
            credential_helper: Some("store".to_owned()),
            ..read.clone()
        };
        loc.edit_ssh_local(&runner, &read, &edited).await.unwrap();
    });
    assert_eq!(
        helpers_in(&repo.path().join(".git/config")),
        ["cache", "store"]
    );
}

/// Emptied in the repository's form, the helper follows the app level: every entry goes, the
/// empty one ahead of the rest too, which still turned the app level's helper away.
#[test]
fn a_helper_emptied_in_the_repository_form_drops_every_entry() {
    let repo = fixture();
    repo.git(["config", "--local", "credential.helper", ""]);
    repo.git(["config", "--local", "--add", "credential.helper", "store"]);
    run(async {
        let (runner, loc) = located(&repo).await;
        let read = loc
            .ssh_scopes(&runner, AppConfig::default())
            .await
            .unwrap()
            .local;
        let edited = SshOverrides {
            credential_helper: None,
            ..read.clone()
        };
        loc.edit_ssh_local(&runner, &read, &edited).await.unwrap();
    });
    assert_eq!(
        helpers_in(&repo.path().join(".git/config")),
        Vec::<String>::new()
    );
}

/// The form shows the helper git asks last, and a new one there takes its place alone.
#[test]
fn a_helper_changed_in_the_form_replaces_only_the_one_it_showed() {
    let repo = fixture();
    let app = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(
        app.path(),
        "[credential]\n\thelper =\n\thelper = /opt/gcm/git-credential-manager\n",
    )
    .unwrap();
    let at = AppConfig(Some(app.path()));
    run(async {
        let (runner, loc) = located(&repo).await;
        let scopes = loc.ssh_scopes(&runner, at).await.unwrap();
        assert_eq!(
            scopes.global.credential_helper,
            "/opt/gcm/git-credential-manager"
        );
        loc.set_ssh_global(
            &runner,
            at,
            &SshConfig {
                credential_helper: "store".to_owned(),
                ..scopes.global
            },
        )
        .await
        .unwrap();
    });
    assert_eq!(helpers_in(app.path()), ["", "store"]);
}

/// A command kept in a file the repository includes, read after the `[core]` a save writes to:
/// a key picked over it was said to be saved, and git went on running the included command.
#[test]
fn a_key_picked_over_a_command_kept_in_an_included_file_says_where_to_change_it() {
    let repo = fixture();
    let dir = tempfile::tempdir().unwrap();
    let included = dir.path().join("ssh.inc");
    std::fs::write(&included, "[core]\n\tsshCommand = work-ssh -p 2222\n").unwrap();
    repo.git(["config", "include.path", included.to_str().unwrap()]);
    let config = repo.path().join(".git/config");
    let before = std::fs::read_to_string(&config).unwrap();
    run(async {
        let (runner, loc) = located(&repo).await;
        let read = loc.ssh_scopes(&runner, AppConfig::default()).await.unwrap();

        let refused = loc
            .set_ssh_local(
                &runner,
                &SshOverrides {
                    signs_in: SignsIn::Key {
                        path: "/keys/b".to_owned(),
                    },
                    ..read.local
                },
            )
            .await
            .unwrap_err();

        assert!(refused.to_string().contains("ssh.inc"), "{refused}");
    });
    assert_eq!(std::fs::read_to_string(&config).unwrap(), before);
}

/// The agent picked at the app level over a command its included file sets: the unset went to
/// the user's own file, which had none, and the included command went on being run.
#[test]
fn the_agent_picked_over_an_app_level_command_kept_in_an_included_file_says_where() {
    let repo = fixture();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("ssh.inc"),
        "[core]\n\tsshCommand = ssh -i /keys/work -o IdentitiesOnly=yes\n",
    )
    .unwrap();
    let app = dir.path().join("app.gitconfig");
    std::fs::write(&app, "[include]\n\tpath = ssh.inc\n").unwrap();
    let at = AppConfig(Some(&app));
    run(async {
        let (runner, loc) = located(&repo).await;
        let read = loc.ssh_scopes(&runner, at).await.unwrap();

        let refused = loc
            .set_ssh_global(
                &runner,
                at,
                &SshConfig {
                    use_agent: true,
                    private_key: String::new(),
                    ..read.global
                },
            )
            .await
            .unwrap_err();

        assert!(refused.to_string().contains("ssh.inc"), "{refused}");
    });
}

const BY_HAND: &str = "ssh -o ServerAliveInterval=30";

fn local(repo: &TestRepo, key: &str) -> Option<String> {
    let out = repo
        .command(["config", "--local", "--get", key])
        .output()
        .unwrap();
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim_end().to_owned())
}

// The repository's settings as the form read them, then `meanwhile` done in a terminal, then
// the form saved with `edit` made to what it read.
fn saved_after(repo: &TestRepo, meanwhile: &[&str], edit: impl FnOnce(&mut SshOverrides)) {
    run(async {
        let (runner, loc) = located(repo).await;
        let read = loc
            .ssh_scopes(&runner, AppConfig::default())
            .await
            .unwrap()
            .local;
        repo.git(meanwhile);
        let mut edited = read.clone();
        edit(&mut edited);
        loc.edit_ssh_local(&runner, &read, &edited).await.unwrap();
    });
}

/// The form sends back the choice it read. A command written in a terminal since was the newer
/// word, and a save of the helper unset it.
#[test]
fn a_save_of_the_helper_keeps_a_command_written_since_the_form_read_none() {
    let repo = fixture();

    saved_after(&repo, &["config", "core.sshCommand", BY_HAND], |s| {
        s.credential_helper = Some("store".to_owned());
    });

    assert_eq!(local(&repo, "core.sshCommand").as_deref(), Some(BY_HAND));
    assert_eq!(local(&repo, "credential.helper").as_deref(), Some("store"));
}

/// And over a key it read, wrote the key back in Coral's words.
#[test]
fn a_save_of_the_helper_keeps_a_command_written_since_the_form_read_a_key() {
    let repo = fixture();
    repo.git(["config", "core.sshCommand", &command_for("/keys/a")]);

    saved_after(&repo, &["config", "core.sshCommand", BY_HAND], |s| {
        s.credential_helper = Some("store".to_owned());
    });

    assert_eq!(local(&repo, "core.sshCommand").as_deref(), Some(BY_HAND));
}

/// A helper changed since is kept by a save of the key, as the command is by a save of the
/// helper.
#[test]
fn a_save_of_the_key_keeps_a_helper_written_since() {
    let repo = fixture();
    repo.git(["config", "credential.helper", "manager"]);

    saved_after(&repo, &["config", "credential.helper", "store"], |s| {
        s.signs_in = SignsIn::Key {
            path: "/keys/b".to_owned(),
        };
    });

    assert_eq!(local(&repo, "credential.helper").as_deref(), Some("store"));
    assert_eq!(
        local(&repo, "core.sshCommand"),
        Some(command_for("/keys/b"))
    );
}

/// What the form was changed to is written, whatever the terminal did meanwhile: it is the
/// newest word on that setting.
#[test]
fn a_choice_changed_in_the_form_is_written_over_a_command_written_since() {
    let repo = fixture();

    saved_after(&repo, &["config", "core.sshCommand", BY_HAND], |s| {
        s.signs_in = SignsIn::Key {
            path: "/keys/b".to_owned(),
        };
    });

    assert_eq!(
        local(&repo, "core.sshCommand"),
        Some(command_for("/keys/b"))
    );
}

/// At the app level too: the agent read, a command written since, the helper saved.
#[test]
fn an_app_level_save_of_the_helper_keeps_a_command_written_since() {
    let repo = fixture();
    let app = tempfile::NamedTempFile::new().unwrap();
    let at = AppConfig(Some(app.path()));
    let nowhere = tempfile::tempdir().unwrap();
    run(async {
        let (runner, loc) = located(&repo).await;
        let read = coral_core::ssh::app_level(&runner, nowhere.path(), at)
            .await
            .unwrap();
        repo.git([
            "config",
            "--file",
            app.path().to_str().unwrap(),
            "core.sshCommand",
            BY_HAND,
        ]);
        let edited = SshConfig {
            credential_helper: "store".to_owned(),
            ..read.clone()
        };
        loc.edit_ssh_global(&runner, at, &read, &edited)
            .await
            .unwrap();
    });
    let now = repo.git([
        "config",
        "--file",
        app.path().to_str().unwrap(),
        "--get",
        "core.sshCommand",
    ]);
    assert_eq!(now.trim(), BY_HAND);
}

fn effective_with(repo: &TestRepo, app: &Path, key: &str) -> Option<String> {
    let out = repo
        .command(["config", "--get", key])
        .env("GIT_CONFIG_GLOBAL", app)
        .output()
        .unwrap();
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

// An app-level file that includes `work.inc`, pinning the work key, for `repo` alone, with
// `before` ahead of the include.
fn work_included(repo: &TestRepo, dir: &Path, before: &str) -> std::path::PathBuf {
    std::fs::write(
        dir.join("work.inc"),
        format!("[core]\n\tsshCommand = {}\n", command_for("/keys/work")),
    )
    .unwrap();
    let app = dir.join("app.gitconfig");
    std::fs::write(
        &app,
        format!(
            "[user]\n\tname = Alice\n{before}[includeIf \"gitdir:{}/\"]\n\tpath = work.inc\n",
            gitdir_of(repo.path())
        ),
    )
    .unwrap();
    app
}

fn personal_for_everyone(repo: &TestRepo, app: &Path) -> Result<(), coral_core::CoralError> {
    let at = AppConfig(Some(app));
    let nowhere = tempfile::tempdir().unwrap();
    run(async {
        let (runner, loc) = located(repo).await;
        let read = coral_core::ssh::app_level(&runner, nowhere.path(), at)
            .await
            .unwrap();
        let edited = SshConfig {
            use_agent: false,
            private_key: "/keys/personal".to_owned(),
            ..read.clone()
        };
        loc.edit_ssh_global(&runner, at, &read, &edited).await
    })
}

/// A key for every repository, with no `[core]` ahead of a conditional include that pins
/// another for some: git writes it after the include, where it wins, and every repository the
/// include was for signed in with the new key.
#[test]
fn a_key_for_every_repository_that_would_override_a_conditional_include_is_refused() {
    let repo = fixture();
    let dir = tempfile::tempdir().unwrap();
    let app = work_included(&repo, dir.path(), "");
    let before = std::fs::read_to_string(&app).unwrap();

    let refused = personal_for_everyone(&repo, &app).unwrap_err();

    assert!(refused.to_string().contains("work.inc"), "{refused}");
    assert_eq!(std::fs::read_to_string(&app).unwrap(), before);
}

/// With a `[core]` ahead of the include git writes it there, and the include still has the
/// last word where it applies.
#[test]
fn a_key_for_every_repository_written_ahead_of_a_conditional_include_goes_ahead() {
    let repo = fixture();
    let dir = tempfile::tempdir().unwrap();
    let app = work_included(&repo, dir.path(), "[core]\n\tpager = less\n");

    personal_for_everyone(&repo, &app).unwrap();

    assert_eq!(
        effective_with(&repo, &app, "core.sshCommand"),
        Some(command_for("/keys/work"))
    );
    let own = repo.git([
        "config",
        "--file",
        app.to_str().unwrap(),
        "--get",
        "core.sshCommand",
    ]);
    assert_eq!(own.trim(), command_for("/keys/personal"));
}

/// git adds a key to the last section of its name, and a `[core]` after the include holding
/// only a comment is that section: listing nothing, the key read as landing in the one ahead.
#[test]
fn a_key_git_would_write_into_an_empty_section_after_a_conditional_include_is_refused() {
    let repo = fixture();
    let dir = tempfile::tempdir().unwrap();
    let app = work_included(&repo, dir.path(), "[core]\n\teditor = vi\n");
    let mut text = std::fs::read_to_string(&app).unwrap();
    text.push_str("[core]\n\t# pager = less\n");
    std::fs::write(&app, &text).unwrap();

    let refused = personal_for_everyone(&repo, &app).unwrap_err();

    assert!(refused.to_string().contains("work.inc"), "{refused}");
    assert_eq!(std::fs::read_to_string(&app).unwrap(), text);
}

/// A conditional include inside an included file is every repository's too: weighed against
/// the repository open, one for another repository read as setting nothing, and the key was
/// written after it.
#[test]
fn a_key_that_would_override_a_conditional_include_nested_in_another_is_refused() {
    let repo = fixture();
    let work = fixture();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("work.inc"),
        format!("[core]\n\tsshCommand = {}\n", command_for("/keys/work")),
    )
    .unwrap();
    std::fs::write(
        dir.path().join("shared.inc"),
        format!(
            "[includeIf \"gitdir:{}/\"]\n\tpath = work.inc\n",
            gitdir_of(work.path())
        ),
    )
    .unwrap();
    let app = dir.path().join("app.gitconfig");
    let text = "[user]\n\tname = Alice\n[include]\n\tpath = shared.inc\n";
    std::fs::write(&app, text).unwrap();

    let refused = personal_for_everyone(&repo, &app).unwrap_err();

    assert!(refused.to_string().contains("work.inc"), "{refused}");
    assert_eq!(std::fs::read_to_string(&app).unwrap(), text);
    assert_eq!(
        effective_with(&work, &app, "core.sshCommand"),
        Some(command_for("/keys/work"))
    );
}

/// An include ahead of the level's own command: cleared, the included one is what every
/// repository runs, where the agent was asked for.
#[test]
fn the_agent_chosen_over_a_command_that_hides_an_earlier_include_is_refused() {
    let repo = fixture();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("local.inc"),
        format!("[core]\n\tsshCommand = {}\n", command_for("/keys/old")),
    )
    .unwrap();
    let app = dir.path().join("app.gitconfig");
    std::fs::write(
        &app,
        format!(
            "[include]\n\tpath = local.inc\n[core]\n\tsshCommand = {}\n",
            command_for("/keys/new")
        ),
    )
    .unwrap();
    let before = std::fs::read_to_string(&app).unwrap();
    let at = AppConfig(Some(&app));
    let nowhere = tempfile::tempdir().unwrap();

    let refused = run(async {
        let (runner, loc) = located(&repo).await;
        let read = coral_core::ssh::app_level(&runner, nowhere.path(), at)
            .await
            .unwrap();
        let edited = SshConfig {
            use_agent: true,
            private_key: String::new(),
            ..read.clone()
        };
        loc.edit_ssh_global(&runner, at, &read, &edited).await
    })
    .unwrap_err();

    assert!(refused.to_string().contains("local.inc"), "{refused}");
    assert_eq!(std::fs::read_to_string(&app).unwrap(), before);
}

/// The same in a repository's own file: inheriting clears its command, and an include ahead
/// of it comes back.
#[test]
fn inheriting_over_a_command_that_hides_an_earlier_include_is_refused() {
    let repo = fixture();
    let dir = tempfile::tempdir().unwrap();
    let included = dir.path().join("repo.inc");
    std::fs::write(
        &included,
        format!("[core]\n\tsshCommand = {}\n", command_for("/keys/old")),
    )
    .unwrap();
    let config = repo.path().join(".git/config");
    let own = std::fs::read_to_string(&config).unwrap();
    std::fs::write(
        &config,
        format!("[include]\n\tpath = {}\n{own}", in_config(&included)),
    )
    .unwrap();
    repo.git(["config", "core.sshCommand", &command_for("/keys/new")]);
    assert_eq!(
        repo.git(["config", "--get", "core.sshCommand"]).trim(),
        command_for("/keys/new"),
        "the repository's own command is the one git runs"
    );

    let refused = run(async {
        let (runner, loc) = located(&repo).await;
        let read = loc
            .ssh_scopes(&runner, AppConfig::default())
            .await
            .unwrap()
            .local;
        let edited = SshOverrides {
            signs_in: SignsIn::Inherit,
            ..read.clone()
        };
        loc.edit_ssh_local(&runner, &read, &edited).await
    })
    .unwrap_err();

    assert!(refused.to_string().contains("repo.inc"), "{refused}");
    assert_eq!(
        local(&repo, "core.sshCommand"),
        Some(command_for("/keys/new"))
    );
}

/// Every helper in the list is asked, so clearing the level's own beside one an include ahead
/// adds brings nothing back that was not already asked.
#[test]
fn a_helper_cleared_beside_one_an_include_adds_goes_ahead() {
    let repo = fixture();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("cred.inc"),
        "[credential]\n\thelper = cache\n",
    )
    .unwrap();
    let app = dir.path().join("app.gitconfig");
    std::fs::write(
        &app,
        "[include]\n\tpath = cred.inc\n[credential]\n\thelper = store\n",
    )
    .unwrap();
    let at = AppConfig(Some(&app));
    let nowhere = tempfile::tempdir().unwrap();

    run(async {
        let (runner, loc) = located(&repo).await;
        let read = coral_core::ssh::app_level(&runner, nowhere.path(), at)
            .await
            .unwrap();
        assert_eq!(read.credential_helper, "store");
        let edited = SshConfig {
            credential_helper: String::new(),
            ..read.clone()
        };
        loc.edit_ssh_global(&runner, at, &read, &edited).await
    })
    .unwrap();

    let own = std::fs::read_to_string(&app).unwrap();
    assert!(!own.contains("store"), "{own}");
}

/// git reads a working tree's own `config.worktree` over the repository's, and a save to the
/// repository's said it was done and changed nothing.
#[test]
fn a_key_picked_over_a_command_in_the_working_tree_s_own_file_says_where_it_is() {
    let repo = fixture();
    repo.git(["config", "extensions.worktreeConfig", "true"]);
    repo.git(["config", "--worktree", "core.sshCommand", BY_HAND]);
    let config = repo.path().join(".git/config");
    let before = std::fs::read_to_string(&config).unwrap();

    let refused = run(async {
        let (runner, loc) = located(&repo).await;
        let read = loc
            .ssh_scopes(&runner, AppConfig::default())
            .await
            .unwrap()
            .local;
        let edited = SshOverrides {
            signs_in: SignsIn::Key {
                path: "/keys/b".to_owned(),
            },
            ..read.clone()
        };
        loc.edit_ssh_local(&runner, &read, &edited).await
    })
    .unwrap_err();

    assert!(refused.to_string().contains("config.worktree"), "{refused}");
    assert_eq!(std::fs::read_to_string(&config).unwrap(), before);
}

/// Following the app level clears what the repository's own files set, and the working tree's
/// `config.worktree` is one of them: skipped as a file's it did not own, the save said it was
/// done and the command or helper there went on being used.
#[test]
fn following_the_app_level_says_where_the_working_tree_s_own_settings_are() {
    for (key, value) in [("core.sshCommand", BY_HAND), ("credential.helper", "store")] {
        let repo = fixture();
        repo.git(["config", "extensions.worktreeConfig", "true"]);
        repo.git(["config", "--worktree", key, value]);

        let refused = run(async {
            let (runner, loc) = located(&repo).await;
            loc.set_ssh_local(&runner, &SshOverrides::default()).await
        })
        .unwrap_err();

        assert!(
            refused.to_string().contains("config.worktree"),
            "{key}: {refused}"
        );
        assert_eq!(repo.git(["config", "--get", key]), value);
    }
}

/// An empty entry is git's reset of the helpers read ahead of it, and the form shows it as no
/// helper at all. One typed there replaced it, and the app level's keychain, turned away until
/// then, was asked again ahead of the new one.
#[test]
fn a_helper_typed_over_the_repository_s_reset_goes_after_it() {
    let repo = fixture();
    let app = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(app.path(), "[credential]\n\thelper = osxkeychain\n").unwrap();
    repo.git(["config", "--local", "credential.helper", ""]);
    run(async {
        let (runner, loc) = located(&repo).await;
        let read = loc
            .ssh_scopes(&runner, AppConfig(Some(app.path())))
            .await
            .unwrap()
            .local;
        let edited = SshOverrides {
            credential_helper: Some("cache".to_owned()),
            ..read.clone()
        };
        loc.edit_ssh_local(&runner, &read, &edited).await.unwrap();
    });
    assert_eq!(helpers_in(&repo.path().join(".git/config")), ["", "cache"]);
}

/// The same at the app level: `[store, ""]` asks no helper, and `cache` typed into the empty
/// field had `store` asked again.
#[test]
fn a_helper_typed_over_the_app_level_s_reset_goes_after_it() {
    let repo = fixture();
    let app = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(app.path(), "[credential]\n\thelper = store\n\thelper =\n").unwrap();
    let at = AppConfig(Some(app.path()));
    run(async {
        let (runner, loc) = located(&repo).await;
        let read = loc.ssh_scopes(&runner, at).await.unwrap().global;
        let edited = SshConfig {
            credential_helper: "cache".to_owned(),
            ..read.clone()
        };
        loc.edit_ssh_global(&runner, at, &read, &edited)
            .await
            .unwrap();
    });
    assert_eq!(helpers_in(app.path()), ["store", "", "cache"]);
}

/// A reset after an include turns its helper away. Following the app level again drops every
/// entry of the repository's own, the reset too, and the included helper was asked again.
#[test]
fn following_the_app_level_is_refused_where_it_would_bring_an_included_helper_back() {
    let repo = fixture();
    std::fs::write(
        repo.path().join(".git/creds.inc"),
        "[credential]\n\thelper = cache\n",
    )
    .unwrap();
    repo.git(["config", "include.path", "creds.inc"]);
    repo.git(["config", "--add", "credential.helper", ""]);
    repo.git(["config", "--add", "credential.helper", "store"]);
    let config = repo.path().join(".git/config");
    let before = std::fs::read_to_string(&config).unwrap();

    let refused = run(async {
        let (runner, loc) = located(&repo).await;
        loc.set_ssh_local(&runner, &SshOverrides::default()).await
    })
    .unwrap_err();

    assert!(refused.to_string().contains("creds.inc"), "{refused}");
    assert_eq!(std::fs::read_to_string(&config).unwrap(), before);
}

/// The helper the form shows taken out at the app level leaves the reset ahead of it, so what
/// an include ahead of that adds stays turned away: nothing comes back, and nothing is refused.
#[test]
fn a_helper_taken_out_behind_a_reset_leaves_an_included_one_turned_away() {
    let repo = fixture();
    let dir = tempfile::tempdir().unwrap();
    let included = dir.path().join("creds.inc");
    std::fs::write(&included, "[credential]\n\thelper = cache\n").unwrap();
    let app = dir.path().join("app.gitconfig");
    std::fs::write(
        &app,
        format!(
            "[include]\n\tpath = {}\n[credential]\n\thelper =\n\thelper = store\n",
            in_config(&included)
        ),
    )
    .unwrap();
    let at = AppConfig(Some(&app));
    run(async {
        let (runner, loc) = located(&repo).await;
        let read = loc.ssh_scopes(&runner, at).await.unwrap().global;
        let edited = SshConfig {
            credential_helper: String::new(),
            ..read.clone()
        };
        loc.edit_ssh_global(&runner, at, &read, &edited)
            .await
            .unwrap();
    });
    assert_eq!(helpers_in(&app), [""]);
}

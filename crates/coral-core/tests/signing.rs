//! Commit signing: the settings, and the keys that can be chosen.
//!
//! The listings are parsed from `GnuPG`'s documented `--with-colons` format, and the fixtures
//! here are real output from gpg 2.4 rather than invented, so a field that moves is caught.

use coral_core::process::GitRunner;
use coral_core::repo::RepoLocation;
use coral_core::signing::{
    AppConfig, SigningConfig, SigningFormat, SigningOverrides, parse_secret_keys, ssh_keys_in,
};
use coral_core::testutil::TestRepo;

/// Two secret keys as gpg 2.4.4 prints them: one that can sign, one that cannot.
const LISTING: &[u8] = b"tru::1:1770192902:0:3:1:5\n\
sec:u:2048:1:9E9BC1B3B7C4AA29:1788503560:1851575560::u:::scSC:::+:::23::0:\n\
fpr:::::::::0633C12121B1A10FADE103E39E9BC1B3B7C4AA29:\n\
grp:::::::::32499E0B27D1106F5753BDA354FF89C1FDF78384:\n\
uid:u::::1788503560::D41C7F0DCEB997F4808D857666EB069562051596::Coral Test <coral@example.invalid>::::::::::0:\n\
ssb:u:2048:1:AAAABBBBCCCCDDDD:1788503560::::::e:::+:::23:\n\
sec:u:4096:1:1111222233334444:1600000000:0::u:::eE:::+:::23::0:\n\
fpr:::::::::AAAA111122223333444455556666777788889999:\n\
uid:u::::1600000000::HASH::Encrypt Only <enc@example.invalid>::::::::::0:\n";

// git puts `**/` ahead of a `gitdir:` pattern that does not start at a root, so a folder's own
// name matches it however it is reached: through `/var` as `/private/var` on macOS, where a
// pattern from the whole path as given never matched, or by a short name on Windows.
fn gitdir_of(path: &std::path::Path) -> String {
    path.file_name().unwrap().to_string_lossy().into_owned()
}

#[test]
fn only_keys_that_can_sign_are_offered() {
    // A key with no `s` capability cannot sign; offering it produces a failure at commit time
    // that says nothing about why.
    let keys = parse_secret_keys(LISTING);
    assert_eq!(keys.len(), 1, "the encrypt-only key is not a signing key");
    assert_eq!(keys[0].label, "Coral Test <coral@example.invalid>");
}

#[test]
fn the_full_fingerprint_is_what_gets_stored() {
    // A key id is the last sixteen digits of a fingerprint and two keys can share one, so the
    // fingerprint is what identifies the key unambiguously to git.
    let keys = parse_secret_keys(LISTING);
    assert_eq!(keys[0].id, "0633C12121B1A10FADE103E39E9BC1B3B7C4AA29");
}

#[test]
fn an_expiry_is_reported_and_never_expiring_is_not() {
    let keys = parse_secret_keys(LISTING);
    assert_eq!(keys[0].expires, Some(1_851_575_560));
    assert!(!keys[0].expired);

    // gpg writes 0 for a key with no expiry, which is not a date.
    let never = b"sec:u:4096:1:AAAA:1600000000:0::u:::scSC:::+:::23::0:\n\
fpr:::::::::FFFF1111222233334444555566667777888899AA:\n\
uid:u::::1600000000::H::No Expiry <n@e.invalid>::::::::::0:\n";
    assert_eq!(parse_secret_keys(never)[0].expires, None);
}

#[test]
fn an_expired_key_is_still_listed_and_marked() {
    // It is exactly the key someone is looking for when they come to this screen; hiding it
    // makes the screen look broken rather than explaining.
    let expired = b"sec:e:4096:1:AAAA:1600000000:1600000001::u:::scSC:::+:::23::0:\n\
fpr:::::::::FFFF1111222233334444555566667777888899AA:\n\
uid:e::::1600000000::H::Old Key <old@e.invalid>::::::::::0:\n";
    let keys = parse_secret_keys(expired);
    assert_eq!(keys.len(), 1);
    assert!(keys[0].expired);
}

#[test]
fn a_revoked_or_disabled_key_is_dropped() {
    // Unlike an expired key, these can never sign again, so choosing one is only a mistake.
    for validity in ["r", "d"] {
        let listing = format!(
            "sec:{validity}:4096:1:AAAA:1600000000:0::u:::scSC:::+:::23::0:\n\
fpr:::::::::FFFF1111222233334444555566667777888899AA:\n\
uid:{validity}::::1600000000::H::Gone <g@e.invalid>::::::::::0:\n"
        );
        assert!(
            parse_secret_keys(listing.as_bytes()).is_empty(),
            "{validity}"
        );
    }
}

#[test]
fn a_colon_in_a_name_survives() {
    // GnuPG escapes it, because a colon is the field separator; left escaped it shows as
    // `\x3a` in the list.
    let listing = b"sec:u:4096:1:AAAA:1600000000:0::u:::scSC:::+:::23::0:\n\
fpr:::::::::FFFF1111222233334444555566667777888899AA:\n\
uid:u::::1600000000::H::Ada\\x3a the first <ada@e.invalid>::::::::::0:\n";
    assert_eq!(
        parse_secret_keys(listing)[0].label,
        "Ada: the first <ada@e.invalid>"
    );
}

#[test]
fn nothing_at_all_is_not_an_error() {
    let keys = parse_secret_keys(b"");
    assert!(keys.is_empty(), "{keys:?}");
    let keys = parse_secret_keys(b"tru::1:1770192902:0:3:1:5\n");
    assert!(keys.is_empty(), "{keys:?}");
}

#[test]
fn ssh_keys_are_listed_from_their_public_files() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("id_ed25519.pub"),
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5 navin@dellpro\n",
    )
    .unwrap();
    // A private key is not a thing git can be pointed at for signing.
    std::fs::write(dir.path().join("id_ed25519"), "PRIVATE").unwrap();
    std::fs::write(dir.path().join("known_hosts"), "example.com ssh-rsa AAAA").unwrap();

    let keys = ssh_keys_in(dir.path());
    assert_eq!(keys.len(), 1, "only the public key");
    assert!(keys[0].id.ends_with("id_ed25519.pub"), "{}", keys[0].id);
    assert_eq!(keys[0].label, "navin@dellpro (ssh-ed25519)");
}

/// A repository and an app-level config file of its own, so these never touch the machine's.
///
/// The path is passed in rather than set through the environment: the engine spawns git
/// itself, and reaching a child's environment from a test would mean mutating the process's,
/// which is `unsafe` and shared with every other test in the binary.
fn hermetic() -> (TestRepo, tempfile::TempDir) {
    let home = tempfile::tempdir().unwrap();
    std::fs::write(home.path().join("gitconfig"), "").unwrap();
    let repo = TestRepo::new().write("a.txt", "a").commit("first");
    // The fixture turns signing off for itself so its commits are never signed. That is a
    // repository-level override, and it would quietly beat everything these tests set at the
    // app level — which is the feature working, but not what each test is about.
    repo.git(["config", "--local", "--unset-all", "commit.gpgsign"]);
    (repo, home)
}

/// Signing turned on by a file the repository includes is that file's: following the app level
/// again asked to clear it too, and was refused whole, the repository's own key left in place.
#[test]
fn following_the_app_level_leaves_what_an_include_sets() {
    let (repo, _home) = hermetic();
    std::fs::write(
        repo.path().join(".git/team.inc"),
        "[commit]\n\tgpgsign = true\n",
    )
    .unwrap();
    repo.git(["config", "--local", "include.path", "team.inc"]);
    repo.git(["config", "--local", "user.signingkey", "K"]);
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let runner = GitRunner::discover().await.unwrap();
        let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
        loc.set_signing_local(
            &runner,
            &SigningOverrides::default(),
            SigningFormat::OpenPgp,
        )
        .await
        .unwrap();
    });

    let own = repo
        .command([
            "config",
            "--local",
            "--no-includes",
            "--get",
            "user.signingkey",
        ])
        .output()
        .unwrap();
    assert!(!own.status.success(), "the repository's own key goes");
    assert_eq!(repo.git(["config", "--get", "commit.gpgsign"]), "true");
}

#[test]
fn a_repository_inherits_the_app_level_settings() {
    let (repo, home) = hermetic();
    let app_path = home.path().join("gitconfig");
    let app = AppConfig(Some(&app_path));
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let runner = GitRunner::discover().await.unwrap();
        let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();

        let wanted = SigningConfig {
            format: SigningFormat::OpenPgp,
            program: "gpg2".to_owned(),
            key: "AAAA1111".to_owned(),
            sign_commits: true,
            sign_tags: false,
        };
        loc.set_signing_global(&runner, app, &wanted).await.unwrap();

        let scopes = loc.signing_scopes(&runner, app).await.unwrap();
        assert_eq!(scopes.global, wanted);
        assert_eq!(
            scopes.effective, wanted,
            "with no override, the app level is what happens"
        );
        assert!(
            scopes.local.is_empty(),
            "the repository sets nothing of its own"
        );
    });
}

#[test]
fn a_repository_key_overrides_the_app_level_one() {
    // The same person signs work commits with a company key and their own with another, which
    // is the whole reason this is per repository rather than per profile.
    let (repo, home) = hermetic();
    let app_path = home.path().join("gitconfig");
    let app = AppConfig(Some(&app_path));
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let runner = GitRunner::discover().await.unwrap();
        let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();

        loc.set_signing_global(
            &runner,
            app,
            &SigningConfig {
                key: "PERSONAL".to_owned(),
                sign_commits: true,
                ..SigningConfig::default()
            },
        )
        .await
        .unwrap();

        loc.set_signing_local(
            &runner,
            &SigningOverrides {
                key: Some("WORK".to_owned()),
                ..SigningOverrides::default()
            },
            SigningFormat::OpenPgp,
        )
        .await
        .unwrap();

        let scopes = loc.signing_scopes(&runner, app).await.unwrap();
        assert_eq!(scopes.effective.key, "WORK");
        assert_eq!(scopes.global.key, "PERSONAL", "the app level is untouched");
        assert_eq!(scopes.local.key.as_deref(), Some("WORK"));
        // Everything it did not override still comes from above.
        assert!(scopes.effective.sign_commits);
        assert_eq!(scopes.local.sign_commits, None);
    });
}

/// An override of nothing clears the key rather than setting it to nothing.
///
/// git runs what `gpg.ssh.program` names without looking at it first, so an empty value is a
/// program whose name is the empty string: every signed commit then fails with `cannot run :
/// No such file or directory`. One was written into a global config that way and sat there
/// breaking ssh signing for every repository that asked for it.
#[test]
fn an_empty_override_is_no_override_at_all() {
    let (repo, home) = hermetic();
    let app_path = home.path().join("gitconfig");
    let app = AppConfig(Some(&app_path));
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let runner = GitRunner::discover().await.unwrap();
        let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();

        loc.set_signing_local(
            &runner,
            &SigningOverrides {
                program: Some(String::new()),
                key: Some(String::new()),
                ..SigningOverrides::default()
            },
            SigningFormat::Ssh,
        )
        .await
        .unwrap();

        // Exit 1 from `--get-all` is git saying the key is not there at all, which is the
        // difference that matters: present and empty is a program named "".
        let asked = repo
            .command(["config", "--local", "--get-all", "gpg.ssh.program"])
            .output()
            .unwrap();
        assert_eq!(asked.status.code(), Some(1), "the key is absent");
        let scopes = loc.signing_scopes(&runner, app).await.unwrap();
        assert_eq!(scopes.local.program, None);
        assert_eq!(scopes.local.key, None);
    });
}

/// Following the app level again drops the program of every format set here, not only the
/// one in effect: another's left behind came back with the next change of format.
#[test]
fn inheriting_again_drops_every_format_s_program() {
    for (format, signing) in [
        ("openpgp", SigningFormat::OpenPgp),
        ("ssh", SigningFormat::Ssh),
    ] {
        let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
        repo.git(["config", "gpg.format", format]);
        repo.git(["config", "gpg.program", "/usr/bin/gpg2"]);
        repo.git(["config", "gpg.openpgp.program", "/usr/bin/gpg"]);
        repo.git(["config", "gpg.ssh.program", "/opt/local/ssh-sign"]);
        repo.git(["config", "gpg.x509.program", "/opt/local/gpgsm"]);
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            let runner = GitRunner::discover().await.unwrap();
            let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
            loc.set_signing_local(&runner, &SigningOverrides::default(), signing)
                .await
                .unwrap();
        });

        let left = repo
            .command(["config", "--local", "--get-regexp", "^gpg\\."])
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&left.stdout), "", "{format}");
    }
}

/// Another format's program set in a file the repository includes is that file's to change:
/// following the app level clears the repository's own settings and goes ahead, where the
/// sweep of every format refused the whole of it.
#[test]
fn inheriting_again_leaves_another_format_s_included_program() {
    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    let shared = repo.path().join(".git/shared-signing");
    std::fs::write(&shared, "[gpg \"x509\"]\n\tprogram = /opt/local/gpgsm\n").unwrap();
    repo.git(["config", "include.path", "shared-signing"]);
    repo.git(["config", "gpg.format", "ssh"]);
    repo.git(["config", "gpg.ssh.program", "/opt/local/ssh-sign"]);
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        let runner = GitRunner::discover().await.unwrap();
        let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
        loc.set_signing_local(&runner, &SigningOverrides::default(), SigningFormat::Ssh)
            .await
            .unwrap();
    });

    let left = repo
        .command(["config", "--local", "--includes", "--get-regexp", "^gpg\\."])
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&left.stdout),
        "gpg.x509.program /opt/local/gpgsm\n"
    );
}

#[test]
fn clearing_an_override_goes_back_to_inheriting() {
    // Not to whatever it happened to inherit at the time: the difference between "off" and
    // "not set" is the difference between pinning a value and following the app level.
    let (repo, home) = hermetic();
    let app_path = home.path().join("gitconfig");
    let app = AppConfig(Some(&app_path));
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let runner = GitRunner::discover().await.unwrap();
        let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();

        loc.set_signing_global(
            &runner,
            app,
            &SigningConfig {
                sign_commits: true,
                ..SigningConfig::default()
            },
        )
        .await
        .unwrap();

        // Turn signing off for this repository only.
        loc.set_signing_local(
            &runner,
            &SigningOverrides {
                sign_commits: Some(false),
                ..SigningOverrides::default()
            },
            SigningFormat::OpenPgp,
        )
        .await
        .unwrap();
        assert!(
            !loc.signing_scopes(&runner, app)
                .await
                .unwrap()
                .effective
                .sign_commits
        );

        // Clear it, and the app level applies again.
        loc.set_signing_local(
            &runner,
            &SigningOverrides::default(),
            SigningFormat::OpenPgp,
        )
        .await
        .unwrap();
        let scopes = loc.signing_scopes(&runner, app).await.unwrap();
        assert!(scopes.effective.sign_commits, "back to inheriting");
        assert!(scopes.local.is_empty());
        assert!(
            !repo
                .git(["config", "--local", "--list"])
                .contains("commit.gpgsign")
        );
    });
}

#[test]
fn an_empty_program_is_unset_rather_than_written_empty() {
    // An empty `gpg.program` is not the same as no `gpg.program`: git would try to run it.
    let (repo, home) = hermetic();
    let app_path = home.path().join("gitconfig");
    let app = AppConfig(Some(&app_path));
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let runner = GitRunner::discover().await.unwrap();
        let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();

        loc.set_signing_global(
            &runner,
            app,
            &SigningConfig {
                program: "gpg2".to_owned(),
                ..SigningConfig::default()
            },
        )
        .await
        .unwrap();
        loc.set_signing_global(&runner, app, &SigningConfig::default())
            .await
            .unwrap();

        assert_eq!(
            loc.signing_scopes(&runner, app)
                .await
                .unwrap()
                .global
                .program,
            ""
        );
        assert!(
            !repo
                .git(["config", "--file", app_path.to_str().unwrap(), "--list"])
                .contains("gpg.openpgp.program")
        );
    });
}

#[test]
fn the_program_is_stored_per_format() {
    // `gpg.ssh.program` is how ssh signing is pointed at a different binary; a bare
    // `gpg.program` would be the wrong key and git would ignore it.
    let (repo, home) = hermetic();
    let app_path = home.path().join("gitconfig");
    let app = AppConfig(Some(&app_path));
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let runner = GitRunner::discover().await.unwrap();
        let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();

        loc.set_signing_global(
            &runner,
            app,
            &SigningConfig {
                format: SigningFormat::Ssh,
                program: "/usr/bin/ssh-keygen".to_owned(),
                ..SigningConfig::default()
            },
        )
        .await
        .unwrap();

        assert_eq!(
            repo.git([
                "config",
                "--file",
                app_path.to_str().unwrap(),
                "gpg.ssh.program"
            ])
            .trim(),
            "/usr/bin/ssh-keygen"
        );
        let scopes = loc.signing_scopes(&runner, app).await.unwrap();
        assert_eq!(scopes.effective.format, SigningFormat::Ssh);
        assert_eq!(scopes.effective.program, "/usr/bin/ssh-keygen");
    });
}

/// Each format's program at both levels, for a form switched to another format: it showed the
/// old format's, listed its keys with it, and left it to the old format on Save.
#[test]
fn every_format_s_program_is_read_at_both_levels() {
    let (repo, home) = hermetic();
    let app_path = home.path().join("gitconfig");
    std::fs::write(
        &app_path,
        "[gpg]\n\tprogram = /opt/gpg\n[gpg \"ssh\"]\n\tprogram = /opt/op-ssh-sign\n",
    )
    .unwrap();
    repo.git(["config", "gpg.x509.program", "/opt/gpgsm"]);
    repo.git(["config", "gpg.ssh.program", "/opt/ssh-sign"]);
    let app = AppConfig(Some(&app_path));
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let runner = GitRunner::discover().await.unwrap();
        let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
        let scopes = loc.signing_scopes(&runner, app).await.unwrap();

        let global = &scopes.global_programs;
        assert_eq!(
            (
                global.openpgp.as_str(),
                global.x509.as_str(),
                global.ssh.as_str()
            ),
            ("/opt/gpg", "", "/opt/op-ssh-sign")
        );
        let here = &scopes.effective_programs;
        assert_eq!(
            (here.openpgp.as_str(), here.x509.as_str(), here.ssh.as_str()),
            ("/opt/gpg", "/opt/gpgsm", "/opt/ssh-sign")
        );
    });
}

/// A gpg that uses a keyring of its own, as a wrapper script.
///
/// gpg is told which keyring to use through the environment, and the engine deliberately does
/// not let a caller reach into a child's — so the choice is baked into a program instead,
/// which is exactly what `gpg.program` is for.
#[cfg(unix)]
fn gpg_in_its_own_keyring(home: &std::path::Path) -> std::path::PathBuf {
    use coral_core::testutil::executable;
    use std::os::unix::fs::PermissionsExt as _;

    let gnupg = home.join("gnupg");
    std::fs::create_dir_all(&gnupg).unwrap();
    // gpg refuses a keyring anyone else can read.
    std::fs::set_permissions(&gnupg, std::fs::Permissions::from_mode(0o700)).unwrap();

    let wrapper = home.join("gpg-wrapper");
    executable(
        &wrapper,
        format!(
            "#!/bin/sh\nexport GNUPGHOME='{}'\nexec gpg \"$@\"\n",
            gnupg.display()
        ),
    );
    wrapper
}

/// Generating a key and signing with it, against the real gpg.
///
/// Ignored by default: it creates a keyring and a 4096-bit key, which takes long enough to be
/// unwelcome in a normal run. `cargo test -- --ignored` runs it, and it is the only test that
/// proves the settings this screen writes actually produce a signed commit.
#[cfg(unix)]
#[test]
#[ignore = "generates a real gpg key; run with --ignored"]
fn a_generated_key_signs_a_commit() {
    use coral_core::signing::{generate_key, list_keys};
    use secrecy::SecretString;

    let home = tempfile::tempdir().unwrap();
    let wrapper = gpg_in_its_own_keyring(home.path());
    let program = wrapper.to_str().unwrap();

    let repo = TestRepo::new().write("a.txt", "a").commit("first");
    repo.git(["config", "--local", "--unset-all", "commit.gpgsign"]);

    let rt = tokio::runtime::Runtime::new().unwrap();
    let key = rt.block_on(async {
        assert!(
            list_keys(SigningFormat::OpenPgp, program)
                .await
                .unwrap()
                .is_empty(),
            "a keyring of its own, with nothing in it"
        );
        generate_key(
            program,
            "Coral Fixture",
            "fixture@coral.test",
            &SecretString::from(String::new()),
        )
        .await
        .unwrap()
    });

    assert_eq!(key.label, "Coral Fixture <fixture@coral.test>");
    assert_eq!(key.id.len(), 40, "a full fingerprint: {}", key.id);
    assert!(!key.expired);
    assert!(key.expires.is_some(), "two years, as the reference offers");

    // Now configure the repository with it and make a commit.
    let app_path = home.path().join("gitconfig");
    std::fs::write(&app_path, "").unwrap();
    let app = AppConfig(Some(&app_path));
    rt.block_on(async {
        let runner = GitRunner::discover().await.unwrap();
        let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
        loc.set_signing_global(
            &runner,
            app,
            &SigningConfig {
                format: SigningFormat::OpenPgp,
                program: program.to_owned(),
                key: key.id.clone(),
                sign_commits: true,
                sign_tags: false,
            },
        )
        .await
        .unwrap();
        let scopes = loc.signing_scopes(&runner, app).await.unwrap();
        assert!(scopes.effective.sign_commits);
        assert_eq!(scopes.effective.key, key.id);
    });

    // git reads the app-level file the same way the engine wrote it.
    let signed = repo.git([
        "-c",
        &format!("gpg.program={program}"),
        "-c",
        &format!("user.signingkey={}", key.id),
        "-c",
        "commit.gpgsign=true",
        "commit",
        "--allow-empty",
        "-m",
        "a signed commit",
    ]);
    assert!(!signed.contains("error"), "{signed}");

    // Verifying needs the same keyring the signature was made with, or git reports E — it
    // cannot check rather than it is not signed, which is a different answer entirely.
    let shown = repo.git([
        "-c",
        &format!("gpg.program={program}"),
        "log",
        "--format=%G?",
        "-1",
    ]);
    // G is a good signature; U is good but untrusted, which is what a freshly made key is
    // until its owner ratifies it.
    assert!(
        matches!(shown.trim(), "G" | "U"),
        "the commit should verify, got {shown:?}"
    );

    // And the signature names the key that was generated.
    let attributed_to = repo.git([
        "-c",
        &format!("gpg.program={program}"),
        "log",
        "--format=%GK",
        "-1",
    ]);
    assert!(
        key.id.ends_with(attributed_to.trim()),
        "signed by {attributed_to:?}, expected {}",
        key.id
    );
}

/// Signing turned on in a file the app level includes is on. Read without its includes it was
/// off, and saving the app level for any reason wrote `false` after the include, which won.
#[test]
fn signing_turned_on_in_an_included_file_is_read_on_and_left_on() {
    let (repo, home) = hermetic();
    let app_path = home.path().join("gitconfig");
    std::fs::write(
        home.path().join("signing.inc"),
        "[commit]\n\tgpgsign = true\n",
    )
    .unwrap();
    std::fs::write(&app_path, "[include]\n\tpath = signing.inc\n").unwrap();
    let app = AppConfig(Some(&app_path));
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let runner = GitRunner::discover().await.unwrap();
        let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();

        let read = loc.signing_scopes(&runner, app).await.unwrap();
        assert!(read.global.sign_commits, "{:?}", read.global);
        loc.set_signing_global(&runner, app, &read.global)
            .await
            .unwrap();

        let after = loc.signing_scopes(&runner, app).await.unwrap();
        assert!(after.effective.sign_commits, "{:?}", after.effective);
    });
}

/// A dotfiles setup: the key and its format in a file included at the end of the user's own.
/// The new key was written before the include, which won, and the new format after it, which
/// won: git signed with the old ssh key as openpgp, and every signed commit failed.
#[test]
fn a_key_kept_in_an_included_file_is_not_half_replaced() {
    let (repo, home) = hermetic();
    let app_path = home.path().join("gitconfig");
    std::fs::write(
        home.path().join("local.inc"),
        "[user]\n\tsigningkey = /keys/old.pub\n[gpg]\n\tformat = ssh\n",
    )
    .unwrap();
    let own = "[user]\n\tname = Alice\n[include]\n\tpath = local.inc\n";
    std::fs::write(&app_path, own).unwrap();
    let app = AppConfig(Some(&app_path));
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let runner = GitRunner::discover().await.unwrap();
        let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
        let read = loc.signing_scopes(&runner, app).await.unwrap();

        let refused = loc
            .set_signing_global(
                &runner,
                app,
                &SigningConfig {
                    format: SigningFormat::OpenPgp,
                    key: "NEWKEY".to_owned(),
                    ..read.global
                },
            )
            .await
            .unwrap_err();

        assert!(refused.to_string().contains("local.inc"), "{refused}");
    });
    assert_eq!(std::fs::read_to_string(&app_path).unwrap(), own);
}

/// The same save with the key the include holds unchanged writes what did change.
#[test]
fn a_save_that_leaves_an_included_key_as_it_is_goes_ahead() {
    let (repo, home) = hermetic();
    let app_path = home.path().join("gitconfig");
    std::fs::write(
        home.path().join("local.inc"),
        "[user]\n\tsigningkey = /keys/old.pub\n[gpg]\n\tformat = ssh\n",
    )
    .unwrap();
    std::fs::write(&app_path, "[include]\n\tpath = local.inc\n").unwrap();
    let app = AppConfig(Some(&app_path));
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let runner = GitRunner::discover().await.unwrap();
        let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
        let read = loc.signing_scopes(&runner, app).await.unwrap();

        loc.set_signing_global(
            &runner,
            app,
            &SigningConfig {
                sign_tags: true,
                ..read.global
            },
        )
        .await
        .unwrap();

        let after = loc.signing_scopes(&runner, app).await.unwrap();
        assert!(after.global.sign_tags, "{:?}", after.global);
        assert_eq!(after.global.key, "/keys/old.pub");
    });
}

/// `gpg.program` is git's older name for the openpgp program, and a repository that set it read
/// as setting none: a key generated there was made by plain `gpg`, set for the program it
/// names, and listed by that one as not in its keyring.
#[test]
fn a_repository_naming_its_program_the_older_way_reads_as_naming_it() {
    let (repo, home) = hermetic();
    let app_path = home.path().join("gitconfig");
    std::fs::write(&app_path, "").unwrap();
    repo.git(["config", "gpg.program", "/usr/local/bin/gpg-work"]);
    let app = AppConfig(Some(&app_path));
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let runner = GitRunner::discover().await.unwrap();
        let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();

        let read = loc.signing_scopes(&runner, app).await.unwrap();

        assert_eq!(
            read.local.program.as_deref(),
            Some("/usr/local/bin/gpg-work")
        );
        assert_eq!(read.effective.program, "/usr/local/bin/gpg-work");
    });
}

/// git runs whichever of `gpg.program` and `gpg.openpgp.program` it reads last, and a
/// repository naming its program the older way read as losing to the app level's newer name.
#[test]
fn the_openpgp_program_is_whichever_name_git_reads_last() {
    let (repo, home) = hermetic();
    let app_path = home.path().join("gitconfig");
    std::fs::write(&app_path, "[gpg \"openpgp\"]\n\tprogram = /opt/a/gpg\n").unwrap();
    repo.git(["config", "gpg.program", "/opt/b/gpg"]);
    let app = AppConfig(Some(&app_path));
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let runner = GitRunner::discover().await.unwrap();
        let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();

        let read = loc.signing_scopes(&runner, app).await.unwrap();

        assert_eq!(read.global.program, "/opt/a/gpg");
        assert_eq!(read.effective.program, "/opt/b/gpg");
    });
}

/// A program kept under the older name is changed and cleared there: cleared from the form, it
/// stayed, since only the newer name was cleared and that was never set.
#[test]
fn a_program_kept_under_the_older_name_is_changed_and_cleared_there() {
    let (repo, home) = hermetic();
    let app_path = home.path().join("gitconfig");
    std::fs::write(&app_path, "[gpg]\n\tprogram = /opt/old/gpg2\n").unwrap();
    let app = AppConfig(Some(&app_path));
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let runner = GitRunner::discover().await.unwrap();
        let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
        let read = loc.signing_scopes(&runner, app).await.unwrap().global;
        let changed = SigningConfig {
            program: "/opt/new/gpg2".to_owned(),
            ..read.clone()
        };
        loc.edit_signing_global(&runner, app, &read, &changed)
            .await
            .unwrap();
        let now = loc.signing_scopes(&runner, app).await.unwrap().global;
        assert_eq!(now.program, "/opt/new/gpg2");
        let text = std::fs::read_to_string(&app_path).unwrap();
        assert!(!text.contains("openpgp"), "{text}");

        let cleared = SigningConfig {
            program: String::new(),
            ..now.clone()
        };
        loc.edit_signing_global(&runner, app, &now, &cleared)
            .await
            .unwrap();

        let after = loc.signing_scopes(&runner, app).await.unwrap().global;
        assert_eq!(after.program, "");
        let text = std::fs::read_to_string(&app_path).unwrap();
        assert!(!text.contains("program"), "{text}");
    });
}

/// Cleared with both names set, neither is left for git to run.
#[test]
fn a_program_kept_under_both_names_is_cleared_under_both() {
    let (repo, home) = hermetic();
    let app_path = home.path().join("gitconfig");
    std::fs::write(
        &app_path,
        "[gpg]\n\tprogram = /opt/a/gpg\n[gpg \"openpgp\"]\n\tprogram = /opt/b/gpg\n",
    )
    .unwrap();
    let app = AppConfig(Some(&app_path));
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let runner = GitRunner::discover().await.unwrap();
        let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
        let read = loc.signing_scopes(&runner, app).await.unwrap().global;
        assert_eq!(read.program, "/opt/b/gpg");
        let cleared = SigningConfig {
            program: String::new(),
            ..read.clone()
        };

        loc.edit_signing_global(&runner, app, &read, &cleared)
            .await
            .unwrap();

        let text = std::fs::read_to_string(&app_path).unwrap();
        assert!(!text.contains("program"), "{text}");
    });
}

/// A program named in the settings that is not there is not git saying something Coral cannot
/// read: the pane said "malformed git signing output" and left the reader to guess.
#[test]
fn a_signing_program_that_is_not_there_says_it_could_not_be_started() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let error = rt
        .block_on(coral_core::signing::list_keys(
            SigningFormat::OpenPgp,
            "/nonexistent/gpg-work",
        ))
        .unwrap_err();

    assert_eq!(error.code(), "refused", "{error}");
    let said = error.to_string();
    assert!(said.starts_with("cannot list signing keys: "), "{said}");
    assert!(
        said.contains("/nonexistent/gpg-work could not be started"),
        "{said}"
    );
}

/// One that runs and fails says what it said, under what was being done.
#[cfg(unix)]
#[test]
fn a_signing_program_that_fails_says_what_it_said() {
    use coral_core::testutil::executable;
    let dir = tempfile::tempdir().unwrap();
    let program = dir.path().join("gpg");
    executable(
        &program,
        "#!/bin/sh\necho 'gpg: keyring locked' >&2\nexit 2\n",
    );
    let rt = tokio::runtime::Runtime::new().unwrap();
    let error = rt
        .block_on(coral_core::signing::list_keys(
            SigningFormat::OpenPgp,
            program.to_str().unwrap(),
        ))
        .unwrap_err();

    assert_eq!(
        error.to_string(),
        "cannot list signing keys: gpg: keyring locked"
    );
}

fn effective(repo: &TestRepo, app: &std::path::Path, key: &str) -> Option<String> {
    let out = repo
        .command(["config", "--get", key])
        .env("GIT_CONFIG_GLOBAL", app)
        .output()
        .unwrap();
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

/// A key made for every repository sends back the rest as the pane read it, and the app level
/// alone reads a conditional include's `commit.gpgsign` as unset: written as `false` after the
/// include, every repository it was for stopped signing.
#[test]
fn a_key_set_for_every_repository_leaves_signing_a_conditional_include_turned_on() {
    let (repo, home) = hermetic();
    std::fs::write(
        home.path().join("work.inc"),
        "[commit]\n\tgpgsign = true\n[tag]\n\tgpgSign = true\n",
    )
    .unwrap();
    let app_path = home.path().join("gitconfig");
    std::fs::write(
        &app_path,
        format!(
            "[user]\n\tname = Alice\n[includeIf \"gitdir:{}/\"]\n\tpath = work.inc\n",
            gitdir_of(repo.path())
        ),
    )
    .unwrap();
    let app = AppConfig(Some(&app_path));
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        let runner = GitRunner::discover().await.unwrap();
        let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
        let read = loc.signing_scopes(&runner, app).await.unwrap().global;
        assert!(!read.sign_commits, "the app level alone reads it unset");
        let edited = SigningConfig {
            key: "AAAA1111".to_owned(),
            ..read.clone()
        };

        loc.edit_signing_global(&runner, app, &read, &edited)
            .await
            .unwrap();
    });
    assert_eq!(
        effective(&repo, &app_path, "commit.gpgsign").as_deref(),
        Some("true")
    );
    assert_eq!(
        effective(&repo, &app_path, "tag.gpgSign").as_deref(),
        Some("true")
    );
    assert_eq!(
        effective(&repo, &app_path, "user.signingkey").as_deref(),
        Some("AAAA1111")
    );
}

/// A key set in a terminal since the pane read this repository's settings is the newer word,
/// and a save of signing tags alone leaves it.
#[test]
fn a_save_of_another_setting_keeps_a_key_set_since_the_pane_read() {
    let (repo, _home) = hermetic();
    repo.git(["config", "user.signingkey", "OLD"]);
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        let runner = GitRunner::discover().await.unwrap();
        let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
        let read = loc
            .signing_scopes(&runner, AppConfig(None))
            .await
            .unwrap()
            .local;
        repo.git(["config", "user.signingkey", "BY HAND"]);
        let edited = SigningOverrides {
            sign_tags: Some(true),
            ..read.clone()
        };

        loc.edit_signing_local(&runner, &read, &edited, SigningFormat::OpenPgp)
            .await
            .unwrap();
    });
    assert_eq!(
        repo.git(["config", "--local", "user.signingkey"]).trim(),
        "BY HAND"
    );
    assert_eq!(
        repo.git(["config", "--local", "tag.gpgSign"]).trim(),
        "true"
    );
}

// Every entry of the openpgp program, under either of its names, as git run in `repo` reads
// them with `app` for the user's own file, last the one it runs.
fn openpgp_programs(repo: &TestRepo, app: &std::path::Path) -> String {
    let out = repo
        .command([
            "config",
            "--get-regexp",
            r"^gpg\.(openpgp\.|ssh\.)?program$",
        ])
        .env("GIT_CONFIG_GLOBAL", app)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn saved<T>(
    repo: &TestRepo,
    app: AppConfig<'_>,
    save: impl AsyncFnOnce(&GitRunner, &RepoLocation, coral_core::signing::SigningScopes) -> T,
) -> T {
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        let runner = GitRunner::discover().await.unwrap();
        let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
        let read = loc.signing_scopes(&runner, app).await.unwrap();
        save(&runner, &loc, read).await
    })
}

/// git reads `gpg.program` and `gpg.openpgp.program` as one setting. A program set for every
/// repository went in after an include that sets it under the older name for some of them,
/// and took its place there.
#[test]
fn a_program_for_every_repository_is_refused_after_an_include_naming_it_the_older_way() {
    let (repo, home) = hermetic();
    let app_path = home.path().join("gitconfig");
    std::fs::write(
        home.path().join("work.inc"),
        "[gpg]\n\tprogram = /opt/work/gpg\n",
    )
    .unwrap();
    let own = format!(
        "[user]\n\tname = Alice\n[includeIf \"gitdir:{}/\"]\n\tpath = work.inc\n",
        gitdir_of(repo.path())
    );
    std::fs::write(&app_path, &own).unwrap();
    let app = AppConfig(Some(&app_path));

    let refused = saved(&repo, app, async |runner, loc, read| {
        let edited = SigningConfig {
            program: "/usr/bin/gpg2".to_owned(),
            ..read.global.clone()
        };
        loc.edit_signing_global(runner, app, &read.global, &edited)
            .await
    })
    .unwrap_err();

    assert!(refused.to_string().contains("work.inc"), "{refused}");
    assert_eq!(std::fs::read_to_string(&app_path).unwrap(), own);
}

/// Cleared where an include ahead sets it under the older name, that include's program was the
/// one git ran.
#[test]
fn a_program_cleared_ahead_of_an_include_naming_it_the_older_way_is_refused() {
    let (repo, home) = hermetic();
    let app_path = home.path().join("gitconfig");
    std::fs::write(
        home.path().join("work.inc"),
        "[gpg]\n\tprogram = /opt/work/gpg\n",
    )
    .unwrap();
    let own = format!(
        "[includeIf \"gitdir:{}/\"]\n\tpath = work.inc\n[gpg \"openpgp\"]\n\tprogram = /usr/bin/gpg2\n",
        gitdir_of(repo.path())
    );
    std::fs::write(&app_path, &own).unwrap();
    let app = AppConfig(Some(&app_path));

    let refused = saved(&repo, app, async |runner, loc, read| {
        assert_eq!(read.global.program, "/usr/bin/gpg2");
        let edited = SigningConfig {
            program: String::new(),
            ..read.global.clone()
        };
        loc.edit_signing_global(runner, app, &read.global, &edited)
            .await
    })
    .unwrap_err();

    assert!(refused.to_string().contains("work.inc"), "{refused}");
    assert_eq!(std::fs::read_to_string(&app_path).unwrap(), own);
}

/// The same at the repository level, with an include for release branches.
#[test]
fn a_repository_program_is_refused_after_a_branch_include_naming_it_the_older_way() {
    let (repo, home) = hermetic();
    let app_path = home.path().join("gitconfig");
    let release = home.path().join("release.inc");
    std::fs::write(&release, "[gpg]\n\tprogram = /opt/release/gpg\n").unwrap();
    repo.git([
        "config",
        "includeIf.onbranch:release/**.path",
        release.to_str().unwrap(),
    ]);
    let before = std::fs::read_to_string(repo.path().join(".git/config")).unwrap();

    let refused = saved(
        &repo,
        AppConfig(Some(&app_path)),
        async |runner, loc, read| {
            let edited = SigningOverrides {
                program: Some("/usr/bin/gpg2".to_owned()),
                ..read.local.clone()
            };
            loc.edit_signing_local(runner, &read.local, &edited, read.effective.format)
                .await
        },
    )
    .unwrap_err();

    assert!(refused.to_string().contains("release.inc"), "{refused}");
    let after = std::fs::read_to_string(repo.path().join(".git/config")).unwrap();
    assert_eq!(after, before);
}

/// Following the app level clears what the repository's own files set, and the working tree's
/// `config.worktree` is one of them: read as unset by the repository's file, its key and format
/// were dropped from the save, which said it was done while git went on reading them.
#[test]
fn following_the_app_level_says_where_the_working_tree_s_signing_is() {
    let (repo, _home) = hermetic();
    repo.git(["config", "extensions.worktreeConfig", "true"]);
    repo.git(["config", "--local", "commit.gpgsign", "true"]);
    repo.git(["config", "--worktree", "user.signingkey", "WTKEY"]);
    repo.git(["config", "--worktree", "gpg.format", "ssh"]);

    let refused = tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(async {
            let runner = GitRunner::discover().await.unwrap();
            let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
            loc.set_signing_local(&runner, &SigningOverrides::default(), SigningFormat::Ssh)
                .await
        })
        .unwrap_err();

    assert!(refused.to_string().contains("config.worktree"), "{refused}");
    assert_eq!(repo.git(["config", "--local", "commit.gpgsign"]), "true");
}

/// This working tree's own file names the program the older way, which git reads over the
/// repository's newer name: saved there, git went on running the working tree's.
#[test]
fn a_repository_program_is_refused_where_the_working_tree_names_it_the_older_way() {
    let (repo, home) = hermetic();
    let app_path = home.path().join("gitconfig");
    repo.git(["config", "extensions.worktreeConfig", "true"]);
    repo.git(["config", "gpg.openpgp.program", "/usr/bin/gpg-local"]);
    repo.git(["config", "--worktree", "gpg.program", "/opt/worktree/gpg"]);

    let refused = saved(
        &repo,
        AppConfig(Some(&app_path)),
        async |runner, loc, read| {
            let edited = SigningOverrides {
                program: Some("/usr/bin/gpg2".to_owned()),
                ..read.local.clone()
            };
            loc.edit_signing_local(runner, &read.local, &edited, read.effective.format)
                .await
        },
    )
    .unwrap_err();

    assert!(refused.to_string().contains("config.worktree"), "{refused}");
    assert_eq!(
        repo.git(["config", "--local", "gpg.openpgp.program"])
            .trim(),
        "/usr/bin/gpg-local"
    );
}

/// Only the format changed: the form showed the program of the format it read, and the save
/// wrote that under the new format's name, or cleared the new format's program it never showed.
#[test]
fn a_format_changed_alone_leaves_every_program_as_it_was() {
    let (repo, home) = hermetic();
    let app_path = home.path().join("gitconfig");
    std::fs::write(
        &app_path,
        "[gpg]\n\tformat = openpgp\n[gpg \"ssh\"]\n\tprogram = /opt/1password/op-ssh-sign\n",
    )
    .unwrap();
    repo.git(["config", "gpg.format", "openpgp"]);
    repo.git(["config", "gpg.program", "/usr/bin/gpg2"]);
    repo.git(["config", "gpg.ssh.program", "/opt/signer/ssh-sign"]);
    let app = AppConfig(Some(&app_path));
    let before = openpgp_programs(&repo, &app_path);

    saved(&repo, app, async |runner, loc, read| {
        let edited = SigningConfig {
            format: SigningFormat::Ssh,
            ..read.global.clone()
        };
        loc.edit_signing_global(runner, app, &read.global, &edited)
            .await
            .unwrap();
        // As the repository form sends it: the format changed, the rest the repository's own.
        let edited = SigningOverrides {
            format: Some(SigningFormat::Ssh),
            ..read.local.clone()
        };
        loc.edit_signing_local(runner, &read.local, &edited, SigningFormat::Ssh)
            .await
            .unwrap();
    });

    assert_eq!(openpgp_programs(&repo, &app_path), before);
    assert_eq!(
        effective(&repo, &app_path, "gpg.format").as_deref(),
        Some("ssh")
    );
}

/// Back the other way, with no program shown: the older name was cleared as if the openpgp
/// program had been.
#[test]
fn a_format_changed_back_to_openpgp_leaves_its_program_as_it_was() {
    let (repo, home) = hermetic();
    let app_path = home.path().join("gitconfig");
    std::fs::write(
        &app_path,
        "[gpg]\n\tformat = ssh\n\tprogram = /usr/bin/gpg2\n",
    )
    .unwrap();
    let app = AppConfig(Some(&app_path));

    saved(&repo, app, async |runner, loc, read| {
        assert_eq!(read.global.program, "");
        let edited = SigningConfig {
            format: SigningFormat::OpenPgp,
            ..read.global.clone()
        };
        loc.edit_signing_global(runner, app, &read.global, &edited)
            .await
            .unwrap();
    });

    assert_eq!(
        effective(&repo, &app_path, "gpg.program").as_deref(),
        Some("/usr/bin/gpg2")
    );
}

/// The older name is cleared with an openpgp program, and only with one.
#[test]
fn an_ssh_program_cleared_leaves_the_openpgp_program() {
    let (repo, home) = hermetic();
    let app_path = home.path().join("gitconfig");
    repo.git(["config", "gpg.format", "ssh"]);
    repo.git(["config", "gpg.program", "/usr/bin/gpg2"]);
    repo.git(["config", "gpg.ssh.program", "/opt/signer/ssh-sign"]);

    saved(
        &repo,
        AppConfig(Some(&app_path)),
        async |runner, loc, read| {
            assert_eq!(read.local.program.as_deref(), Some("/opt/signer/ssh-sign"));
            let edited = SigningOverrides {
                program: None,
                ..read.local.clone()
            };
            loc.edit_signing_local(runner, &read.local, &edited, SigningFormat::Ssh)
                .await
                .unwrap();
        },
    );

    assert_eq!(effective(&repo, &app_path, "gpg.ssh.program"), None);
    assert_eq!(
        effective(&repo, &app_path, "gpg.program").as_deref(),
        Some("/usr/bin/gpg2")
    );
}

/// After a format switch the form shows that format's own program, and says it read that: a
/// program emptied there, the same as the old format's, is saved at either level. Read as the
/// old format's, it was taken for one left alone and kept.
#[test]
fn a_program_changed_after_a_format_switch_is_saved_as_shown_then() {
    let (repo, home) = hermetic();
    let app_path = home.path().join("gitconfig");
    std::fs::write(
        &app_path,
        "[gpg]\n\tformat = openpgp\n[gpg \"ssh\"]\n\tprogram = /opt/1password/op-ssh-sign\n",
    )
    .unwrap();
    repo.git(["config", "gpg.ssh.program", "/work/ssh-sign"]);
    let app = AppConfig(Some(&app_path));
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        let runner = GitRunner::discover().await.unwrap();
        let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
        let read = loc.signing_scopes(&runner, app).await.unwrap();
        let global = SigningConfig {
            program: read.global_programs.ssh.clone(),
            ..read.global.clone()
        };
        let emptied = SigningConfig {
            format: SigningFormat::Ssh,
            program: String::new(),
            ..read.global.clone()
        };
        loc.edit_signing_global(&runner, app, &global, &emptied)
            .await
            .unwrap();
        let local = SigningOverrides {
            program: Some(read.effective_programs.ssh.clone()),
            ..read.local.clone()
        };
        let cleared = SigningOverrides {
            format: Some(SigningFormat::Ssh),
            program: None,
            ..read.local.clone()
        };
        loc.edit_signing_local(&runner, &local, &cleared, SigningFormat::Ssh)
            .await
            .unwrap();
    });
    let app_file = |key: &str| {
        let out = repo
            .command(["config", "--file"])
            .arg(&app_path)
            .args(["--get", key])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    };
    assert_eq!(app_file("gpg.format"), "ssh");
    assert_eq!(app_file("gpg.ssh.program"), "");
    let here = repo.git(["config", "--local", "--get-regexp", r"^gpg\."]);
    assert_eq!(here.trim(), "gpg.format ssh");
}

/// The repository's file says `openpgp` and the working tree's own `config.worktree` `ssh`,
/// which git signs with: a key picked or generated in a form for gpg was saved as no change of
/// format, and every signed commit failed on a gpg key handed to ssh.
#[test]
fn a_form_for_a_format_the_working_tree_does_not_sign_with_is_refused() {
    let (repo, home) = hermetic();
    let app_path = home.path().join("gitconfig");
    repo.git(["config", "extensions.worktreeConfig", "true"]);
    repo.git(["config", "--local", "gpg.format", "openpgp"]);
    repo.git(["config", "--worktree", "gpg.format", "ssh"]);
    let picked = |format: SigningFormat, key: &str| {
        let key = key.to_owned();
        saved(
            &repo,
            AppConfig(Some(&app_path)),
            async move |runner, loc, read| {
                let edited = SigningOverrides {
                    key: Some(key),
                    ..read.local.clone()
                };
                loc.edit_signing_local(runner, &read.local, &edited, format)
                    .await
            },
        )
    };

    let refused = picked(SigningFormat::OpenPgp, "0633C12121B1A10F").unwrap_err();
    assert!(refused.to_string().contains("config.worktree"), "{refused}");
    let set = repo
        .command(["config", "--local", "user.signingkey"])
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&set.stdout), "");

    picked(SigningFormat::Ssh, "/keys/id_ed25519.pub").unwrap();
    assert_eq!(
        repo.git(["config", "--local", "user.signingkey"]).trim(),
        "/keys/id_ed25519.pub"
    );
}

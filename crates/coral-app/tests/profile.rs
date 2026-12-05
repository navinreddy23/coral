//! Profiles: a workspace and an identity, and what survives a restart.
//!
//! The property that matters is that switching is lossless in both directions. A switch that
//! forgets the tabs it was asked to put away is worse than not having profiles at all, so
//! most of what follows is about the outgoing side rather than the incoming one.

use coral_app_lib::profile::{Profiles, delete_profile, slug};
use coral_app_lib::recent::Recents;
use coral_app_lib::session::{GroupColour, Session};
use coral_app_lib::tabs::Tabs;
use coral_core::identity::Identity;

/// A fresh config directory, as a first launch finds it.
fn config() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

#[test]
fn a_first_launch_has_one_profile_and_is_in_it() {
    let dir = config();
    let profiles = Profiles::load(dir.path().to_path_buf());
    let reg = profiles.read();

    assert_eq!(reg.profiles.len(), 1);
    assert_eq!(reg.current, reg.profiles[0].id);
    assert_eq!(reg.profiles[0].name, "Personal");
}

#[test]
fn the_workspace_that_was_there_before_profiles_becomes_the_first_one() {
    // Somebody upgrading has eight tabs open. Losing them to a feature that exists to keep
    // tabs would be the worst possible introduction to it.
    let dir = config();
    let before = Session::default();
    before.save(&dir.path().join("session.json")).unwrap();
    std::fs::write(
        dir.path().join("recent.json"),
        br#"[{"path":"/srv/thing","name":"thing","opened":1}]"#,
    )
    .unwrap();

    let profiles = Profiles::load(dir.path().to_path_buf());
    let first = profiles.read().profiles[0].id.clone();

    assert!(
        profiles.session_path(&first).exists(),
        "the session moved into the profile"
    );
    assert!(profiles.recent_path(&first).exists());
    assert!(
        !dir.path().join("session.json").exists(),
        "and is not left behind to be read by a later launch as well"
    );
    assert_eq!(Recents::load(profiles.recent_path(&first)).read().len(), 1);
}

#[test]
fn a_registry_survives_a_restart() {
    let dir = config();
    let profiles = Profiles::load(dir.path().to_path_buf());
    let work = profiles.create("Work", GroupColour::Lane3);
    profiles.set_identity(
        &work,
        Identity {
            name: Some("Work Me".to_owned()),
            email: Some("me@work.example".to_owned()),
        },
    );
    profiles.switch(&work);

    let again = Profiles::load(dir.path().to_path_buf()).read();
    assert_eq!(again.current, work);
    let found = again.profiles.iter().find(|p| p.id == work).unwrap();
    assert_eq!(found.name, "Work");
    assert_eq!(found.colour, GroupColour::Lane3);
    assert_eq!(
        found.settings.user.email.as_deref(),
        Some("me@work.example")
    );
}

/// 2.0.0 reads a profile's ssh choice from `privateKey` and `useAgent`, and saves back only
/// those. Written as `signsIn` alone, a key chosen here was gone after going back to 2.0.0,
/// and stayed gone after coming forward again.
#[test]
fn a_profiles_key_survives_going_back_to_the_version_before() {
    use coral_app_lib::profile::ProfileSettings;
    use coral_core::ssh::{SignsIn, SshOverrides};
    let dir = config();
    let profiles = Profiles::load(dir.path().to_path_buf());
    let agent = profiles.create("Agent", GroupColour::Lane2);
    let keyed = profiles.read().profiles[0].id.clone();
    for (id, signs_in) in [
        (
            &keyed,
            SignsIn::Key {
                path: "/keys/work".to_owned(),
            },
        ),
        (&agent, SignsIn::Agent),
    ] {
        profiles.set_settings(
            id,
            ProfileSettings {
                ssh: SshOverrides {
                    signs_in,
                    ..SshOverrides::default()
                },
                ..ProfileSettings::default()
            },
        );
    }

    let file: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.path().join("profiles.json")).unwrap()).unwrap();
    for profile in file["profiles"].as_array().unwrap() {
        let ssh = &profile["settings"]["ssh"];
        // What 2.0.0 keeps: the older fields, without `signsIn`.
        let older = serde_json::json!({
            "privateKey": ssh["privateKey"],
            "useAgent": ssh["useAgent"],
            "publicKey": null,
            "credentialHelper": null,
        });
        let back: SshOverrides = serde_json::from_value(older).unwrap();
        let now: SshOverrides = serde_json::from_value(ssh.clone()).unwrap();
        assert_eq!(back.signs_in, now.signs_in, "{ssh}");
    }
    let again = Profiles::load(dir.path().to_path_buf()).read();
    assert_eq!(
        again
            .profiles
            .iter()
            .find(|p| p.id == keyed)
            .unwrap()
            .settings
            .ssh
            .key(),
        Some("/keys/work")
    );
}

#[test]
fn a_registry_that_cannot_be_read_still_opens_the_window() {
    // A hand-edited or truncated file must leave somebody with a working application, and the
    // only safe answer is the profile everybody starts with.
    let dir = config();
    std::fs::write(dir.path().join("profiles.json"), b"{ not json").unwrap();

    let reg = Profiles::load(dir.path().to_path_buf()).read();
    assert_eq!(reg.profiles.len(), 1);
    assert_eq!(reg.current, reg.profiles[0].id);
}

#[test]
fn a_registry_naming_a_profile_that_is_gone_falls_back_rather_than_showing_nothing() {
    let dir = config();
    std::fs::write(
        dir.path().join("profiles.json"),
        br#"{"profiles":[{"id":"work","name":"Work","colour":"lane1"}],"current":"deleted"}"#,
    )
    .unwrap();

    let reg = Profiles::load(dir.path().to_path_buf()).read();
    assert_eq!(reg.current, "work");
}

#[test]
fn switching_puts_one_workspace_away_and_takes_the_other_out() {
    let dir = config();
    let profiles = Profiles::load(dir.path().to_path_buf());
    let personal = profiles.read().current;
    let work = profiles.create("Work", GroupColour::Lane2);

    let tabs = Tabs::load(profiles.session_path(&personal));
    tabs.opened("/srv/personal-one");
    tabs.opened("/srv/personal-two");
    assert_eq!(tabs.read().tabs.len(), 2);

    profiles.switch(&work);
    let empty = tabs.switch_to(profiles.session_path(&work));
    assert!(empty.tabs.is_empty(), "a new profile opens on nothing");
    tabs.opened("/srv/work-one");

    profiles.switch(&personal);
    let back = tabs.switch_to(profiles.session_path(&personal));
    assert_eq!(back.tabs.len(), 2, "both are still there");
    assert_eq!(back.tabs[0].path.display().to_string(), "/srv/personal-one");

    // And the outgoing side was written, not just held: a crash after a switch loses nothing.
    let saved = Session::load(&profiles.session_path(&work));
    assert_eq!(saved.tabs.len(), 1);
}

#[test]
fn recents_switch_with_the_tabs() {
    let dir = config();
    let profiles = Profiles::load(dir.path().to_path_buf());
    let personal = profiles.read().current;
    let work = profiles.create("Work", GroupColour::Lane2);

    let recents = Recents::load(profiles.recent_path(&personal));
    recents.opened("/srv/personal-one");

    recents.switch_to(profiles.recent_path(&work));
    assert!(recents.read().is_empty(), "work has its own history");

    recents.switch_to(profiles.recent_path(&personal));
    assert_eq!(recents.read().len(), 1);
}

#[test]
fn the_last_profile_cannot_be_deleted() {
    // There is no state in which the application has no profile, because there would then be
    // nowhere to put the tabs somebody opens next.
    let dir = config();
    let profiles = Profiles::load(dir.path().to_path_buf());
    let only = profiles.read().current;

    assert!(!profiles.delete(&only));
    assert_eq!(profiles.read().profiles.len(), 1);
}

#[test]
fn deleting_the_current_profile_lands_in_another_one() {
    let dir = config();
    let profiles = Profiles::load(dir.path().to_path_buf());
    let personal = profiles.read().current;
    let work = profiles.create("Work", GroupColour::Lane2);
    profiles.switch(&work);

    // Something of its own on disk, so the removal can be seen to have happened.
    Tabs::load(profiles.session_path(&work)).opened("/srv/work-one");
    let gone = profiles.session_path(&work);
    assert!(gone.exists());

    assert!(profiles.delete(&work));
    let reg = profiles.read();
    assert_eq!(reg.current, personal);
    assert_eq!(reg.profiles.len(), 1);
    assert!(!gone.exists(), "its workspace goes with it");
}

#[test]
fn an_id_is_a_directory_name_and_is_treated_as_one() {
    // The id names a directory under the config directory. A name somebody types is not
    // allowed to decide where that directory is.
    assert_eq!(slug("Work"), "work");
    assert_eq!(slug("Work & Play"), "work-play");
    assert_eq!(slug("../../etc"), "etc");
    assert_eq!(slug("  "), "profile");
    assert_eq!(slug("/"), "profile");
    assert!(!slug("..").contains('.'));
}

#[test]
fn two_profiles_called_the_same_thing_get_different_directories() {
    let dir = config();
    let profiles = Profiles::load(dir.path().to_path_buf());
    let one = profiles.create("Work", GroupColour::Lane1);
    let two = profiles.create("Work", GroupColour::Lane2);

    assert_ne!(one, two);
    assert_ne!(profiles.session_path(&one), profiles.session_path(&two));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_repository_made_under_a_profile_carries_its_identity() {
    // The clone and create paths apply this without asking, because a repository that has just
    // been made has nothing of its own to overwrite. Everything else needs the button.
    use coral_app_lib::profile::{ProfileSettings, stamp_new_repository};
    use coral_core::testutil::TestRepo;

    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    let settings = ProfileSettings {
        user: Identity {
            name: Some("Work Me".to_owned()),
            email: Some("me@work.example".to_owned()),
        },
        ..ProfileSettings::default()
    };

    stamp_new_repository(&settings, repo.path()).await;

    assert_eq!(
        repo.git(["config", "--local", "user.email"]),
        "me@work.example"
    );
    assert_eq!(repo.git(["config", "--local", "user.name"]), "Work Me");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_profile_that_sets_nothing_leaves_a_new_repository_alone() {
    // The default profile carries no identity, and a repository cloned under it must come out
    // exactly as git made it rather than with its author blanked.
    use coral_app_lib::profile::{ProfileSettings, stamp_new_repository};
    use coral_core::testutil::TestRepo;

    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    let before = repo.git(["config", "--local", "user.email"]);

    stamp_new_repository(&ProfileSettings::default(), repo.path()).await;

    assert_eq!(repo.git(["config", "--local", "user.email"]), before);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_repository_made_under_a_profile_carries_its_ssh_key() {
    // It did not, and the consequence is the one a pinned key exists to prevent: a new
    // repository under a work profile was left on the agent, so its first push went out as
    // whichever account the agent offered first.
    use coral_app_lib::profile::{ProfileSettings, stamp_new_repository};
    use coral_core::ssh::{SshOverrides, command_for};
    use coral_core::testutil::TestRepo;

    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    let key = repo.path().join("keys/work").display().to_string();
    let settings = ProfileSettings {
        ssh: SshOverrides {
            signs_in: coral_core::ssh::SignsIn::Key { path: key.clone() },
            public_key: Some(format!("{key}.pub")),
            ..SshOverrides::default()
        },
        ..ProfileSettings::default()
    };

    stamp_new_repository(&settings, repo.path()).await;

    assert_eq!(
        repo.git(["config", "--local", "core.sshCommand"]),
        command_for(&key)
    );
    assert_eq!(
        repo.git(["config", "--local", "coral.sshPublicKey"]),
        format!("{key}.pub"),
        "the half that gets pasted into the host travels with it"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_profile_on_the_agent_leaves_a_new_repository_on_the_agent() {
    // Saying nothing is the point: an empty `core.sshCommand` still shadows whatever the user
    // set by hand, so a profile that pins no key must write nothing rather than something
    // empty.
    use coral_app_lib::profile::{ProfileSettings, stamp_new_repository};
    use coral_core::testutil::TestRepo;

    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");

    stamp_new_repository(&ProfileSettings::default(), repo.path()).await;

    let read = repo
        .command(["config", "--local", "--get", "core.sshCommand"])
        .output()
        .expect("spawn git");
    assert!(!read.status.success(), "nothing should have been written");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_key_chosen_for_one_clone_is_not_overwritten_by_the_profile_default() {
    // The clone form's choice was made about this repository; the profile is only the default
    // it was filled in with. `repo_clone` puts the resolved key into the settings it stamps
    // with, which is what this stands for — the stamp must write what it is given.
    use coral_app_lib::profile::{ProfileSettings, stamp_new_repository};
    use coral_core::ssh::{SshOverrides, command_for};
    use coral_core::testutil::TestRepo;

    let repo = TestRepo::new().write("a.txt", "1\n").commit("base");
    let chosen = repo.path().join("keys/this-one").display().to_string();
    let profile_default = repo.path().join("keys/usual").display().to_string();

    // What the clone authenticated with, written by the engine on its way out.
    repo.git([
        "config",
        "--local",
        "core.sshCommand",
        &command_for(&chosen),
    ]);

    let settings = ProfileSettings {
        ssh: SshOverrides {
            signs_in: coral_core::ssh::SignsIn::Key {
                path: chosen.clone(),
            },
            ..SshOverrides::default()
        },
        ..ProfileSettings::default()
    };
    stamp_new_repository(&settings, repo.path()).await;

    let after = repo.git(["config", "--local", "core.sshCommand"]);
    assert_eq!(after, command_for(&chosen));
    assert!(
        !after.contains(&profile_default),
        "not the profile's default"
    );
}

#[test]
fn a_tab_opened_as_the_profile_changes_lands_in_the_profile_it_was_opened_from() {
    // Opening reads git before it records anything, and a profile can change in that time.
    // The repository was then put into the profile that had just been switched to, with
    // nothing asking for it there.
    let dir = config();
    let profiles = Profiles::load(dir.path().to_path_buf());
    let personal = profiles.read().current;
    let work = profiles.create("Work", GroupColour::Lane2);
    let tabs = Tabs::load(profiles.session_path(&personal));
    let recents = Recents::load(profiles.recent_path(&personal));

    let (tabs_for, recents_for) = (tabs.file(), recents.file());
    profiles.switch(&work);
    tabs.switch_to(profiles.session_path(&work));
    recents.switch_to(profiles.recent_path(&work));

    let now = tabs.opened_in(&tabs_for, "/srv/personal-late");
    recents.opened_in(&recents_for, "/srv/personal-late");

    assert!(now.tabs.is_empty(), "work was given nothing");
    assert_eq!(recents.read(), Vec::new(), "nor its history");
    let kept = Session::load(&profiles.session_path(&personal));
    assert_eq!(
        kept.tabs.len(),
        1,
        "personal has it, where it was asked for"
    );
    assert_eq!(
        kept.tabs[0].path.display().to_string(),
        "/srv/personal-late"
    );
    assert_eq!(
        Recents::load(profiles.recent_path(&personal)).read().len(),
        1
    );
}

#[test]
fn a_tab_opened_into_a_profile_deleted_meanwhile_brings_nothing_back() {
    let dir = config();
    let profiles = Profiles::load(dir.path().to_path_buf());
    let personal = profiles.read().current;
    let work = profiles.create("Work", GroupColour::Lane2);
    profiles.switch(&work);
    let tabs = Tabs::load(profiles.session_path(&work));
    let recents = Recents::load(profiles.recent_path(&work));
    tabs.opened("/srv/work-one");

    let (tabs_for, recents_for) = (tabs.file(), recents.file());
    let switched = delete_profile(&profiles, &tabs, &recents, &work);
    assert_eq!(switched.registry.current, personal);

    tabs.opened_in(&tabs_for, "/srv/work-late");
    recents.opened_in(&recents_for, "/srv/work-late");
    assert!(
        !profiles.session_path(&work).parent().unwrap().exists(),
        "the deleted profile's folder stays deleted"
    );
}

#[test]
fn deleting_the_current_profile_does_not_bring_its_workspace_back() {
    // Switching away writes what was open to where it came from, and that was done after the
    // folder had been removed: the profile came back, tabs and all, under a profile of the
    // same name made later.
    let dir = config();
    let profiles = Profiles::load(dir.path().to_path_buf());
    let personal = profiles.read().current;
    let work = profiles.create("Work", GroupColour::Lane2);
    profiles.switch(&work);
    let tabs = Tabs::load(profiles.session_path(&work));
    let recents = Recents::load(profiles.recent_path(&work));
    tabs.opened("/srv/work-one");
    recents.opened("/srv/work-one");

    let switched = delete_profile(&profiles, &tabs, &recents, &work);

    assert_eq!(switched.registry.current, personal);
    assert!(
        switched.session.tabs.is_empty(),
        "personal's own tabs, not work's"
    );
    assert!(
        !profiles.session_path(&work).parent().unwrap().exists(),
        "its workspace went and stayed gone"
    );
    let again = profiles.create("Work", GroupColour::Lane2);
    assert_eq!(
        Session::load(&profiles.session_path(&again)).tabs,
        Vec::new(),
        "a new profile of the same name starts on nothing"
    );
}

#[test]
fn deleting_another_profile_leaves_the_one_in_use_alone() {
    let dir = config();
    let profiles = Profiles::load(dir.path().to_path_buf());
    let personal = profiles.read().current;
    let work = profiles.create("Work", GroupColour::Lane2);
    let tabs = Tabs::load(profiles.session_path(&personal));
    let recents = Recents::load(profiles.recent_path(&personal));
    tabs.opened("/srv/personal-one");

    let switched = delete_profile(&profiles, &tabs, &recents, &work);

    assert_eq!(switched.registry.current, personal);
    assert_eq!(switched.session.tabs.len(), 1);
    assert!(!profiles.session_path(&work).parent().unwrap().exists());
}

/// A profile kept from 1.9.4 holds a credential helper and no key. Applied to a repository with
/// a command of its own, the key it names no part of was unset with it.
#[tokio::test(flavor = "multi_thread")]
async fn applying_a_profile_that_names_no_key_keeps_the_repositorys_own() {
    use coral_core::ssh::{SignsIn, SshOverrides};
    let repo = coral_core::testutil::TestRepo::new()
        .write("a.txt", "a\n")
        .commit("first");
    repo.git(["config", "core.sshCommand", "ssh -p 2222 -i ~/.ssh/own"]);
    repo.git(["config", "coral.sshPublicKey", "/keys/own.pub"]);
    let runner = coral_core::process::GitRunner::discover().await.unwrap();
    let loc = coral_core::repo::RepoLocation::discover(&runner, repo.path())
        .await
        .unwrap();
    let profile = SshOverrides {
        signs_in: SignsIn::Inherit,
        public_key: None,
        credential_helper: Some("store".to_owned()),
    };

    let (own, ssh) = coral_app_lib::profile::ssh_from_profile(&runner, &loc, &profile)
        .await
        .unwrap();
    loc.edit_ssh_local(&runner, &own, &ssh).await.unwrap();

    assert_eq!(
        repo.git(["config", "--local", "core.sshCommand"]).trim(),
        "ssh -p 2222 -i ~/.ssh/own"
    );
    assert_eq!(
        repo.git(["config", "--local", "coral.sshPublicKey"]).trim(),
        "/keys/own.pub"
    );
    assert_eq!(
        repo.git(["config", "--local", "credential.helper"]).trim(),
        "store"
    );
}

/// One that names a key puts it, and its public half, in place of the repository's.
#[tokio::test(flavor = "multi_thread")]
async fn applying_a_profile_that_names_a_key_puts_it_in_place() {
    use coral_core::ssh::{SignsIn, SshOverrides};
    let repo = coral_core::testutil::TestRepo::new()
        .write("a.txt", "a\n")
        .commit("first");
    repo.git(["config", "core.sshCommand", "ssh -p 2222 -i ~/.ssh/own"]);
    repo.git(["config", "coral.sshPublicKey", "/keys/own.pub"]);
    let runner = coral_core::process::GitRunner::discover().await.unwrap();
    let loc = coral_core::repo::RepoLocation::discover(&runner, repo.path())
        .await
        .unwrap();
    let profile = SshOverrides {
        signs_in: SignsIn::Key {
            path: "/keys/work".to_owned(),
        },
        public_key: None,
        credential_helper: None,
    };

    let (_, ssh) = coral_app_lib::profile::ssh_from_profile(&runner, &loc, &profile)
        .await
        .unwrap();

    assert_eq!(ssh.signs_in, profile.signs_in);
    assert_eq!(ssh.public_key, None);
}

/// Each part of a profile is written only once none of them would be refused: the identity
/// went in, then the ssh settings were refused over an included command, and the repository
/// committed under the profile's name with its old key.
#[tokio::test(flavor = "multi_thread")]
async fn a_profile_with_a_part_that_would_be_refused_writes_none_of_it() {
    use coral_core::ssh::{SignsIn, SshOverrides};
    let repo = coral_core::testutil::TestRepo::new()
        .write("a.txt", "a\n")
        .commit("first");
    let dir = tempfile::tempdir().unwrap();
    let included = dir.path().join("ssh.inc");
    std::fs::write(&included, "[core]\n\tsshCommand = work-ssh -p 2222\n").unwrap();
    repo.git(["config", "include.path", included.to_str().unwrap()]);
    let config = repo.path().join(".git/config");
    let before = std::fs::read_to_string(&config).unwrap();
    let runner = coral_core::process::GitRunner::discover().await.unwrap();
    let loc = coral_core::repo::RepoLocation::discover(&runner, repo.path())
        .await
        .unwrap();
    let settings = coral_app_lib::profile::ProfileSettings {
        user: Identity {
            name: Some("Alice".to_owned()),
            email: Some("alice@example.invalid".to_owned()),
        },
        ssh: SshOverrides {
            signs_in: SignsIn::Key {
                path: "/keys/alice".to_owned(),
            },
            public_key: None,
            credential_helper: None,
        },
        ..Default::default()
    };

    let refused = coral_app_lib::profile::apply_here(&runner, &loc, &settings)
        .await
        .unwrap_err();

    assert!(refused.to_string().contains("ssh.inc"), "{refused}");
    assert_eq!(std::fs::read_to_string(&config).unwrap(), before);
}

/// The same when it is the signing key that would be refused.
#[tokio::test(flavor = "multi_thread")]
async fn a_profile_whose_signing_would_be_refused_writes_none_of_it() {
    let repo = coral_core::testutil::TestRepo::new()
        .write("a.txt", "a\n")
        .commit("first");
    let dir = tempfile::tempdir().unwrap();
    let included = dir.path().join("sign.inc");
    std::fs::write(&included, "[user]\n\tsigningkey = WORKKEY\n").unwrap();
    repo.git(["config", "include.path", included.to_str().unwrap()]);
    let config = repo.path().join(".git/config");
    let before = std::fs::read_to_string(&config).unwrap();
    let runner = coral_core::process::GitRunner::discover().await.unwrap();
    let loc = coral_core::repo::RepoLocation::discover(&runner, repo.path())
        .await
        .unwrap();
    let settings = coral_app_lib::profile::ProfileSettings {
        user: Identity {
            name: Some("Alice".to_owned()),
            email: Some("alice@example.invalid".to_owned()),
        },
        signing: coral_core::signing::SigningOverrides {
            key: Some("ALICEKEY".to_owned()),
            ..Default::default()
        },
        ..Default::default()
    };

    let refused = coral_app_lib::profile::apply_here(&runner, &loc, &settings)
        .await
        .unwrap_err();

    assert!(refused.to_string().contains("sign.inc"), "{refused}");
    assert_eq!(std::fs::read_to_string(&config).unwrap(), before);
}

/// A profile with an email and no name keeps the repository's own name. Unset, git dropped the
/// emptied `[user]`, the email went to a new one after an include, and the signing key, now
/// landing after the include too, was refused with the identity and ssh already written.
#[tokio::test(flavor = "multi_thread")]
async fn a_profile_with_an_email_alone_keeps_the_repositorys_name() {
    let repo = coral_core::testutil::TestRepo::new()
        .write("a.txt", "a\n")
        .commit("first");
    let dir = tempfile::tempdir().unwrap();
    let release = dir.path().join("release.inc");
    std::fs::write(&release, "[user]\n\tsigningkey = RELEASEKEY\n").unwrap();
    repo.git(["config", "--unset-all", "user.email"]);
    repo.git(["config", "user.name", "Bob"]);
    repo.git([
        "config",
        "includeIf.onbranch:release/**.path",
        release.to_str().unwrap(),
    ]);
    let runner = coral_core::process::GitRunner::discover().await.unwrap();
    let loc = coral_core::repo::RepoLocation::discover(&runner, repo.path())
        .await
        .unwrap();
    let settings = coral_app_lib::profile::ProfileSettings {
        user: Identity {
            name: None,
            email: Some("alice@example.invalid".to_owned()),
        },
        signing: coral_core::signing::SigningOverrides {
            key: Some("ALICEKEY".to_owned()),
            ..Default::default()
        },
        ..Default::default()
    };

    coral_app_lib::profile::apply_here(&runner, &loc, &settings)
        .await
        .unwrap();

    let own = |key: &str| repo.git(["config", "--local", "--no-includes", "--get", key]);
    assert_eq!(own("user.name"), "Bob");
    assert_eq!(own("user.email"), "alice@example.invalid");
    assert_eq!(own("user.signingkey"), "ALICEKEY");
}

/// The repository's name emptied, as a blanked field once wrote it, reads as none and is
/// unset; git then dropped the emptied `[user]`, so the email went to a new one past the
/// release include, overriding its email there, and the signing key, landing there too, was
/// refused with the identity already written.
#[tokio::test(flavor = "multi_thread")]
async fn a_profile_over_an_emptied_name_writes_every_part_ahead_of_an_include() {
    let repo = coral_core::testutil::TestRepo::new()
        .write("a.txt", "a\n")
        .commit("first");
    let dir = tempfile::tempdir().unwrap();
    let release = dir.path().join("release.inc");
    std::fs::write(
        &release,
        "[user]\n\temail = release-bot@example.invalid\n\tsigningkey = RELEASEKEY\n",
    )
    .unwrap();
    repo.git(["config", "--unset-all", "user.email"]);
    repo.git(["config", "user.name", ""]);
    repo.git([
        "config",
        "includeIf.onbranch:release/**.path",
        release.to_str().unwrap(),
    ]);
    let runner = coral_core::process::GitRunner::discover().await.unwrap();
    let loc = coral_core::repo::RepoLocation::discover(&runner, repo.path())
        .await
        .unwrap();
    let settings = coral_app_lib::profile::ProfileSettings {
        user: Identity {
            name: None,
            email: Some("alice@example.invalid".to_owned()),
        },
        signing: coral_core::signing::SigningOverrides {
            key: Some("ALICEKEY".to_owned()),
            ..Default::default()
        },
        ..Default::default()
    };

    coral_app_lib::profile::apply_here(&runner, &loc, &settings)
        .await
        .unwrap();

    let own = |key: &str| repo.git(["config", "--local", "--no-includes", "--get", key]);
    assert_eq!(own("user.email"), "alice@example.invalid");
    assert_eq!(own("user.signingkey"), "ALICEKEY");
    repo.git(["checkout", "--quiet", "-b", "release/1"]);
    let read = |key: &str| repo.git(["config", "--get", key]);
    assert_eq!(read("user.email"), "release-bot@example.invalid");
    assert_eq!(read("user.signingkey"), "RELEASEKEY");
}

/// A profile that leaves the key to the repository leaves its working tree's own command and
/// helpers as they are: read as unset by the repository's file, they were cleared to say so,
/// and the whole profile was refused over a file it never touches.
#[tokio::test(flavor = "multi_thread")]
async fn a_profile_that_leaves_the_key_alone_applies_beside_the_working_tree_s_own() {
    use coral_core::ssh::SshOverrides;
    for (key, value) in [
        ("core.sshCommand", "ssh -i /k/wt"),
        ("credential.helper", "wt-helper"),
    ] {
        let repo = coral_core::testutil::TestRepo::new()
            .write("a.txt", "a\n")
            .commit("first");
        repo.git(["config", "extensions.worktreeConfig", "true"]);
        repo.git(["config", "--worktree", key, value]);
        let runner = coral_core::process::GitRunner::discover().await.unwrap();
        let loc = coral_core::repo::RepoLocation::discover(&runner, repo.path())
            .await
            .unwrap();
        let ssh = if key == "credential.helper" {
            SshOverrides {
                public_key: Some("/k/alice.pub".to_owned()),
                ..SshOverrides::default()
            }
        } else {
            SshOverrides {
                credential_helper: Some("store".to_owned()),
                ..SshOverrides::default()
            }
        };
        let settings = coral_app_lib::profile::ProfileSettings {
            user: Identity {
                name: Some("Alice".to_owned()),
                email: None,
            },
            ssh,
            ..Default::default()
        };

        coral_app_lib::profile::apply_here(&runner, &loc, &settings)
            .await
            .unwrap();

        let own = |key: &str| repo.git(["config", "--local", "--no-includes", "--get", key]);
        assert_eq!(own("user.name"), "Alice", "{key}");
        assert_eq!(repo.git(["config", "--get-all", key]), value, "{key}");
        if key == "core.sshCommand" {
            assert_eq!(own("credential.helper"), "store");
        }
    }
}

/// The identity is checked with the rest: an email written after an include that sets one
/// would take its place, and it went in unchecked ahead of the ssh and signing settings.
#[tokio::test(flavor = "multi_thread")]
async fn a_profile_whose_identity_would_be_refused_writes_none_of_it() {
    use coral_core::ssh::{SignsIn, SshOverrides};
    let repo = coral_core::testutil::TestRepo::new()
        .write("a.txt", "a\n")
        .commit("first");
    repo.git(["config", "--remove-section", "user"]);
    let dir = tempfile::tempdir().unwrap();
    let included = dir.path().join("id.inc");
    std::fs::write(&included, "[user]\n\temail = work@example.invalid\n").unwrap();
    repo.git(["config", "include.path", included.to_str().unwrap()]);
    let config = repo.path().join(".git/config");
    let before = std::fs::read_to_string(&config).unwrap();
    let runner = coral_core::process::GitRunner::discover().await.unwrap();
    let loc = coral_core::repo::RepoLocation::discover(&runner, repo.path())
        .await
        .unwrap();
    let settings = coral_app_lib::profile::ProfileSettings {
        user: Identity {
            name: Some("Alice".to_owned()),
            email: Some("alice@example.invalid".to_owned()),
        },
        ssh: SshOverrides {
            signs_in: SignsIn::Key {
                path: "/keys/alice".to_owned(),
            },
            public_key: None,
            credential_helper: None,
        },
        ..Default::default()
    };

    let refused = coral_app_lib::profile::apply_here(&runner, &loc, &settings)
        .await
        .unwrap_err();

    assert!(refused.to_string().contains("id.inc"), "{refused}");
    assert_eq!(std::fs::read_to_string(&config).unwrap(), before);
}

// One key of the repository's own file, `None` when it sets none.
fn own_value(repo: &coral_core::testutil::TestRepo, key: &str) -> Option<String> {
    let out = repo
        .command(["config", "--local", "--get", key])
        .output()
        .unwrap();
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

/// A profile naming only a signing key keeps the rest of the repository's signing: written as
/// given, it unset the repository's format, program and switches, and an ssh key went to gpg.
#[tokio::test(flavor = "multi_thread")]
async fn a_profile_naming_a_signing_key_alone_keeps_the_repositorys_other_signing() {
    let repo = coral_core::testutil::TestRepo::new()
        .write("a.txt", "a\n")
        .commit("first");
    repo.git(["config", "gpg.format", "ssh"]);
    repo.git(["config", "gpg.ssh.program", "/opt/signer/ssh-sign"]);
    repo.git(["config", "gpg.program", "/usr/bin/gpg2"]);
    repo.git(["config", "commit.gpgsign", "true"]);
    repo.git(["config", "tag.gpgSign", "true"]);
    let runner = coral_core::process::GitRunner::discover().await.unwrap();
    let loc = coral_core::repo::RepoLocation::discover(&runner, repo.path())
        .await
        .unwrap();
    let settings = coral_app_lib::profile::ProfileSettings {
        signing: coral_core::signing::SigningOverrides {
            key: Some("/keys/alice.pub".to_owned()),
            ..Default::default()
        },
        ..Default::default()
    };

    coral_app_lib::profile::apply_here(&runner, &loc, &settings)
        .await
        .unwrap();

    let own = |key: &str| own_value(&repo, key);
    assert_eq!(own("user.signingkey").as_deref(), Some("/keys/alice.pub"));
    assert_eq!(own("gpg.format").as_deref(), Some("ssh"));
    assert_eq!(
        own("gpg.ssh.program").as_deref(),
        Some("/opt/signer/ssh-sign")
    );
    assert_eq!(own("gpg.program").as_deref(), Some("/usr/bin/gpg2"));
    assert_eq!(own("commit.gpgsign").as_deref(), Some("true"));
    assert_eq!(own("tag.gpgSign").as_deref(), Some("true"));
}

/// One naming a format alone leaves the programs where they are: the repository's for the new
/// format was cleared, as the profile named none.
#[tokio::test(flavor = "multi_thread")]
async fn a_profile_naming_a_format_alone_leaves_the_repositorys_programs() {
    let repo = coral_core::testutil::TestRepo::new()
        .write("a.txt", "a\n")
        .commit("first");
    repo.git(["config", "gpg.format", "openpgp"]);
    repo.git(["config", "gpg.program", "/usr/bin/gpg2"]);
    repo.git(["config", "gpg.ssh.program", "/opt/signer/ssh-sign"]);
    let runner = coral_core::process::GitRunner::discover().await.unwrap();
    let loc = coral_core::repo::RepoLocation::discover(&runner, repo.path())
        .await
        .unwrap();
    let settings = coral_app_lib::profile::ProfileSettings {
        signing: coral_core::signing::SigningOverrides {
            format: Some(coral_core::signing::SigningFormat::Ssh),
            ..Default::default()
        },
        ..Default::default()
    };

    coral_app_lib::profile::apply_here(&runner, &loc, &settings)
        .await
        .unwrap();

    let own = |key: &str| own_value(&repo, key);
    assert_eq!(own("gpg.format").as_deref(), Some("ssh"));
    assert_eq!(own("gpg.program").as_deref(), Some("/usr/bin/gpg2"));
    assert_eq!(
        own("gpg.ssh.program").as_deref(),
        Some("/opt/signer/ssh-sign")
    );
}

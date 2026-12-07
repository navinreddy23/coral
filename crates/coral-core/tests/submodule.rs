//! Submodules, read from `.gitmodules` and the index rather than from `git submodule status`.

use coral_core::process::GitRunner;
use coral_core::repo::RepoLocation;
use coral_core::ssh::{SignsIn, SshOverrides, command_for};
use coral_core::submodule::{SuperprojectSsh, parse_gitlinks, parse_gitmodules};
use coral_core::testutil::TestRepo;

#[test]
fn a_repository_without_gitmodules_has_no_submodules() {
    let repo = TestRepo::new().write("a.txt", "a").commit("first");
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let runner = GitRunner::discover().await.unwrap();
        let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
        let submodules = loc.submodules(&runner).await.unwrap();
        assert!(submodules.is_empty(), "{submodules:?}");
    });
}

#[test]
fn a_declared_submodule_is_listed_with_the_commit_the_index_pins() {
    let inner = TestRepo::new().write("lib.txt", "v1").commit("inner");
    let inner_head = inner.git(["rev-parse", "HEAD"]).trim().to_owned();

    let repo = TestRepo::new().write("a.txt", "a").commit("first");
    repo.git([
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "add",
        inner.path().to_str().unwrap(),
        "external/dev-scripts",
    ]);
    let repo = repo.commit("add submodule");

    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let runner = GitRunner::discover().await.unwrap();
        let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
        let subs = loc.submodules(&runner).await.unwrap();

        assert_eq!(subs.len(), 1, "one submodule");
        let s = &subs[0];
        assert_eq!(s.path, "external/dev-scripts");
        assert_eq!(s.name, "external/dev-scripts");
        assert_eq!(s.pinned.as_deref(), Some(inner_head.as_str()));
        assert!(s.initialised, "`submodule add` clones it straight away");
    });
}

#[test]
fn a_path_with_a_space_survives_both_reads() {
    // The reason neither read goes through `git submodule status`: its ` (describe)` suffix
    // makes a path containing a space impossible to split off unambiguously.
    let config =
        b"submodule.my tools.path\nvendor/my tools\0submodule.my tools.url\nhttps://e.x/t\0";
    let subs = parse_gitmodules(config);
    assert_eq!(subs.len(), 1);
    assert_eq!(subs[0].name, "my tools");
    assert_eq!(subs[0].path, "vendor/my tools");
    assert_eq!(subs[0].url, "https://e.x/t");

    let links = parse_gitlinks(b"160000 abc123 0\tvendor/my tools\x00100644 def456 0\ta.txt\x00");
    assert_eq!(
        links.get("vendor/my tools").map(String::as_str),
        Some("abc123")
    );
    assert_eq!(links.len(), 1, "only gitlinks, not ordinary blobs");
}

#[test]
fn a_subsection_name_containing_dots_is_kept_whole() {
    // `submodule.<name>.path` splits from the ends, not on the second dot: a name is free to
    // contain them and routinely does when it is taken from a hostname or a path.
    let subs = parse_gitmodules(b"submodule.a.b.c.path\nvendor/x\0submodule.a.b.c.url\ng://u\0");
    assert_eq!(subs.len(), 1);
    assert_eq!(subs[0].name, "a.b.c");
    assert_eq!(subs[0].path, "vendor/x");
}

#[test]
fn a_declaration_without_a_path_is_dropped() {
    // Nothing to show in the sidebar and nowhere to open, so it is not a row.
    let subs = parse_gitmodules(b"submodule.orphan.url\nhttps://example.com/x\0");
    assert!(subs.is_empty(), "{subs:?}");
}

/// A superproject with one submodule, cloned and committed.
fn with_submodule() -> (
    coral_core::testutil::TestRepo,
    coral_core::testutil::TestRepo,
) {
    let inner = TestRepo::new().write("lib.txt", "v1").commit("inner one");
    let repo = TestRepo::new().write("a.txt", "a").commit("first");
    repo.git([
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "add",
        inner.path().to_str().unwrap(),
        "external/dev-scripts",
    ]);
    let repo = repo.commit("add the submodule");
    (repo, inner)
}

fn run<F, T>(f: F) -> T
where
    F: std::future::Future<Output = T>,
{
    tokio::runtime::Runtime::new().unwrap().block_on(f)
}

async fn located(repo: &coral_core::testutil::TestRepo) -> (GitRunner, RepoLocation) {
    let runner = GitRunner::discover().await.unwrap();
    let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
    (runner, loc)
}

// git keeps the file transport from submodules (CVE-2022-39253), and no repository's own setting
// reaches the clone `submodule add` runs; a `-c` on the command line does.
#[cfg(unix)]
async fn cloning_files(dir: &std::path::Path) -> GitRunner {
    use std::os::unix::fs::PermissionsExt;
    let git = dir.join("git");
    std::fs::write(
        &git,
        "#!/bin/sh\nexec git -c protocol.file.allow=always \"$@\"\n",
    )
    .unwrap();
    std::fs::set_permissions(&git, std::fs::Permissions::from_mode(0o755)).unwrap();
    // Run the moment it is written, the script can still be open in a child another test thread
    // forked meanwhile, and it cannot be run ("text file busy") until that child runs its own.
    for _ in 0..40 {
        if let Ok(runner) = GitRunner::at(git.clone()).await {
            return runner;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    GitRunner::at(git).await.unwrap()
}

#[test]
fn the_recorded_revision_is_read_from_inside_the_submodule() {
    // The superproject records an object id and nothing else, so the message can only come
    // from the submodule's own object store.
    let (repo, _inner) = with_submodule();
    let revision = run(async {
        let (runner, loc) = located(&repo).await;
        loc.submodule_revision(&runner, "external/dev-scripts")
            .await
            .unwrap()
    });

    let found = revision.expect("the submodule has a working copy");
    assert_eq!(found.summary, "inner one");
    assert_eq!(found.oid.len(), 40);
    assert!(found.in_sync, "it sits where the superproject pins it");
}

#[test]
fn a_submodule_that_has_moved_is_reported_out_of_sync() {
    let (repo, inner) = with_submodule();
    // Commit inside the submodule without recording it in the superproject.
    let at = repo.path().join("external/dev-scripts");
    std::fs::write(at.join("lib.txt"), "v2").unwrap();
    for args in [
        vec!["add", "-A"],
        vec!["commit", "--quiet", "-m", "inner two"],
    ] {
        assert!(
            std::process::Command::new("git")
                .args(&args)
                .current_dir(&at)
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_AUTHOR_NAME", "Coral Fixture")
                .env("GIT_AUTHOR_EMAIL", "fixture@coral.test")
                .env("GIT_COMMITTER_NAME", "Coral Fixture")
                .env("GIT_COMMITTER_EMAIL", "fixture@coral.test")
                .status()
                .unwrap()
                .success()
        );
    }
    let _ = &inner;

    let revision = run(async {
        let (runner, loc) = located(&repo).await;
        loc.submodule_revision(&runner, "external/dev-scripts")
            .await
            .unwrap()
    });
    let found = revision.expect("still has a working copy");
    assert_eq!(found.summary, "inner two");
    assert!(!found.in_sync, "the superproject still pins the old commit");
}

#[test]
fn a_submodule_with_no_working_copy_has_no_revision_to_report() {
    let (repo, _inner) = with_submodule();
    repo.git([
        "submodule",
        "deinit",
        "--force",
        "--",
        "external/dev-scripts",
    ]);

    let revision = run(async {
        let (runner, loc) = located(&repo).await;
        loc.submodule_revision(&runner, "external/dev-scripts")
            .await
            .unwrap()
    });
    assert!(revision.is_none(), "there is no object store to read");
}

#[test]
fn changing_the_url_writes_both_gitmodules_and_the_working_configuration() {
    // `set-url` alone commits the new URL but leaves the next fetch going to the old one;
    // `sync` is what copies it into the configuration git actually reads.
    let (repo, _inner) = with_submodule();
    run(async {
        let (runner, loc) = located(&repo).await;
        loc.submodule_set_url(
            &runner,
            "external/dev-scripts",
            "https://example.com/new.git",
        )
        .await
        .unwrap();
    });

    let declared = repo.git([
        "config",
        "--file",
        ".gitmodules",
        "--get",
        "submodule.external/dev-scripts.url",
    ]);
    assert_eq!(declared, "https://example.com/new.git");

    let effective = repo.git(["config", "--get", "submodule.external/dev-scripts.url"]);
    assert_eq!(
        effective, "https://example.com/new.git",
        "sync must copy it into the working configuration"
    );
}

/// What `.gitmodules` holds on disk that the index does not.
fn unstaged_gitmodules(repo: &TestRepo) -> String {
    repo.git(["diff", "--", ".gitmodules"])
}

#[test]
fn a_new_url_is_staged_as_adding_and_deleting_a_submodule_are() {
    // Left unstaged, the URL change was all `git rm` needed to refuse the delete that
    // followed it: it will not stage a `.gitmodules` that has changes of its own.
    let (repo, _inner) = with_submodule();
    run(async {
        let (runner, loc) = located(&repo).await;
        loc.submodule_set_url(
            &runner,
            "external/dev-scripts",
            "https://example.com/new.git",
        )
        .await
        .unwrap();
    });

    assert_eq!(unstaged_gitmodules(&repo), "");
    assert!(
        repo.git(["diff", "--cached", "--", ".gitmodules"])
            .contains("+\turl = https://example.com/new.git"),
        "the new URL is staged"
    );
}

#[test]
fn a_new_url_leaves_an_edit_made_by_hand_unstaged() {
    // Staging the file would take the hand edit with it, into a commit nobody asked for.
    let (repo, _inner) = with_submodule();
    let declared = std::fs::read_to_string(repo.path().join(".gitmodules")).unwrap();
    std::fs::write(
        repo.path().join(".gitmodules"),
        format!("{declared}\tbranch = main\n"),
    )
    .unwrap();
    run(async {
        let (runner, loc) = located(&repo).await;
        loc.submodule_set_url(
            &runner,
            "external/dev-scripts",
            "https://example.com/new.git",
        )
        .await
        .unwrap();
    });

    let unstaged = unstaged_gitmodules(&repo);
    assert!(unstaged.contains("+\tbranch = main"), "{unstaged}");
    assert!(
        unstaged.contains("+\turl = https://example.com/new.git"),
        "{unstaged}"
    );
}

#[test]
fn a_url_change_then_a_delete_removes_the_submodule() {
    let (repo, _inner) = with_submodule();
    run(async {
        let (runner, loc) = located(&repo).await;
        loc.submodule_set_url(
            &runner,
            "external/dev-scripts",
            "https://example.com/new.git",
        )
        .await
        .unwrap();
        loc.submodule_remove(&runner, "external/dev-scripts", true)
            .await
            .unwrap();
    });

    assert!(!repo.path().join("external/dev-scripts").exists());
    assert_eq!(repo.git(["ls-files", "--", "external/dev-scripts"]), "");
}

#[test]
fn a_delete_git_refuses_leaves_the_submodule_as_it_was() {
    // `deinit` empties the working copy and drops the configuration before `git rm` gets its
    // say; when `rm` then refused, the submodule was left half deleted and no longer cloned.
    let (repo, _inner) = with_submodule();
    let declared = std::fs::read_to_string(repo.path().join(".gitmodules")).unwrap();
    std::fs::write(
        repo.path().join(".gitmodules"),
        format!("{declared}\tbranch = main\n"),
    )
    .unwrap();
    let refused = run(async {
        let (runner, loc) = located(&repo).await;
        loc.submodule_remove(&runner, "external/dev-scripts", true)
            .await
    });

    assert!(
        refused.is_err(),
        "git refuses to stage a .gitmodules with changes of its own"
    );
    assert!(repo.path().join("external/dev-scripts/lib.txt").exists());
    assert_ne!(
        repo.git(["config", "--get", "submodule.external/dev-scripts.url"]),
        "",
        "the configuration deinit drops is still there"
    );
}

#[test]
fn removing_a_submodule_takes_its_working_copy_its_entry_and_its_clone() {
    // All three, because leaving the clone behind is what makes adding it back at the same
    // path fail with "already exists in the index".
    let (repo, _inner) = with_submodule();
    let module = repo.path().join(".git/modules/external/dev-scripts");
    assert!(module.exists(), "the clone is there to begin with");

    run(async {
        let (runner, loc) = located(&repo).await;
        loc.submodule_remove(&runner, "external/dev-scripts", true)
            .await
            .unwrap();
    });

    assert!(!repo.path().join("external/dev-scripts").exists());
    assert!(!module.exists(), "the clone under .git/modules goes too");
    let listed = run(async {
        let (runner, loc) = located(&repo).await;
        loc.submodules(&runner).await.unwrap()
    });
    assert!(listed.is_empty(), "{listed:?}");
}

/// git reads a path as a pattern as well, and `lib[1]` matches `lib1`: removing the submodule
/// took the file beside it off the disk and out of the index with it.
#[test]
fn removing_a_submodule_named_like_a_pattern_removes_nothing_the_pattern_also_matches() {
    let inner = TestRepo::new().write("lib.txt", "v1").commit("inner one");
    let repo = TestRepo::new().write("a.txt", "a").commit("first");
    // Before the file: `submodule add` reads the path as a pattern too, and refuses it as
    // already in the index once `lib1` is.
    repo.git([
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "add",
        inner.path().to_str().unwrap(),
        "lib[1]",
    ]);
    let repo = repo
        .commit("add the submodule")
        .write("lib1", "not a submodule\n")
        .commit("a file the pattern matches");

    run(async {
        let (runner, loc) = located(&repo).await;
        loc.submodule_remove(&runner, "lib[1]", true).await.unwrap();
    });

    assert!(!repo.path().join("lib[1]").exists(), "the submodule went");
    assert!(
        repo.path().join("lib1").exists(),
        "the file beside it stayed"
    );
    assert_eq!(repo.git(["ls-files", "--", ":(literal)lib1"]), "lib1");
}

/// git's `rm` drops a submodule's `.gitmodules` stanza through a section matcher that stops at
/// the first `]`, quoted or not, so the stanza of `lib[1]` stayed and the deleted submodule was
/// listed again as one not yet cloned.
#[test]
fn removing_a_submodule_with_a_bracket_in_its_name_leaves_it_undeclared() {
    let inner = TestRepo::new().write("lib.txt", "v1").commit("inner one");
    let repo = TestRepo::new().write("a.txt", "a").commit("first");
    for path in ["lib[1]", "other"] {
        repo.git([
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            inner.path().to_str().unwrap(),
            path,
        ]);
    }
    let repo = repo.commit("add two submodules");

    let listed = run(async {
        let (runner, loc) = located(&repo).await;
        loc.submodule_remove(&runner, "lib[1]", true).await.unwrap();
        loc.submodules(&runner).await.unwrap()
    });

    let paths: Vec<&str> = listed.iter().map(|s| s.path.as_str()).collect();
    assert_eq!(paths, ["other"]);
    assert_eq!(
        repo.git(["config", "-f", ".gitmodules", "--get-regexp", r"\.path$"]),
        "submodule.other.path other"
    );
    assert_eq!(repo.git(["diff", "--name-only", "--", ".gitmodules"]), "");
    assert_eq!(
        repo.git(["diff", "--cached", "--name-only", "--", ".gitmodules"]),
        ".gitmodules"
    );
}

#[test]
fn an_update_to_the_branch_tip_is_a_different_operation_from_one_to_the_recorded_commit() {
    // Without --remote git checks out what the superproject records; with it, git fetches the
    // configured branch and moves to its tip, which changes what will be recorded next.
    let (repo, inner) = with_submodule();
    let pinned = run(async {
        let (runner, loc) = located(&repo).await;
        loc.submodules(&runner).await.unwrap()[0].pinned.clone()
    });

    // git refuses the `file` transport for submodules by default — CVE-2022-39253 — and Coral
    // does not override that: a user who wants a local submodule URL allows it themselves. It
    // has to be set inside the submodule, since that is where the fetch actually runs; setting
    // it on the superproject alone leaves the fetch refusing.
    assert!(
        std::process::Command::new("git")
            .args(["config", "protocol.file.allow", "always"])
            .current_dir(repo.path().join("external/dev-scripts"))
            .status()
            .unwrap()
            .success()
    );

    // A new commit on the submodule's own default branch.
    let inner = inner.write("lib.txt", "v2").commit("inner two");
    let tip = inner.git(["rev-parse", "HEAD"]);
    let branch = inner.git(["branch", "--show-current"]);
    repo.git([
        "config",
        "--file",
        ".gitmodules",
        "submodule.external/dev-scripts.branch",
        &branch,
    ]);

    run(async {
        let (runner, loc) = located(&repo).await;
        loc.submodule_init(&runner, &["external/dev-scripts".to_owned()], false, false)
            .await
            .unwrap();
        let at = loc
            .submodule_revision(&runner, "external/dev-scripts")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            Some(at.oid.clone()),
            pinned,
            "without --remote it stays on the recorded commit"
        );

        loc.submodule_init(&runner, &["external/dev-scripts".to_owned()], false, true)
            .await
            .unwrap();
        let moved = loc
            .submodule_revision(&runner, "external/dev-scripts")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(moved.oid, tip, "with --remote it moves to the branch tip");
        assert!(!moved.in_sync, "and the superproject has not recorded that");
    });
}

/// A superproject with two submodules, so one can be given a key the other does not have.
fn with_two_submodules() -> (TestRepo, TestRepo, TestRepo) {
    let one = TestRepo::new().write("lib.txt", "v1").commit("one");
    let two = TestRepo::new().write("tool.txt", "v1").commit("two");
    let repo = TestRepo::new().write("a.txt", "a").commit("first");
    for (inner, at) in [(&one, "external/dev-scripts"), (&two, "vendor/tool")] {
        repo.git([
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            inner.path().to_str().unwrap(),
            at,
        ]);
    }
    (repo.commit("add the submodules"), one, two)
}

/// What a submodule's own clone records, which is what a fetch from inside it will read.
fn recorded_key(repo: &TestRepo, at: &str) -> Option<String> {
    let out = repo
        .command(["-C", at, "config", "--local", "--get", "core.sshCommand"])
        .output()
        .expect("spawn git");
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

fn pin(repo: &TestRepo, key: Option<&str>) {
    run(async {
        let (runner, loc) = located(repo).await;
        loc.set_ssh_local(
            &runner,
            &SshOverrides {
                signs_in: key.map_or(SignsIn::Inherit, |path| SignsIn::Key {
                    path: path.to_owned(),
                }),
                ..SshOverrides::default()
            },
        )
        .await
        .unwrap();
    });
}

#[test]
fn a_submodule_is_reached_with_the_key_the_superproject_is_pinned_to() {
    // The bug this exists for: git runs the submodule's clone in the submodule's own
    // configuration, so the key the superproject was cloned with is not read at all, and a
    // private submodule is fetched as whoever the agent offers first.
    let (repo, _inner) = with_submodule();
    let key = repo.path().join("keys/work").display().to_string();
    pin(&repo, Some(&key));

    run(async {
        let (runner, loc) = located(&repo).await;
        loc.submodule_init(&runner, &["external/dev-scripts".to_owned()], false, false)
            .await
            .unwrap();
    });

    assert_eq!(
        recorded_key(&repo, "external/dev-scripts"),
        Some(command_for(&key)),
        "a fetch from inside the submodule has to find the key too"
    );
}

/// Read as its key, a command with a key and something more was handed on as Coral's pin of
/// the key, and the submodule lost the rest: here the port its server listens on.
#[test]
fn a_submodule_is_reached_with_the_superprojects_own_command_as_it_is_written() {
    let (repo, _inner) = with_submodule();
    let written = "ssh -i /keys/work -p 2222";
    repo.git(["config", "core.sshCommand", written]);

    run(async {
        let (runner, loc) = located(&repo).await;
        loc.submodule_init(&runner, &["external/dev-scripts".to_owned()], false, false)
            .await
            .unwrap();
    });

    assert_eq!(
        recorded_key(&repo, "external/dev-scripts").as_deref(),
        Some(written)
    );
}

#[test]
fn a_submodule_given_a_key_of_its_own_is_reached_with_that_one() {
    // And its sibling is not: the pin is per submodule, so updating both in one go cannot be
    // one command carrying one environment.
    let (repo, _one, _two) = with_two_submodules();
    let repo_key = repo.path().join("keys/work").display().to_string();
    let own_key = repo.path().join("keys/vendor").display().to_string();
    pin(&repo, Some(&repo_key));

    run(async {
        let (runner, loc) = located(&repo).await;
        loc.set_submodule_ssh(&runner, "vendor/tool", Some(&own_key))
            .await
            .unwrap();
        loc.submodule_init(&runner, &[], false, false)
            .await
            .unwrap();
    });

    assert_eq!(
        recorded_key(&repo, "vendor/tool"),
        Some(command_for(&own_key)),
        "the one with its own key"
    );
    assert_eq!(
        recorded_key(&repo, "external/dev-scripts"),
        Some(command_for(&repo_key)),
        "and the other still takes the repository's"
    );
}

#[test]
fn a_repository_that_sets_nothing_leaves_its_submodules_to_the_app_level() {
    // Saying nothing is the whole point: an empty `core.sshCommand` still shadows whatever the
    // user set by hand, so a repository that pins nothing must write nothing anywhere.
    let (repo, _inner) = with_submodule();

    run(async {
        let (runner, loc) = located(&repo).await;
        loc.submodule_init(&runner, &["external/dev-scripts".to_owned()], false, false)
            .await
            .unwrap();
    });

    assert_eq!(recorded_key(&repo, "external/dev-scripts"), None);
}

/// A command written by hand in the submodule's own clone, and a superproject that hands it
/// nothing: the update unset it, though nobody had chosen anything there.
#[test]
fn a_submodules_own_command_stays_when_the_superproject_hands_it_nothing() {
    let (repo, _inner) = with_submodule();
    let at = "external/dev-scripts";
    let own = "ssh -o ServerAliveInterval=30";
    repo.git(["-C", at, "config", "core.sshCommand", own]);

    run(async {
        let (runner, loc) = located(&repo).await;
        loc.submodule_init(&runner, &[at.to_owned()], false, false)
            .await
            .unwrap();
    });

    assert_eq!(recorded_key(&repo, at).as_deref(), Some(own));
}

/// The superproject's own command, handed down whole, and then removed there: the submodule
/// kept signing in as that command did, which is the wrong account the clearing is for.
#[test]
fn a_command_handed_down_is_cleared_when_the_superproject_drops_it() {
    let (repo, _inner) = with_submodule();
    let at = "external/dev-scripts";
    repo.git(["config", "core.sshCommand", "ssh -i /keys/work -p 2222"]);
    let update = || {
        run(async {
            let (runner, loc) = located(&repo).await;
            loc.submodule_init(&runner, &[at.to_owned()], false, false)
                .await
                .unwrap();
        });
    };
    update();
    repo.git(["config", "--unset", "core.sshCommand"]);

    update();

    assert_eq!(recorded_key(&repo, at), None);
}

/// A key or the agent chosen in the submodule's own settings, which write the same shapes Coral
/// hands down: an update from a superproject that chose nothing unset them, and the submodule
/// signed in through the app level instead, as whichever account that is.
#[test]
fn a_choice_made_in_the_submodules_own_settings_stays_when_nothing_is_handed() {
    for own in [command_for("/keys/own"), "ssh".to_owned()] {
        let (repo, _inner) = with_submodule();
        let at = "external/dev-scripts";
        repo.git(["-C", at, "config", "core.sshCommand", own.as_str()]);

        run(async {
            let (runner, loc) = located(&repo).await;
            loc.submodule_init(&runner, &[at.to_owned()], false, false)
                .await
                .unwrap();
        });

        assert_eq!(recorded_key(&repo, at), Some(own));
    }
}

/// A key handed down, then a file the clone includes after it setting a command of the user's
/// own, and the superproject drops the key: compared through the include, the key looked like
/// the user's choice and stayed in the clone's own file, its note gone, to sign in again once the
/// include went.
#[test]
fn a_key_handed_down_behind_an_include_is_cleared_when_the_superproject_drops_it() {
    let (repo, _inner) = with_submodule();
    let at = "external/dev-scripts";
    let own = "ssh -o ServerAliveInterval=30";
    repo.git(["config", "core.sshCommand", &command_for("/keys/work")]);
    let update = || {
        run(async {
            let (runner, loc) = located(&repo).await;
            loc.submodule_init(&runner, &[at.to_owned()], false, false)
                .await
                .unwrap();
        });
    };
    update();
    let include = repo.path().join("own.inc");
    std::fs::write(&include, format!("[core]\n\tsshCommand = {own}\n")).unwrap();
    repo.git([
        "-C",
        at,
        "config",
        "include.path",
        include.to_str().unwrap(),
    ]);
    repo.git(["config", "--unset", "core.sshCommand"]);

    update();

    let in_own_file = repo
        .command([
            "-C",
            at,
            "config",
            "--local",
            "--no-includes",
            "--get",
            "core.sshCommand",
        ])
        .output()
        .expect("spawn git");
    assert!(!in_own_file.status.success(), "{in_own_file:?}");
    assert_eq!(
        repo.git(["-C", at, "config", "--get", "core.sshCommand"]),
        own
    );
}

/// The superproject's working tree reads its own `config.worktree` over the repository's file,
/// and the submodule was handed the file's: here the key the working tree moved off.
#[test]
fn a_submodule_is_handed_what_the_superproject_s_working_tree_reads() {
    let (repo, _inner) = with_submodule();
    let at = "external/dev-scripts";
    repo.git(["config", "extensions.worktreeConfig", "true"]);
    repo.git(["config", "core.sshCommand", &command_for("/keys/repo")]);
    repo.git([
        "config",
        "--worktree",
        "core.sshCommand",
        &command_for("/keys/tree"),
    ]);

    run(async {
        let (runner, loc) = located(&repo).await;
        loc.submodule_init(&runner, &[at.to_owned()], false, false)
            .await
            .unwrap();
    });

    assert_eq!(recorded_key(&repo, at), Some(command_for("/keys/tree")));
}

/// A `.git` in the submodule's path that git does not take for a repository sent discovery up
/// to the superproject, and the submodule's key went over the superproject's own command.
#[test]
fn a_key_for_a_submodule_with_a_broken_clone_goes_nowhere_else() {
    let (repo, _inner) = with_submodule();
    let at = "external/dev-scripts";
    let own = "ssh -o ServerAliveInterval=30 -i /keys/superproject";
    repo.git(["config", "core.sshCommand", own]);
    repo.git(["submodule", "deinit", "--quiet", "--force", at]);
    std::fs::create_dir_all(repo.path().join(at).join(".git")).unwrap();

    run(async {
        let (runner, loc) = located(&repo).await;
        loc.set_submodule_ssh(&runner, at, Some("/keys/submodule-only"))
            .await
            .unwrap();
    });

    assert_eq!(repo.git(["config", "--local", "core.sshCommand"]), own);
    let note = repo
        .command(["config", "--local", "--get", "coral.handedSshCommand"])
        .output()
        .expect("spawn git");
    assert!(!note.status.success(), "{note:?}");
}

/// A submodule's path, or a folder above it, replaced by a link to a clone of the user's own:
/// git will not use it as the submodule, and the superproject's key went over that clone's own
/// command.
#[cfg(unix)]
#[test]
fn a_key_for_a_submodule_reached_through_a_link_goes_nowhere() {
    for linked in ["external/dev-scripts", "external"] {
        let (repo, inner) = with_submodule();
        let at = "external/dev-scripts";
        let elsewhere = tempfile::tempdir().unwrap();
        let mine = elsewhere.path().join("external/dev-scripts");
        inner.git(["clone", "--quiet", ".", mine.to_str().unwrap()]);
        let own = "ssh -i /keys/personal -p 2222";
        let config = |args: &[&str]| {
            std::process::Command::new("git")
                .arg("-C")
                .arg(&mine)
                .args(["config", "--local"])
                .args(args)
                .output()
                .expect("spawn git")
        };
        config(&["core.sshCommand", own]);
        repo.git(["submodule", "deinit", "--quiet", "--force", at]);
        std::fs::remove_dir_all(repo.path().join(linked)).unwrap();
        std::os::unix::fs::symlink(elsewhere.path().join(linked), repo.path().join(linked))
            .unwrap();

        run(async {
            let (runner, loc) = located(&repo).await;
            loc.set_submodule_ssh(&runner, at, Some("/keys/work"))
                .await
                .unwrap();
        });

        let kept = config(&["--get", "core.sshCommand"]);
        assert_eq!(
            String::from_utf8_lossy(&kept.stdout).trim(),
            own,
            "{linked}"
        );
        assert!(
            !config(&["--get", "coral.handedSshCommand"])
                .status
                .success()
        );
    }
}

/// A path `.gitmodules` names that the index holds no submodule at is not a submodule to git:
/// a repository of the user's own there had its command replaced by the superproject's.
#[test]
fn a_key_goes_to_no_repository_the_index_holds_no_submodule_at() {
    let (repo, inner) = with_submodule();
    repo.git([
        "config",
        "-f",
        ".gitmodules",
        "submodule.tool.path",
        "vendor/tool",
    ]);
    repo.git([
        "config",
        "-f",
        ".gitmodules",
        "submodule.tool.url",
        inner.path().to_str().unwrap(),
    ]);
    let repo = repo.commit("declare a tool");
    let mine = repo.path().join("vendor/tool");
    std::fs::create_dir_all(&mine).unwrap();
    let own = "ssh -o ProxyJump=bastion.invalid";
    let config = |args: &[&str]| {
        std::process::Command::new("git")
            .arg("-C")
            .arg(&mine)
            .args(args)
            .output()
            .expect("spawn git")
    };
    config(&["init", "--quiet"]);
    config(&["config", "core.sshCommand", own]);

    run(async {
        let (runner, loc) = located(&repo).await;
        loc.set_submodule_ssh(&runner, "vendor/tool", Some("/keys/work"))
            .await
            .unwrap();
    });

    let kept = config(&["config", "--get", "core.sshCommand"]);
    assert_eq!(String::from_utf8_lossy(&kept.stdout).trim(), own);
    assert!(
        !config(&["config", "--get", "coral.handedSshCommand"])
            .status
            .success()
    );
}

/// A key handed down and then dropped in the superproject still goes from the submodule.
#[test]
fn a_key_handed_down_is_cleared_when_the_superproject_drops_it() {
    let (repo, _inner) = with_submodule();
    let at = "external/dev-scripts";
    repo.git(["config", "core.sshCommand", &command_for("/keys/work")]);
    let update = || {
        run(async {
            let (runner, loc) = located(&repo).await;
            loc.submodule_init(&runner, &[at.to_owned()], false, false)
                .await
                .unwrap();
        });
    };
    update();
    assert_eq!(recorded_key(&repo, at), Some(command_for("/keys/work")));
    repo.git(["config", "--unset", "core.sshCommand"]);

    update();

    assert_eq!(recorded_key(&repo, at), None);
}

#[test]
fn a_repository_that_chose_the_agent_hands_its_submodules_the_agent() {
    // The agent chosen here over a key every repository is pinned to is a command naming no
    // key. Handed nothing, the submodule's git would read that app-level pin instead.
    let (repo, _inner) = with_submodule();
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
        let at = "external/dev-scripts";
        loc.submodule_init(&runner, &[at.to_owned()], false, false)
            .await
            .unwrap();
        assert_eq!(recorded_key(&repo, at).as_deref(), Some("ssh"));
        assert_eq!(
            loc.submodule_ssh(&runner, at).await.unwrap().inherited,
            SuperprojectSsh::Command {
                command: "ssh".to_owned()
            }
        );
    });
}

#[test]
fn a_key_the_repository_no_longer_uses_is_cleared_from_the_submodule() {
    // A submodule left holding a key the superproject has moved off authenticates as the wrong
    // account, which is the failure the pin exists to prevent.
    let (repo, _inner) = with_submodule();
    let key = repo.path().join("keys/work").display().to_string();
    pin(&repo, Some(&key));
    run(async {
        let (runner, loc) = located(&repo).await;
        loc.submodule_init(&runner, &["external/dev-scripts".to_owned()], false, false)
            .await
            .unwrap();
    });
    assert_eq!(
        recorded_key(&repo, "external/dev-scripts"),
        Some(command_for(&key))
    );

    pin(&repo, None);
    run(async {
        let (runner, loc) = located(&repo).await;
        loc.submodule_init(&runner, &["external/dev-scripts".to_owned()], false, false)
            .await
            .unwrap();
    });

    assert_eq!(recorded_key(&repo, "external/dev-scripts"), None);
}

#[test]
fn choosing_a_key_reaches_a_submodule_that_is_already_cloned() {
    // A fetch from inside a submodule reads that submodule's config and nothing else, so a
    // choice that waited for the next update would leave it on the account just moved off.
    let (repo, _inner) = with_submodule();
    let repo_key = repo.path().join("keys/work").display().to_string();
    let own_key = repo.path().join("keys/vendor").display().to_string();
    pin(&repo, Some(&repo_key));

    run(async {
        let (runner, loc) = located(&repo).await;
        let at = "external/dev-scripts";
        loc.set_submodule_ssh(&runner, at, Some(&own_key))
            .await
            .unwrap();
        assert_eq!(recorded_key(&repo, at), Some(command_for(&own_key)));

        loc.set_submodule_ssh(&runner, at, None).await.unwrap();
        assert_eq!(
            recorded_key(&repo, at),
            Some(command_for(&repo_key)),
            "clearing it puts the repository's key back, not nothing"
        );
    });
}

#[test]
fn a_submodules_own_key_reads_back_and_clears() {
    let (repo, _inner) = with_submodule();
    let repo_key = repo.path().join("keys/work").display().to_string();
    let own_key = repo.path().join("keys/vendor").display().to_string();
    pin(&repo, Some(&repo_key));

    run(async {
        let (runner, loc) = located(&repo).await;
        let at = "external/dev-scripts";

        let before = loc.submodule_ssh(&runner, at).await.unwrap();
        assert_eq!(before.key, None, "it inherits until it is told otherwise");
        let inherited = SuperprojectSsh::Key {
            path: repo_key.clone(),
        };
        assert_eq!(before.inherited, inherited);

        loc.set_submodule_ssh(&runner, at, Some(&own_key))
            .await
            .unwrap();
        let after = loc.submodule_ssh(&runner, at).await.unwrap();
        assert_eq!(after.key.as_deref(), Some(own_key.as_str()));
        assert_eq!(after.inherited, inherited, "and still says what it left");

        loc.set_submodule_ssh(&runner, at, None).await.unwrap();
        assert_eq!(loc.submodule_ssh(&runner, at).await.unwrap().key, None);

        // The setting is keyed by the `.gitmodules` name, not the path, so it is stored where
        // git stores everything else about this submodule.
        let err = loc.submodule_ssh(&runner, "no/such").await.unwrap_err();
        assert_eq!(err.code(), "refused");
    });
}

#[test]
fn a_url_that_cannot_be_reached_adds_nothing() {
    // git clones before it writes anything, so a failed add leaves no stanza, no gitlink and no
    // clone behind — any of which would make the next attempt at the same path fail for a
    // reason that has nothing to do with the URL.
    let repo = TestRepo::new().write("a.txt", "a").commit("first");
    let missing = repo.path().join("no-such-repository");
    run(async {
        let (runner, loc) = located(&repo).await;
        let err = loc
            .submodule_add(
                &runner,
                missing.to_str().unwrap(),
                Some("vendor/lib"),
                None,
                None,
            )
            .await
            .unwrap_err();
        assert_eq!(err.code(), "git_error", "{err}");
        let listed = loc.submodules(&runner).await.unwrap();
        assert!(listed.is_empty(), "{listed:?}");
    });

    assert!(!repo.path().join(".gitmodules").exists());
    assert!(!repo.path().join("vendor/lib").exists());
    assert!(!repo.path().join(".git/modules/vendor/lib").exists());
    assert_eq!(repo.git(["status", "--porcelain"]), "", "nothing staged");
}

#[test]
fn a_bare_repository_has_nowhere_to_add_a_submodule() {
    let source = TestRepo::new().write("a.txt", "a").commit("first");
    let bare = source.path().join("bare.git");
    source.git(["clone", "--quiet", "--bare", ".", bare.to_str().unwrap()]);
    run(async {
        let runner = GitRunner::discover().await.unwrap();
        let loc = RepoLocation::discover(&runner, &bare).await.unwrap();
        let err = loc
            .submodule_add(&runner, source.path().to_str().unwrap(), None, None, None)
            .await
            .unwrap_err();
        assert_eq!(err.code(), "refused", "{err}");
    });
}

#[test]
fn initialising_some_submodules_leaves_the_others_where_they_are() {
    // Cloning the ones with no working copy is not a request to move the ones that have one: a
    // submodule moved on purpose stays where it was put.
    let (repo, _one, _two) = with_two_submodules();
    std::fs::write(repo.path().join("external/dev-scripts/lib.txt"), "v2").unwrap();
    let moved = repo
        .command([
            "-C",
            "external/dev-scripts",
            "commit",
            "--quiet",
            "-am",
            "moved on purpose",
        ])
        .status()
        .unwrap();
    assert!(moved.success());
    repo.git(["submodule", "deinit", "--force", "vendor/tool"]);

    run(async {
        let (runner, loc) = located(&repo).await;
        loc.submodule_init(&runner, &["vendor/tool".to_owned()], true, false)
            .await
            .unwrap();
        let tool = loc
            .submodule_revision(&runner, "vendor/tool")
            .await
            .unwrap();
        assert!(tool.is_some_and(|t| t.in_sync), "the absent one is cloned");
        let scripts = loc
            .submodule_revision(&runner, "external/dev-scripts")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(scripts.summary, "moved on purpose");
    });
}

#[test]
fn a_path_among_several_that_is_no_submodule_is_refused() {
    let (repo, _one, _two) = with_two_submodules();
    run(async {
        let (runner, loc) = located(&repo).await;
        let err = loc
            .submodule_init(
                &runner,
                &["vendor/tool".to_owned(), "nowhere".to_owned()],
                true,
                false,
            )
            .await
            .unwrap_err();
        assert_eq!(err.code(), "refused", "{err}");
    });
}

#[test]
fn a_submodule_that_cannot_be_cloned_does_not_leave_the_others_empty() {
    // git clones every submodule it is given before it checks any of them out, and one failed
    // clone aborts the rest. A submodule that only needed checking out was left registered with
    // nothing in it and every file staged as deleted — and no later update put the files back,
    // since its HEAD was already the commit recorded.
    let (repo, _one, _two) = with_two_submodules();
    repo.git(["submodule", "deinit", "--force", "--all"]);
    // dev-scripts comes back from the clone kept under .git/modules; tool has to be cloned
    // again, from somewhere that is not there.
    std::fs::remove_dir_all(repo.path().join(".git/modules/vendor/tool")).unwrap();
    let missing = repo.path().join("no-such-repository");
    repo.git([
        "config",
        "-f",
        ".gitmodules",
        "submodule.vendor/tool.url",
        missing.to_str().unwrap(),
    ]);

    run(async {
        let (runner, loc) = located(&repo).await;
        let paths = ["external/dev-scripts".to_owned(), "vendor/tool".to_owned()];
        let err = loc
            .submodule_init(&runner, &paths, true, false)
            .await
            .unwrap_err();
        // "update 2 submodules failed" read as though neither had been, when one was.
        let said = err.to_string();
        assert!(
            said.contains("external/dev-scripts is updated, vendor/tool is not"),
            "{said}"
        );
        assert!(
            said.contains("no-such-repository"),
            "with git's reason: {said}"
        );
    });

    assert!(
        repo.path().join("external/dev-scripts/lib.txt").exists(),
        "the one that could be checked out is"
    );
    let inside = repo
        .command(["-C", "external/dev-scripts", "status", "--porcelain"])
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&inside.stdout),
        "",
        "with nothing staged in it"
    );
}

#[test]
fn updating_every_submodule_passes_over_a_declaration_with_nothing_recorded() {
    // A `.gitmodules` entry whose gitlink was removed without it: git's own update never sees
    // it, and naming it fails the whole update with "did not match any file(s) known to git".
    let (repo, one, _two) = with_two_submodules();
    repo.git(["submodule", "deinit", "--force", "--all"]);
    for (key, value) in [
        ("submodule.gone.path", "gone"),
        ("submodule.gone.url", one.path().to_str().unwrap()),
    ] {
        repo.git(["config", "-f", ".gitmodules", key, value]);
    }

    run(async {
        let (runner, loc) = located(&repo).await;
        loc.submodule_init(&runner, &[], true, false).await.unwrap();
    });
    assert!(repo.path().join("external/dev-scripts/lib.txt").exists());
    assert!(repo.path().join("vendor/tool/tool.txt").exists());
}

#[test]
fn updating_every_submodule_keeps_to_the_ones_submodule_active_names() {
    // What `git clone --recurse-submodules=external/dev-scripts` leaves: one submodule wanted.
    // Naming each declared path in turn initialised the other as well, and switched it on.
    let (repo, _one, _two) = with_two_submodules();
    repo.git(["submodule", "deinit", "--force", "--all"]);
    repo.git(["config", "submodule.active", "external/dev-scripts"]);

    run(async {
        let (runner, loc) = located(&repo).await;
        loc.submodule_init(&runner, &[], true, false).await.unwrap();
    });
    assert!(repo.path().join("external/dev-scripts/lib.txt").exists());
    assert!(
        !repo.path().join("vendor/tool/tool.txt").exists(),
        "a submodule submodule.active leaves out was cloned"
    );
    let switched_on = repo
        .command(["config", "--get", "submodule.vendor/tool.active"])
        .output()
        .unwrap();
    assert!(!switched_on.status.success(), "and was marked active");
}

#[test]
fn updating_every_submodule_leaves_one_switched_off_alone() {
    // With no `submodule.active` in the config, `git submodule init` initialises every declared
    // submodule and switches back on one marked `submodule.<name>.active=false`: the update then
    // moved it to the recorded commit, and the config said it was on again.
    let (repo, _one, _two) = with_two_submodules();
    repo.git(["config", "submodule.vendor/tool.active", "false"]);
    repo.git([
        "-C",
        "vendor/tool",
        "-c",
        "commit.gpgsign=false",
        "commit",
        "--allow-empty",
        "-m",
        "drift",
    ]);
    let drifted = repo.git(["-C", "vendor/tool", "rev-parse", "HEAD"]);

    run(async {
        let (runner, loc) = located(&repo).await;
        loc.submodule_init(&runner, &[], true, false).await.unwrap();
    });
    assert_eq!(
        repo.git(["-C", "vendor/tool", "rev-parse", "HEAD"]),
        drifted,
        "a submodule switched off was moved"
    );
    assert_eq!(
        repo.git(["config", "--get", "submodule.vendor/tool.active"]),
        "false",
        "and switched back on"
    );
}

/// git keeps a clone under the submodule's name, which a `git mv` or `--name` makes other than
/// its path: removed by its path, another submodule's clone went, its unpushed work with it, and
/// the one removed stayed behind.
#[test]
fn removing_a_submodule_takes_its_own_clone_not_one_named_as_its_path() {
    let inner = TestRepo::new().write("lib.txt", "v1").commit("inner one");
    let url = inner.path().to_str().unwrap();
    let repo = TestRepo::new().write("a.txt", "a").commit("first");
    let file = [
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "add",
        "--name",
    ];
    repo.git([&file[..], &["x", url, "lib"]].concat());
    repo.git([&file[..], &["lib", url, "vendor/lib"]].concat());
    let repo = repo.commit("add two submodules");
    std::fs::write(repo.path().join("vendor/lib/work.txt"), "unpushed\n").unwrap();
    repo.git(["-C", "vendor/lib", "add", "work.txt"]);
    repo.git([
        "-C",
        "vendor/lib",
        "commit",
        "--quiet",
        "-m",
        "unpushed work",
    ]);

    run(async {
        let (runner, loc) = located(&repo).await;
        loc.submodule_remove(&runner, "lib", false).await.unwrap();
    });

    assert!(
        !repo.path().join(".git/modules/x").exists(),
        "its own clone went"
    );
    assert!(
        repo.path().join(".git/modules/lib").exists(),
        "the other's stayed"
    );
    assert_eq!(
        repo.git(["-C", "vendor/lib", "log", "-1", "--format=%s"]),
        "unpushed work"
    );
}

/// The key lives in the configuration every working tree shares: deleted in a linked working
/// tree, on a branch of its own, the submodule the main working tree still has lost its pin, and
/// its next update signed in as another account.
#[test]
fn removing_a_submodule_in_another_working_tree_keeps_the_key_this_one_pins() {
    let (repo, _inner) = with_submodule();
    let key = repo.path().join("keys/work").display().to_string();
    let wt = tempfile::tempdir().unwrap();
    let linked = wt.path().join("wt");
    repo.git([
        "worktree",
        "add",
        "-q",
        "-b",
        "feature",
        linked.to_str().unwrap(),
    ]);
    repo.git([
        "-C",
        linked.to_str().unwrap(),
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "update",
        "--init",
    ]);

    run(async {
        let (runner, loc) = located(&repo).await;
        loc.set_submodule_ssh(&runner, "external/dev-scripts", Some(&key))
            .await
            .unwrap();
        let runner = GitRunner::discover().await.unwrap();
        let there = RepoLocation::discover(&runner, &linked).await.unwrap();
        there
            .submodule_remove(&runner, "external/dev-scripts", true)
            .await
            .unwrap();
    });

    assert_eq!(
        repo.git(["config", "coral.submodule.external/dev-scripts.sshKey"]),
        key
    );
}

/// A key pinned under a name stays when the submodule goes, and a submodule added by that name
/// later, another repository, was handed it: added with none chosen, it uses this repository's.
#[cfg(unix)]
#[test]
fn a_submodule_added_by_a_removed_ones_name_is_not_handed_its_key() {
    let (repo, inner) = with_submodule();
    let url = inner.path().to_str().unwrap().to_owned();
    repo.git([
        "config",
        "coral.submodule.external/dev-scripts.sshKey",
        "/keys/old",
    ]);

    let bin = tempfile::tempdir().unwrap();
    run(async {
        let (_, loc) = located(&repo).await;
        let runner = cloning_files(bin.path()).await;
        loc.submodule_remove(&runner, "external/dev-scripts", true)
            .await
            .unwrap();
        repo.git(["commit", "-q", "-m", "removed"]);
        loc.submodule_add(&runner, &url, Some("external/dev-scripts"), None, None)
            .await
            .unwrap();
    });

    let pinned = repo
        .command([
            "config",
            "--get",
            "coral.submodule.external/dev-scripts.sshKey",
        ])
        .output()
        .unwrap();
    assert_eq!(pinned.status.code(), Some(1), "{pinned:?}");
    let handed = repo
        .command([
            "-C",
            "external/dev-scripts",
            "config",
            "--local",
            "--get",
            "core.sshCommand",
        ])
        .output()
        .unwrap();
    assert_eq!(handed.status.code(), Some(1), "{handed:?}");
}

/// Added again in a linked working tree with no key chosen, the submodule the main working tree
/// still has lost its pin, which is in the configuration both share, and its next update took
/// the key Coral had handed its clone.
#[cfg(unix)]
#[test]
fn a_submodule_added_again_in_another_working_tree_keeps_the_key_this_one_pins() {
    let (repo, inner) = with_submodule();
    let url = inner.path().to_str().unwrap().to_owned();
    let key = repo.path().join("keys/work").display().to_string();
    let wt = tempfile::tempdir().unwrap();
    let linked = wt.path().join("wt");
    let there = linked.to_str().unwrap().to_owned();
    repo.git(["worktree", "add", "-q", "-b", "feature", &there]);
    repo.git([
        "-C",
        &there,
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "update",
        "--init",
    ]);
    let bin = tempfile::tempdir().unwrap();

    run(async {
        let (_, loc) = located(&repo).await;
        let runner = cloning_files(bin.path()).await;
        loc.set_submodule_ssh(&runner, "external/dev-scripts", Some(&key))
            .await
            .unwrap();
        let other = RepoLocation::discover(&runner, &linked).await.unwrap();
        other
            .submodule_remove(&runner, "external/dev-scripts", true)
            .await
            .unwrap();
        repo.git(["-C", &there, "commit", "-q", "-m", "removed"]);
        other
            .submodule_add(&runner, &url, Some("external/dev-scripts"), None, None)
            .await
            .unwrap();
    });
    let pin = || {
        repo.git([
            "config",
            "--default",
            "",
            "coral.submodule.external/dev-scripts.sshKey",
        ])
    };
    assert_eq!(pin(), key);

    let chosen = repo.path().join("keys/fork").display().to_string();
    repo.git(["-C", &there, "commit", "-q", "-m", "added"]);
    run(async {
        let runner = cloning_files(bin.path()).await;
        let other = RepoLocation::discover(&runner, &linked).await.unwrap();
        other
            .submodule_remove(&runner, "external/dev-scripts", true)
            .await
            .unwrap();
        repo.git(["-C", &there, "commit", "-q", "-m", "removed again"]);
        other
            .submodule_add(
                &runner,
                &url,
                Some("external/dev-scripts"),
                None,
                Some(&chosen),
            )
            .await
            .unwrap();
    });
    assert_eq!(pin(), chosen, "a key chosen is the one written");
}

/// A gitlink `.gitmodules` no longer declares has no name to find its clone by; its path is the
/// name git gives, but not where another submodule goes by it: that one's clone went.
#[test]
fn removing_an_undeclared_submodule_leaves_the_clone_another_goes_by_its_path() {
    let inner = TestRepo::new().write("lib.txt", "v1").commit("inner one");
    let url = inner.path().to_str().unwrap();
    let repo = TestRepo::new().write("a.txt", "a").commit("first");
    let file = [
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "add",
        "--name",
    ];
    repo.git([&file[..], &["x", url, "lib"]].concat());
    repo.git([&file[..], &["lib", url, "vendor/lib"]].concat());
    repo.git([
        "config",
        "-f",
        ".gitmodules",
        "--remove-section",
        "submodule.x",
    ]);
    repo.git(["add", ".gitmodules"]);
    let repo = repo.commit("x no longer declared");

    run(async {
        let (runner, loc) = located(&repo).await;
        loc.submodule_remove(&runner, "lib", true).await.unwrap();
    });

    assert!(
        repo.path().join(".git/modules/lib").exists(),
        "the other's stayed"
    );
    assert_eq!(
        repo.git(["-C", "vendor/lib", "log", "-1", "--format=%s"]),
        "inner one"
    );
}

/// With no submodule declared, the clone is the one the folder's own `.git` points into: by the
/// path, another undeclared submodule's clone went, its unpushed commits with it.
#[test]
fn removing_a_submodule_none_declares_takes_the_clone_its_folder_points_into() {
    let inner = TestRepo::new().write("lib.txt", "v1").commit("inner one");
    let url = inner.path().to_str().unwrap();
    let repo = TestRepo::new().write("a.txt", "a").commit("first");
    let file = [
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "add",
        "--name",
    ];
    repo.git([&file[..], &["x", url, "lib"]].concat());
    repo.git([&file[..], &["lib", url, "vendor/lib"]].concat());
    repo.git(["commit", "-q", "-m", "two submodules"]);
    repo.git([
        "-C",
        "vendor/lib",
        "commit",
        "--allow-empty",
        "-m",
        "unpushed",
    ]);
    repo.git(["rm", "-q", ".gitmodules"]);
    let repo = repo.commit("nothing declared");

    run(async {
        let (runner, loc) = located(&repo).await;
        loc.submodule_remove(&runner, "lib", true).await.unwrap();
    });

    assert!(!repo.path().join(".git/modules/x").exists(), "its own went");
    assert_eq!(
        repo.git(["-C", "vendor/lib", "log", "-1", "--format=%s"]),
        "unpushed"
    );
}

/// A copy of a submodule's folder, staged as a gitlink of its own, points into the original's
/// clone: deleting the copy leaves that clone to the submodule declared by its name.
#[test]
fn removing_a_copy_of_a_submodule_leaves_the_clone_it_shares() {
    let inner = TestRepo::new().write("lib.txt", "v1").commit("inner one");
    let url = inner.path().to_str().unwrap();
    let repo = TestRepo::new().write("a.txt", "a").commit("first");
    let file = [
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "add",
        "--name",
    ];
    repo.git([&file[..], &["lib", url, "vendor/lib"]].concat());
    repo.git(["commit", "-q", "-m", "a submodule"]);
    let copy = repo.path().join("old");
    std::fs::create_dir(&copy).unwrap();
    let clone = repo.path().join(".git/modules/lib");
    std::fs::write(copy.join(".git"), format!("gitdir: {}\n", clone.display())).unwrap();
    let oid = repo.git(["-C", "vendor/lib", "rev-parse", "HEAD"]);
    repo.git([
        "update-index",
        "--add",
        "--cacheinfo",
        &format!("160000,{oid},old"),
    ]);
    let repo = repo.commit("a copy");

    run(async {
        let (runner, loc) = located(&repo).await;
        loc.submodule_remove(&runner, "old", true).await.unwrap();
    });

    assert!(clone.exists(), "the clone vendor/lib goes by stayed");
}

/// Two folders no `.gitmodules` declares, the second a copy of the first, point into one clone,
/// which still names the first as its working tree: deleting the copy took it, and the first's
/// unpushed commits with it.
#[test]
fn removing_a_copy_of_an_undeclared_submodule_leaves_the_clone_the_first_works_in() {
    let inner = TestRepo::new().write("lib.txt", "v1").commit("inner one");
    let url = inner.path().to_str().unwrap();
    let repo = TestRepo::new().write("a.txt", "a").commit("first");
    repo.git([
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "add",
        "--name",
        "x",
        url,
        "lib",
    ]);
    repo.git(["commit", "-q", "-m", "a submodule"]);
    repo.git([
        "-C",
        "lib",
        "commit",
        "--allow-empty",
        "-q",
        "-m",
        "unpushed",
    ]);
    repo.git(["rm", "-q", ".gitmodules"]);
    repo.git(["commit", "-q", "-m", "nothing declared"]);
    let copy = repo.path().join("old");
    std::fs::create_dir(&copy).unwrap();
    std::fs::copy(repo.path().join("lib/.git"), copy.join(".git")).unwrap();
    let oid = repo.git(["-C", "lib", "rev-parse", "HEAD"]);
    repo.git([
        "update-index",
        "--add",
        "--cacheinfo",
        &format!("160000,{oid},old"),
    ]);
    let repo = repo.commit("a copy");

    run(async {
        let (runner, loc) = located(&repo).await;
        loc.submodule_remove(&runner, "old", true).await.unwrap();
    });

    assert!(repo.path().join(".git/modules/x").exists());
    assert_eq!(
        repo.git(["-C", "lib", "log", "-1", "--format=%s"]),
        "unpushed"
    );
}

/// git keeps the spaces a URL ends in too: trimmed, the repository beside it whose name has none
/// was added in its place, and its commit and URL recorded.
#[cfg(unix)]
#[test]
fn a_submodule_url_ending_in_a_space_adds_that_repository() {
    let dir = tempfile::tempdir().unwrap();
    let named = TestRepo::new()
        .write("lib.txt", "v1")
        .commit("the one named");
    let beside = TestRepo::new()
        .write("lib.txt", "v2")
        .commit("the one beside it");
    std::fs::rename(named.path(), dir.path().join("lib ")).unwrap();
    std::fs::rename(beside.path(), dir.path().join("lib")).unwrap();
    let url = format!("{}/lib ", dir.path().display());
    let repo = TestRepo::new().write("a.txt", "a").commit("first");

    let bin = tempfile::tempdir().unwrap();
    let added = run(async {
        let (_, loc) = located(&repo).await;
        let runner = cloning_files(bin.path()).await;
        loc.submodule_add(&runner, &url, Some("m"), None, None)
            .await
            .unwrap()
    });

    assert_eq!(added.url, url);
    assert_eq!(
        repo.git(["-C", "m", "log", "-1", "--format=%s"]),
        "the one named"
    );
}

/// git keeps the spaces a path ends in, and the folder is named with them: trimmed, a repository
/// already at `lib` was taken in as the submodule, at a commit the URL given does not have.
#[cfg(unix)]
#[test]
fn a_submodule_path_ending_in_a_space_is_added_there() {
    let inner = TestRepo::new().write("lib.txt", "v1").commit("inner one");
    let url = inner.path().to_str().unwrap().to_owned();
    let repo = TestRepo::new().write("a.txt", "a").commit("first");
    let other = TestRepo::new().write("o.txt", "o").commit("something else");
    std::fs::rename(other.path(), repo.path().join("lib")).unwrap();

    let bin = tempfile::tempdir().unwrap();
    let added = run(async {
        let (_, loc) = located(&repo).await;
        let runner = cloning_files(bin.path()).await;
        loc.submodule_add(&runner, &url, Some("lib "), None, None)
            .await
            .unwrap()
    });

    assert_eq!(added.path, "lib ");
    assert_eq!(
        repo.git(["-C", "lib", "log", "-1", "--format=%s"]),
        "something else"
    );
    assert_eq!(
        repo.git(["-C", "lib ", "log", "-1", "--format=%s"]),
        "inner one"
    );
}

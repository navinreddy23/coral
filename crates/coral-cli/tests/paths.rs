//! A path typed in a subfolder is the subfolder's, as the shell reads it, though git runs at the
//! top level.

use std::path::Path;

use coral_core::testutil::TestRepo;

/// Runs the binary from `dir` with no `--repo`, as someone in that folder of a terminal would.
fn coral_in(dir: &Path, args: &[&str]) -> std::process::Output {
    let home = tempfile::tempdir().unwrap();
    std::process::Command::new(env!("CARGO_BIN_EXE_coral"))
        .current_dir(dir)
        // Nothing here reaches a host: a source read as `host:path` fails at once.
        .env("GIT_SSH_COMMAND", "false")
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

/// `README.md` at the top and in `docs`, both changed by "two", the top one alone by "top only",
/// and each edited on disk since.
fn one_name_in_two_folders() -> TestRepo {
    let repo = TestRepo::new()
        .write("README.md", "top one\n")
        .write("docs/README.md", "docs one\n")
        .commit("one")
        .write("README.md", "top two\n")
        .write("docs/README.md", "docs two\n")
        .commit("two")
        .write("README.md", "top three\n")
        .commit("top only");
    std::fs::write(repo.path().join("README.md"), "top edit\n").unwrap();
    std::fs::write(repo.path().join("docs/README.md"), "docs edit\n").unwrap();
    repo
}

fn read(repo: &TestRepo, path: &str) -> String {
    std::fs::read_to_string(repo.path().join(path)).unwrap()
}

fn succeeded(out: &std::process::Output) -> String {
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.status.success(), "{text}");
    text
}

/// Run in `docs`, the edit to the top level's `README.md` went and `docs/README.md` stayed, and
/// a discard cannot be undone.
#[test]
fn a_path_discarded_in_a_subfolder_is_that_folder_s() {
    let repo = one_name_in_two_folders();

    succeeded(&coral_in(
        &repo.path().join("docs"),
        &["discard", "README.md"],
    ));

    assert_eq!(read(&repo, "docs/README.md"), "docs two\n");
    assert_eq!(read(&repo, "README.md"), "top edit\n");
}

#[test]
fn a_hunk_discarded_in_a_subfolder_is_that_folder_s() {
    let repo = one_name_in_two_folders();

    succeeded(&coral_in(
        &repo.path().join("docs"),
        &["discard", "--file", "README.md", "--hunk", "0"],
    ));

    assert_eq!(read(&repo, "docs/README.md"), "docs two\n");
    assert_eq!(read(&repo, "README.md"), "top edit\n");
}

#[test]
fn a_path_taken_in_a_subfolder_is_that_folder_s() {
    let repo = one_name_in_two_folders();

    succeeded(&coral_in(
        &repo.path().join("docs"),
        &["take", "HEAD~2", "--path", "README.md"],
    ));

    assert_eq!(read(&repo, "docs/README.md"), "docs one\n");
    assert_eq!(read(&repo, "README.md"), "top edit\n");
}

#[test]
fn paths_staged_in_a_subfolder_are_that_folder_s() {
    for args in [
        &["stage", "README.md"][..],
        &["stage", "--file", "README.md", "--hunk", "0"],
        &["stage", "."],
    ] {
        let repo = one_name_in_two_folders();

        succeeded(&coral_in(&repo.path().join("docs"), args));

        assert_eq!(
            repo.git(["diff", "--cached", "--name-only"]),
            "docs/README.md",
            "{args:?}"
        );
    }
}

/// `..` climbs out of the folder the way the shell does, and no further than the top.
#[test]
fn a_path_above_a_subfolder_is_read_from_there_and_not_past_the_top() {
    let repo = one_name_in_two_folders();
    let docs = repo.path().join("docs");

    succeeded(&coral_in(&docs, &["discard", "../README.md"]));
    let outside = coral_in(&docs, &["discard", "../../README.md"]);

    assert_eq!(read(&repo, "README.md"), "top three\n");
    assert!(!outside.status.success());
    assert_eq!(read(&repo, "docs/README.md"), "docs edit\n");
}

#[test]
fn paths_read_in_a_subfolder_are_that_folder_s() {
    let repo = one_name_in_two_folders();
    let docs = repo.path().join("docs");

    let diff = succeeded(&coral_in(&docs, &["diff", "README.md"]));
    let log = succeeded(&coral_in(&docs, &["log", "--path", "README.md"]));
    let blame = succeeded(&coral_in(&docs, &["blame", "README.md"]));
    let grep = succeeded(&coral_in(&docs, &["grep", "docs", "--", "README.md"]));
    let lines = succeeded(&coral_in(
        &docs,
        &["log", "--path", "README.md", "--lines", "1,1"],
    ));

    assert!(diff.contains("docs/README.md"), "{diff}");
    assert!(!log.contains("top only"), "{log}");
    assert!(!blame.contains("top only"), "{blame}");
    assert!(grep.contains("docs/README.md"), "{grep}");
    assert!(!lines.contains("top only"), "{lines}");
}

/// `--repo` naming the `.git` folder is the repository holding it, and a working tree added
/// from it went inside `.git`.
#[test]
fn a_working_tree_added_with_the_git_folder_named_goes_beside_it() {
    let repo = TestRepo::new().write("x", "one\n").commit("first");
    let elsewhere = tempfile::tempdir().unwrap();
    let named = repo.path().join(".git");

    succeeded(&coral_in(
        elsewhere.path(),
        &[
            "--repo",
            named.to_str().unwrap(),
            "worktree-add",
            "wt",
            "--branch",
            "nb",
        ],
    ));

    assert!(repo.path().join("wt/.git").exists());
    assert!(!repo.path().join(".git/wt").exists());
}

/// `docs/README.md` in conflict and the top level's not: from `docs`, the top level's was the
/// one asked about, and refused as having no conflict.
#[test]
fn a_conflict_resolved_in_a_subfolder_is_that_folder_s() {
    let repo = TestRepo::new()
        .write("README.md", "top\n")
        .write("docs/README.md", "base\n")
        .commit("base");
    repo.git(["checkout", "--quiet", "-b", "side"]);
    let repo = repo.write("docs/README.md", "side\n").commit("side");
    repo.git(["checkout", "--quiet", "main"]);
    let repo = repo.write("docs/README.md", "main\n").commit("main");
    let merged = repo.command(["merge", "--quiet", "side"]).output().unwrap();
    assert!(!merged.status.success(), "the merge stops on the conflict");
    let docs = repo.path().join("docs");

    let shown = succeeded(&coral_in(&docs, &["conflict-show", "README.md"]));
    succeeded(&coral_in(
        &docs,
        &["conflict-resolve", "README.md", "--how", "theirs"],
    ));

    assert!(shown.contains("side"), "{shown}");
    assert_eq!(read(&repo, "docs/README.md"), "side\n");
    assert_eq!(read(&repo, "README.md"), "top\n");
}

/// `--how edited` stages a file as it stands: given a path with no conflict, a mistyped one, it
/// staged that file's working copy over the version staged before, which was nowhere else.
#[test]
fn a_path_with_no_conflict_is_not_marked_resolved() {
    let repo = TestRepo::new()
        .write("c.txt", "base\n")
        .write("notes.txt", "base\n")
        .commit("base");
    repo.git(["checkout", "--quiet", "-b", "side"]);
    let repo = repo.write("c.txt", "side\n").commit("side");
    repo.git(["checkout", "--quiet", "main"]);
    let repo = repo.write("c.txt", "main\n").commit("main");
    let merged = repo.command(["merge", "--quiet", "side"]).output().unwrap();
    assert!(!merged.status.success(), "the merge stops on the conflict");
    let repo = repo.write("notes.txt", "staged\n");
    repo.git(["add", "notes.txt"]);
    let repo = repo.write("notes.txt", "worktree\n");

    let marked = coral_in(
        repo.path(),
        &["conflict-resolve", "notes.txt", "--how", "edited"],
    );

    assert!(!marked.status.success(), "{marked:?}");
    assert_eq!(repo.git(["show", ":notes.txt"]), "staged");
}

/// A conflicted submodule named `sub/`, as a shell completes it, is that submodule: it was refused
/// as having no conflict.
#[test]
fn a_conflicted_submodule_named_with_a_trailing_slash_is_that_submodule() {
    let file = ["-c", "protocol.file.allow=always"];
    let src = TestRepo::new().write("s", "1\n").commit("s1");
    let first = src.git(["rev-parse", "HEAD"]).trim().to_owned();
    let src = src.write("s", "2\n").commit("s2");
    let repo = TestRepo::new().write("a.txt", "a\n").commit("base");
    let add = [
        "submodule",
        "add",
        "--quiet",
        src.path().to_str().unwrap(),
        "sub",
    ];
    repo.git([&file[..], &add[..]].concat());
    repo.git(["-C", "sub", "checkout", "--quiet", &first]);
    repo.git(["commit", "--quiet", "-am", "add sub"]);
    repo.git(["checkout", "--quiet", "-b", "side"]);
    repo.git(["rm", "--quiet", "sub"]);
    repo.git(["commit", "--quiet", "-m", "side drops sub"]);
    repo.git(["checkout", "--quiet", "main"]);
    repo.git([&file[..], &["submodule", "update", "--quiet", "--init"]].concat());
    repo.git(["-C", "sub", "checkout", "--quiet", "main"]);
    repo.git(["commit", "--quiet", "-am", "main moves sub"]);
    let merged = repo.command(["merge", "side"]).output().unwrap();
    assert!(!merged.status.success(), "the merge stops on sub");

    succeeded(&coral_in(
        repo.path(),
        &["conflict-resolve", "sub/", "--how", "delete"],
    ));

    assert_eq!(repo.git(["ls-files", "--", "sub"]), "");
}

/// git refuses an empty path; read as `.`, or as a pathspec of nothing, it matched every file and
/// a shell variable left unset threw every edit away.
#[test]
fn an_empty_path_is_refused_and_changes_nothing() {
    let repo = one_name_in_two_folders();

    for dir in [repo.path().to_path_buf(), repo.path().join("docs")] {
        let discard = coral_in(&dir, &["discard", ""]);
        let take = coral_in(&dir, &["take", "HEAD~2", "--path", ""]);

        assert!(
            !discard.status.success() && !take.status.success(),
            "{dir:?}"
        );
    }
    assert_eq!(read(&repo, "README.md"), "top edit\n");
    assert_eq!(read(&repo, "docs/README.md"), "docs edit\n");
}

/// `pages/[id]`, `pages/d` and `pages/i`, each holding a `page.tsx` that says "needle".
fn a_folder_named_like_a_pattern() -> TestRepo {
    TestRepo::new()
        .write("pages/[id]/page.tsx", "needle\n")
        .write("pages/d/page.tsx", "needle\n")
        .write("pages/i/page.tsx", "needle\n")
        .write("README.md", "needle\n")
        .commit("pages")
}

/// git keeps the folder's own name literal in a pathspec: joined in as text, `[id]` matched the
/// folders `d` and `i` too.
#[test]
fn a_search_in_a_folder_matches_that_folder_alone() {
    let repo = a_folder_named_like_a_pattern();
    let here = repo.path().join("pages/[id]");

    let named = succeeded(&coral_in(&here, &["grep", "needle", "--", "page.tsx"]));
    let unnamed = succeeded(&coral_in(&here, &["grep", "needle"]));

    for found in [named, unnamed] {
        assert!(found.contains("pages/[id]/page.tsx"), "{found}");
        assert!(
            !found.contains("pages/d/") && !found.contains("pages/i/"),
            "{found}"
        );
        assert!(!found.contains("README.md"), "{found}");
    }
}

/// Magic is git's to read: `:/` is the top from any folder.
#[test]
fn a_search_from_the_top_typed_in_a_folder_reaches_the_top() {
    let repo = a_folder_named_like_a_pattern();

    let found = succeeded(&coral_in(
        &repo.path().join("pages/d"),
        &["grep", "needle", "--", ":/README.md"],
    ));

    assert!(found.contains("README.md"), "{found}");
    assert!(!found.contains("page.tsx"), "{found}");
}

/// In cone mode git reads the folder from where it is typed: `api` in `docs` is `docs/api`, and
/// read from the top, `docs` itself went from the working tree.
#[test]
fn a_sparse_folder_named_in_a_subfolder_is_that_folder_s() {
    let repo = TestRepo::new()
        .write("api/a", "top api\n")
        .write("docs/api/a", "docs api\n")
        .write("docs/b", "docs\n")
        .commit("folders");

    succeeded(&coral_in(
        &repo.path().join("docs"),
        &["sparse", "--set", "api"],
    ));

    assert_eq!(repo.git(["sparse-checkout", "list"]), "docs/api");
}

/// git adds it under the folder it is run in; added at the top, it landed beside that folder.
#[test]
fn a_submodule_added_from_a_subfolder_without_a_path_is_refused() {
    let repo = one_name_in_two_folders();
    let source = TestRepo::new().write("a", "1\n").commit("source");

    let out = coral_in(
        &repo.path().join("docs"),
        &["submodule-add", source.path().to_str().unwrap()],
    );

    // Refused for where it would go: git's own refusal of a local clone into a submodule, with
    // `protocol.file.allow` unset here, says nothing about the folder.
    let said = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!out.status.success());
    assert!(said.contains("name the path to add it at"), "{said}");
    assert!(!repo.path().join(".gitmodules").exists());
}

/// git refuses a URL relative to the superproject's remote from a subfolder. One with a space
/// before it is handed to git as typed, which refuses it as neither absolute nor relative; when
/// the engine trimmed it, the check had to as well, or ` ../lib.git` was added.
#[test]
fn a_url_relative_to_the_remote_is_refused_in_a_subfolder_however_it_is_spaced() {
    let repo = one_name_in_two_folders();
    for (url, why) in [
        ("../lib.git", "can only be given at its top"),
        ("./lib.git", "can only be given at its top"),
        (" ../lib.git", "must be absolute or begin with"),
        ("\t./lib.git", "must be absolute or begin with"),
    ] {
        let out = coral_in(&repo.path().join("docs"), &["submodule-add", url, "m"]);

        let said = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(!out.status.success(), "{url:?}");
        assert!(said.contains(why), "{url:?}: {said}");
        assert!(!repo.path().join(".gitmodules").exists());
    }
}

/// `--repo .git` typed where there is none is the folder it was typed in, not the top.
#[test]
fn the_git_folder_named_where_there_is_none_reads_paths_from_there() {
    let repo = one_name_in_two_folders();

    succeeded(&coral_in(
        &repo.path().join("docs"),
        &["--repo", ".git", "discard", "README.md"],
    ));

    assert_eq!(read(&repo, "docs/README.md"), "docs two\n");
    assert_eq!(read(&repo, "README.md"), "top edit\n");
}

/// The hunk's text is a file like any other typed with `--repo`: read from that folder.
#[test]
fn an_edited_hunk_is_read_from_the_folder_named() {
    let repo = one_name_in_two_folders();
    std::fs::write(repo.path().join("new.txt"), "from the top\n").unwrap();
    std::fs::write(repo.path().join("docs/new.txt"), "from docs\n").unwrap();

    succeeded(&coral_in(
        repo.path(),
        &[
            "--repo",
            "docs",
            "stage",
            "--file",
            "README.md",
            "--hunk",
            "0",
            "--edited",
            "new.txt",
        ],
    ));

    assert_eq!(repo.git(["show", ":docs/README.md"]), "from docs");
}

/// ssh runs in the clone, so a key named from here was looked for there.
#[test]
fn a_key_named_from_a_folder_is_recorded_from_that_folder() {
    let source = TestRepo::new().write("a", "1\n").commit("source");
    let dir = tempfile::tempdir().unwrap();
    let source = format!("{}/.git", source.path().display());

    succeeded(&coral_in(
        dir.path(),
        &[
            "clone",
            &source,
            "--name",
            "keyed",
            "--ssh-key",
            "keys/id_work",
            "--quiet",
        ],
    ));

    let written = std::fs::read_to_string(dir.path().join("keyed/.git/config")).unwrap();
    // The folder as the clone ran in it: macOS reaches the temporary folder through a link the
    // folder resolves, and Windows keeps it as given.
    let at = if cfg!(windows) {
        dir.path().to_path_buf()
    } else {
        dir.path().canonicalize().unwrap()
    };
    let key = at.join("keys").join("id_work");
    // git writes a `\` in a value as `\\`.
    let shown = coral_core::ssh::command_for(key.to_str().unwrap()).replace('\\', "\\\\");
    assert!(written.contains(&shown), "{written}");
}

/// Read as the key is, trimmed: ` ~/k` was joined to the folder as a name starting with a space.
#[test]
fn a_key_typed_with_a_leading_space_is_the_one_named() {
    let source = TestRepo::new().write("a", "1\n").commit("source");
    let dir = tempfile::tempdir().unwrap();
    let source = format!("{}/.git", source.path().display());

    succeeded(&coral_in(
        dir.path(),
        &[
            "clone",
            &source,
            "--name",
            "keyed",
            "--ssh-key",
            " ~/keys/id_work",
            "--quiet",
        ],
    ));

    // The `~` is the clone's HOME's, which the command expands for ssh.
    let written = std::fs::read_to_string(dir.path().join("keyed/.git/config")).unwrap();
    assert!(written.contains("keys/id_work' -o"), "{written}");
    assert!(
        !written.contains(&dir.path().display().to_string()),
        "{written}"
    );
}

/// git follows links to find the top in an absolute path (setup.c, `abspath_part_inside_repo`);
/// through a link to the repository, the path was refused as outside it.
#[cfg(unix)]
#[test]
fn an_absolute_path_through_a_link_to_the_repository_is_inside_it() {
    let repo = one_name_in_two_folders();
    let links = tempfile::tempdir().unwrap();
    let link = links.path().join("linked");
    std::os::unix::fs::symlink(repo.path(), &link).unwrap();
    let typed = link.join("docs/README.md");

    succeeded(&coral_in(
        &link.join("docs"),
        &["discard", typed.to_str().unwrap()],
    ));

    assert_eq!(read(&repo, "docs/README.md"), "docs two\n");
    assert_eq!(read(&repo, "README.md"), "top edit\n");
}

fn needles_in_a_folder() -> TestRepo {
    TestRepo::new()
        .write("foo.txt", "needle\n")
        .write("FOO.md", "needle\n")
        .write("sub/foo.txt", "needle\n")
        .write("sub/bar.txt", "needle\n")
        .write("sub/FOO.md", "needle\n")
        .commit("needles")
}

/// Magic other than `:/` is read from the folder, as git reads it: from the top, `:!foo.txt`
/// left the folder's own `foo.txt` in and `:(icase)foo.md` found the top's.
#[test]
fn magic_typed_in_a_folder_is_read_from_that_folder() {
    let repo = needles_in_a_folder();
    let sub = repo.path().join("sub");

    let excluded = succeeded(&coral_in(&sub, &["grep", "needle", "--", ":!foo.txt"]));
    let any_case = succeeded(&coral_in(&sub, &["grep", "needle", "--", ":(icase)foo.md"]));

    assert!(excluded.contains("sub/bar.txt"), "{excluded}");
    assert!(!excluded.contains("sub/foo.txt"), "{excluded}");
    assert!(!excluded.contains("\"foo.txt"), "{excluded}");
    assert!(any_case.contains("sub/FOO.md"), "{any_case}");
    assert!(!any_case.contains("\"FOO.md"), "{any_case}");
}

/// `foo/` names a folder, as git reads it: with the slash dropped, the file `foo`'s edit went.
#[test]
fn a_file_typed_as_a_folder_is_not_thrown_away() {
    let repo = TestRepo::new().write("sub/foo", "base\n").commit("base");
    std::fs::write(repo.path().join("sub/foo"), "edit\n").unwrap();

    // Climbing back out of a name is a folder's too: git reads `foo/x/..` as `foo/`.
    for typed in ["foo/", "foo/x/.."] {
        let out = coral_in(&repo.path().join("sub"), &["discard", typed]);

        assert!(!out.status.success(), "{typed}");
        assert_eq!(read(&repo, "sub/foo"), "edit\n", "{typed}");
    }
}

/// `.` typed in `foo` is `foo/` to git, a folder alone: read as `foo`, the file `foo` the index
/// still holds was written back over the folder that replaced it, and the new work in it went.
#[test]
fn the_folder_typed_in_as_a_dot_is_that_folder_alone() {
    let repo = TestRepo::new().write("foo", "file\n").commit("base");
    std::fs::remove_file(repo.path().join("foo")).unwrap();
    std::fs::create_dir(repo.path().join("foo")).unwrap();
    std::fs::write(repo.path().join("foo/new.txt"), "new work\n").unwrap();

    let out = coral_in(&repo.path().join("foo"), &["discard", "."]);

    assert!(!out.status.success());
    assert_eq!(read(&repo, "foo/new.txt"), "new work\n");
}

/// git reads a URL like `../lib` against the superproject's remote, and refuses it outside the
/// top: read at the top here, it added another repository than the one meant.
#[test]
fn a_submodule_url_relative_to_the_remote_is_refused_in_a_subfolder() {
    let repo = one_name_in_two_folders();

    let out = coral_in(
        &repo.path().join("docs"),
        &["submodule-add", "../lib", "mod"],
    );

    let said = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!out.status.success());
    assert!(said.contains("only be given at its top"), "{said}");
    assert!(!repo.path().join(".gitmodules").exists());
}

/// A local source is read from the folder it was typed in, not from the one cloned into.
#[test]
fn a_clone_source_is_read_from_the_folder_typed_in() {
    let place = tempfile::tempdir().unwrap();
    let work = place.path().join("work");
    std::fs::create_dir_all(work.join("projects")).unwrap();
    for (at, who) in [("x", "beside work"), ("work/x", "inside work")] {
        let source = TestRepo::new()
            .write("who", &format!("{who}\n"))
            .commit(who);
        let target = place.path().join(at);
        source.git(["clone", "--quiet", ".", target.to_str().unwrap()]);
    }

    succeeded(&coral_in(
        &work,
        &["clone", "../x", "--into", "projects", "--name", "cx"],
    ));

    assert_eq!(
        std::fs::read_to_string(work.join("projects/cx/who")).unwrap(),
        "beside work\n"
    );
}

/// git takes a source for a local repository wherever there is one, before reading `x:y` as a
/// host and a path: cloned into another folder, it went to an ssh host `x`.
// Not on Windows, where a file name cannot hold a `:`.
#[cfg(not(windows))]
#[test]
fn a_local_repository_named_like_a_host_and_a_path_is_cloned_from_there() {
    let place = tempfile::tempdir().unwrap();
    let work = place.path().join("work");
    std::fs::create_dir_all(work.join("projects")).unwrap();
    let source = TestRepo::new().write("who", "local\n").commit("local");
    source.git(["clone", "--quiet", ".", work.join("x:y").to_str().unwrap()]);

    succeeded(&coral_in(
        &work,
        &["clone", "x:y", "--into", "projects", "--name", "cx"],
    ));

    assert_eq!(
        std::fs::read_to_string(work.join("projects/cx/who")).unwrap(),
        "local\n"
    );
}

/// A clone of `x/.git` is named `x`, and one of a bundle file after it without `.bundle`, as git
/// names them: the first was named nothing, and cloned into the folder it was typed in.
#[test]
fn a_clone_is_named_as_git_names_it() {
    let place = tempfile::tempdir().unwrap();
    let work = place.path().join("work");
    std::fs::create_dir_all(&work).unwrap();
    let source = TestRepo::new().write("who", "source\n").commit("source");
    source.git([
        "clone",
        "--quiet",
        ".",
        place.path().join("src").to_str().unwrap(),
    ]);
    source.git([
        "bundle",
        "create",
        "--quiet",
        work.join("b.bundle").to_str().unwrap(),
        "--all",
    ]);

    for (typed, named) in [("../src/.git", "src"), ("b.bundle", "b")] {
        succeeded(&coral_in(&work, &["clone", typed]));

        assert_eq!(
            std::fs::read_to_string(work.join(named).join("who")).unwrap(),
            "source\n",
            "{typed}"
        );
    }
}

/// git names the clone of `.` after it, which is there already, and refuses: named after the
/// folder it is, the repository was cloned inside itself.
#[test]
fn the_folder_a_clone_is_typed_in_is_not_cloned_inside_itself() {
    let repo = one_name_in_two_folders();
    let before = repo.git(["status", "--porcelain", "--untracked-files=all"]);

    for typed in [".", "./"] {
        let out = coral_in(repo.path(), &["clone", typed]);

        assert!(!out.status.success(), "{typed}");
        assert_eq!(
            repo.git(["status", "--porcelain", "--untracked-files=all"]),
            before,
            "{typed}"
        );
    }
}

/// `--file` alone selects no hunk: it staged every change in the repository.
#[test]
fn a_file_without_a_hunk_is_refused() {
    let repo = one_name_in_two_folders();
    repo.git(["add", "docs/README.md"]);

    for verb in ["stage", "unstage", "discard"] {
        let out = coral_in(repo.path(), &[verb, "--file", "README.md"]);
        let said = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(!out.status.success(), "{verb}");
        assert!(said.contains("--hunk"), "{verb}: {said}");
    }
    assert_eq!(
        repo.git(["diff", "--cached", "--name-only"]),
        "docs/README.md"
    );
    assert_eq!(read(&repo, "README.md"), "top edit\n");
}

/// Folders listed with nothing typed are the ones in the folder it was typed in.
#[test]
fn folders_listed_in_a_subfolder_are_that_folder_s() {
    let repo = TestRepo::new()
        .write("docs/api/a", "a\n")
        .write("src/s", "s\n")
        .commit("folders");

    let listed = succeeded(&coral_in(&repo.path().join("docs"), &["folders"]));

    assert!(listed.contains("docs/api"), "{listed}");
    assert!(!listed.contains("\"src\""), "{listed}");
}

/// A message file named with `--repo` is read from that folder, as every other path is.
#[test]
fn a_message_file_is_read_from_the_folder_named() {
    let repo = one_name_in_two_folders();
    std::fs::write(repo.path().join("docs/msg"), "Teh summary\n").unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    std::fs::write(elsewhere.path().join("msg"), "The summary\n").unwrap();

    let docs = repo.path().join("docs");
    let said = succeeded(&coral_in(
        elsewhere.path(),
        &["--repo", docs.to_str().unwrap(), "spell", "-F", "msg"],
    ));

    assert!(said.contains("Teh"), "{said}");
}

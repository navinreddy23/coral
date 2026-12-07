//! Linked working trees, and the patch file a commit exports to.

use coral_core::process::GitRunner;
use coral_core::repo::RepoLocation;
use coral_core::testutil::TestRepo;
use coral_core::worktree::parse_list;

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

// git reports a path resolved and with forward slashes, and a temporary directory differs from
// it in two ways at once. macOS puts them under /var, a symlink to /private/var. Windows hands
// out the 8.3 short name, C:\Users\RUNNER~1, where git says runneradmin. Canonicalising settles
// both, and the extended prefix Windows adds when it resolves has to come back off, because git
// never produces one. Separators are left to Path, which compares by component.
fn resolved(path: &std::path::Path) -> std::path::PathBuf {
    let full = std::fs::canonicalize(path).expect("resolve");
    #[cfg(windows)]
    if let Some(rest) = full.to_string_lossy().strip_prefix(r"\\?\") {
        return std::path::PathBuf::from(rest);
    }
    full
}

// The parent is what gets resolved, because the worktree path does not exist until git makes it.
fn under(dir: &tempfile::TempDir, name: &str) -> std::path::PathBuf {
    resolved(dir.path()).join(name)
}

fn two_commits() -> TestRepo {
    TestRepo::new()
        .write("a.txt", "a\n")
        .commit("first commit")
        .write("b.txt", "b\n")
        .commit("second commit")
}

#[test]
fn the_porcelain_listing_survives_a_path_with_spaces_in_it() {
    // Which is the whole reason for using it rather than the plain listing, where the fields
    // are separated by whitespace and a path like this splits into three.
    let out = b"worktree /home/dev/my repo\0HEAD abc123\0branch refs/heads/main\0\0\
                worktree /tmp/wt\0HEAD def456\0detached\0\0";
    let list = parse_list(out);
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].path, "/home/dev/my repo");
    assert_eq!(list[0].branch.as_deref(), Some("main"));
    assert_eq!(list[1].path, "/tmp/wt");
    assert_eq!(list[1].branch, None, "a detached tree has no branch");
    assert_eq!(list[1].head, "def456");
}

#[test]
fn a_branch_named_like_a_full_ref_keeps_its_name() {
    // The prefix was stripped as often as it repeated: `refs/heads/refs/heads/x` read as `x`,
    // so the tree that had it checked out was not seen, and an undo deleted it under that tree.
    let out = b"worktree /tmp/wt\0HEAD abc123\0branch refs/heads/refs/heads/x\0\0";
    let list = parse_list(out);
    assert_eq!(list[0].branch.as_deref(), Some("refs/heads/x"));
}

#[test]
fn only_the_first_tree_listed_is_the_repositorys_own() {
    // git marks the main working tree no other way than by listing it first, and telling it
    // apart by its path does not work: inside a submodule git reports the gitdir under
    // `.git/modules/…` rather than the checkout, so a path comparison found no match and the
    // submodule listed its own tree as a linked one, offering to remove it.
    let out = b"worktree /repo/.git/modules/vendor/sub\0HEAD abc\0branch refs/heads/main\0\0\
                worktree /tmp/wt\0HEAD def\0detached\0\0";
    let list = parse_list(out);
    assert!(list[0].main, "the first listed is the repository's own");
    assert!(!list[1].main, "and everything after it is linked");
}

#[test]
fn a_record_without_a_trailing_blank_line_is_still_read() {
    let list = parse_list(b"worktree /a\0HEAD abc\0branch refs/heads/main");
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].branch.as_deref(), Some("main"));
}

#[test]
fn a_new_worktree_checks_a_commit_out_without_moving_the_current_one() {
    let repo = two_commits();
    let first = repo.git(["rev-parse", "HEAD~1"]);
    let elsewhere = tempfile::tempdir().unwrap();
    let at = under(&elsewhere, "older");

    run(async {
        let (runner, loc) = located(&repo).await;
        loc.worktree_add(&runner, &at, &first, None).await.unwrap();

        let list = loc.worktrees(&runner).await.unwrap();
        assert_eq!(list.len(), 2, "{list:?}");
        assert!(
            list.iter().any(|w| std::path::Path::new(&w.path) == at),
            "{list:?}"
        );
    });

    // The new tree holds the older commit, and the original is where it was.
    assert!(at.join("a.txt").exists());
    assert!(
        !at.join("b.txt").exists(),
        "the worktree should be at the first commit"
    );
    assert_eq!(repo.git(["rev-parse", "HEAD"]).len(), 40);
    assert!(repo.path().join("b.txt").exists());
}

#[test]
fn a_worktree_can_be_given_a_branch_of_its_own() {
    let repo = two_commits();
    let first = repo.git(["rev-parse", "HEAD~1"]);
    let elsewhere = tempfile::tempdir().unwrap();
    let at = under(&elsewhere, "feature");

    run(async {
        let (runner, loc) = located(&repo).await;
        loc.worktree_add(&runner, &at, &first, Some("from-commit"))
            .await
            .unwrap();
        let list = loc.worktrees(&runner).await.unwrap();
        let made = list
            .iter()
            .find(|w| std::path::Path::new(&w.path) == at)
            .expect("the new worktree is listed");
        assert_eq!(made.branch.as_deref(), Some("from-commit"));
    });
    assert_eq!(repo.git(["rev-parse", "from-commit"]), first);
}

#[test]
fn removing_a_worktree_leaves_the_repository_alone() {
    let repo = two_commits();
    let head = repo.git(["rev-parse", "HEAD"]);
    let elsewhere = tempfile::tempdir().unwrap();
    let at = under(&elsewhere, "scratch");

    run(async {
        let (runner, loc) = located(&repo).await;
        loc.worktree_add(&runner, &at, "HEAD", None).await.unwrap();
        loc.worktree_remove(&runner, &at, false).await.unwrap();
        assert_eq!(loc.worktrees(&runner).await.unwrap().len(), 1);
    });
    assert_eq!(repo.git(["rev-parse", "HEAD"]), head);
}

#[test]
fn a_commit_exports_to_a_patch_file_named_for_its_summary() {
    let repo = two_commits();
    let out = tempfile::tempdir().unwrap();

    let written = run(async {
        let (runner, loc) = located(&repo).await;
        loc.format_patch(&runner, "HEAD", out.path()).await.unwrap()
    });

    assert_eq!(written.len(), 1, "{written:?}");
    let file = &written[0];
    assert!(file.exists(), "{}", file.display());
    assert!(
        file.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.contains("second-commit")),
        "the name carries the summary: {}",
        file.display()
    );

    // It is a mailbox-format patch, which is what `git am` reads on the other end.
    let body = std::fs::read_to_string(file).unwrap();
    assert!(body.starts_with("From "), "{body:.80}");
    assert!(
        body.contains("Subject: [PATCH] second commit"),
        "{body:.400}"
    );
    assert!(body.contains("+++ b/b.txt"), "{body:.600}");
}

#[test]
fn a_folder_already_in_use_is_refused_before_a_branch_is_made() {
    // git makes the branch first and looks at the path second, so this failed with "already
    // exists" and left the branch behind: no working tree, and a branch nobody asked for.
    let repo = two_commits();
    let elsewhere = tempfile::tempdir().unwrap();
    let taken = under(&elsewhere, "taken");
    std::fs::create_dir_all(taken.join("something")).unwrap();

    run(async {
        let (runner, loc) = located(&repo).await;
        let refused = loc
            .worktree_add(&runner, &taken, "HEAD", Some("wt/probe"))
            .await
            .expect_err("a folder with things in it is not somewhere a working tree can go");
        assert_eq!(refused.code(), "refused");
        assert!(
            refused.to_string().contains("folder of its own"),
            "{refused}"
        );
    });

    assert!(
        !repo
            .git(["branch", "--list", "wt/probe"])
            .contains("wt/probe"),
        "the branch should not have been made"
    );
}

#[test]
fn an_empty_folder_is_somewhere_a_worktree_can_go() {
    // Which is what a picker that only offers folders that exist leaves people with.
    let repo = two_commits();
    let elsewhere = tempfile::tempdir().unwrap();
    let empty = under(&elsewhere, "empty");
    std::fs::create_dir_all(&empty).unwrap();

    run(async {
        let (runner, loc) = located(&repo).await;
        loc.worktree_add(&runner, &empty, "HEAD", Some("wt/into-empty"))
            .await
            .unwrap();
    });
    assert!(empty.join("a.txt").exists());
}

/// A newline is a name character to git and to unix. Listed a line at a time, a tree under
/// `odd\nname` read as one at `odd`, which is not where it is: Undo's check for a branch
/// checked out elsewhere, which compares with its own path, took the branch here for another's.
#[cfg(unix)]
#[test]
fn a_working_tree_with_a_newline_in_its_path_is_listed_where_it_is() {
    let repo = two_commits();
    let elsewhere = tempfile::tempdir().unwrap();
    let at = under(&elsewhere, "odd\nname");
    run(async {
        let (runner, loc) = located(&repo).await;
        loc.worktree_add(&runner, &at, "HEAD", Some("side"))
            .await
            .unwrap();

        let list = loc.worktrees(&runner).await.unwrap();

        assert_eq!(list.len(), 2, "{list:?}");
        assert_eq!(std::path::Path::new(&list[1].path), at);
        assert_eq!(list[1].branch.as_deref(), Some("side"));
    });
}

/// A revision the command line passed on reached format-patch as an option: `--output=<file>`
/// emptied that file, or `<file>..HEAD` for a range, before git refused to write it.
#[test]
fn a_patch_revision_spelled_like_an_option_is_not_read_as_one() {
    let repo = two_commits();
    let out = tempfile::tempdir().unwrap();
    let kept = out.path().join("kept.txt");
    let ranged = out.path().join("kept.txt..HEAD");
    std::fs::write(&kept, "precious\n").unwrap();
    std::fs::write(&ranged, "precious\n").unwrap();
    let option = format!("--output={}", kept.display());

    let (one, range, count) = run(async {
        let (runner, loc) = located(&repo).await;
        (
            loc.format_patch(&runner, &option, out.path()).await,
            loc.format_patch_range(&runner, &option, "HEAD", out.path())
                .await,
            loc.count_range(&runner, &option, "HEAD").await,
        )
    });

    assert!(
        one.is_err() && range.is_err() && count.is_err(),
        "{one:?} {range:?} {count:?}"
    );
    assert_eq!(std::fs::read_to_string(&kept).unwrap(), "precious\n");
    assert_eq!(std::fs::read_to_string(&ranged).unwrap(), "precious\n");
}

/// A revision reached `worktree add` as an option: `--no-checkout` made a working tree with
/// nothing in it, said to be detached at the option.
#[test]
fn a_working_tree_revision_spelled_like_an_option_is_not_read_as_one() {
    let repo = two_commits();
    let elsewhere = tempfile::tempdir().unwrap();
    let at = under(&elsewhere, "scratch");

    run(async {
        let (runner, loc) = located(&repo).await;
        let added = loc.worktree_add(&runner, &at, "--no-checkout", None).await;

        assert!(added.is_err(), "{added:?}");
        assert_eq!(loc.worktrees(&runner).await.unwrap().len(), 1);
    });
}

#[test]
fn a_path_that_ends_in_a_space_keeps_it() {
    let list = parse_list(b"worktree /a \0HEAD abc\0branch refs/heads/main\0\0");
    assert_eq!(list[0].path, "/a ");
}

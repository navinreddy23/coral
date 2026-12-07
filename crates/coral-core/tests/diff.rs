//! Every shape `git diff` emits, checked against a live repository rather than only against
//! captured text, so the parser cannot drift from what git actually produces.

use std::fmt::Write as _;

use coral_core::diff::{DiffOptions, FileChange, LineKind};
use coral_core::process::GitRunner;
use coral_core::repo::RepoLocation;
use coral_core::testutil::TestRepo;

/// One repository carrying every case at once: add, delete, modify, rename, mode change,
/// binary, no-trailing-newline, and a path containing a space.
fn every_shape() -> TestRepo {
    let r = TestRepo::new()
        .write("mod.txt", "one\ntwo\nthree\n")
        .write("del.txt", "gone\n")
        .write("ren.txt", "old name\n")
        .write("mode.txt", "x\n")
        .write("nonl.txt", "no newline at end")
        .write("with space.txt", "spaced\n")
        .commit("base");

    let r = r
        .write("mod.txt", "one\nTWO\nthree\nfour\n")
        .write("nonl.txt", "no newline CHANGED")
        .write("add.txt", "brand new\n")
        .write("with space.txt", "spaced and changed\n");
    r.git(["rm", "--quiet", "del.txt"]);
    r.git(["mv", "ren.txt", "ren-new.txt"]);
    // Windows git records no executable bit, and `std::os::unix` is not compiled there at all,
    // so the mode-change shape and the test that reads it are unix-only.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(
            r.path().join("mode.txt"),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
    }
    r.git(["add", "--all"]);
    r
}

async fn staged(repo: &TestRepo) -> Vec<coral_core::diff::FileDiff> {
    let runner = GitRunner::discover().await.unwrap();
    let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
    loc.diff(&runner, true, &[], DiffOptions::default())
        .await
        .unwrap()
}

/// A path left conflicted, which git names `U` and gives no patch for.
///
/// The parser used to refuse the letter outright, and the panel that opened a conflicted file
/// showed "malformed git diff output" where the conflict should have been.
#[tokio::test]
async fn a_conflicted_path_is_unmerged_rather_than_an_error() {
    let r = TestRepo::new().write("f.txt", "one\ntwo\n").commit("base");
    r.git(["checkout", "-q", "-b", "side"]);
    let r = r.write("f.txt", "one\nSIDE\n").commit("side");
    r.git(["checkout", "-q", "-"]);
    let r = r.write("f.txt", "one\nMAIN\n").commit("main");
    // Conflicts, and is expected to, so it is run through `command` rather than `git`.
    r.command(["merge", "side"]).output().expect("spawn git");

    let runner = GitRunner::discover().await.unwrap();
    let loc = RepoLocation::discover(&runner, r.path()).await.unwrap();
    let files = loc
        .diff(&runner, true, &[], DiffOptions::default())
        .await
        .expect("a conflicted index still parses");

    let f = files.iter().find(|f| f.path == "f.txt").expect("f.txt");
    assert_eq!(f.change, FileChange::Unmerged);
}

#[tokio::test]
async fn classifies_every_kind_of_change() {
    let repo = every_shape();
    let files = staged(&repo).await;
    let find = |name: &str| {
        files
            .iter()
            .find(|f| f.path == name)
            .unwrap_or_else(|| panic!("{name} missing"))
    };

    assert_eq!(find("add.txt").change, FileChange::Added);
    assert_eq!(find("del.txt").change, FileChange::Deleted);
    assert_eq!(find("mod.txt").change, FileChange::Modified);
    assert_eq!(find("ren-new.txt").change, FileChange::Renamed);
    assert_eq!(
        find("ren-new.txt")
            .old_path
            .as_ref()
            .map(ToString::to_string)
            .as_deref(),
        Some("ren.txt")
    );
}

/// `diff --git a/with space.txt b/with space.txt` cannot be split reliably, and git does not
/// quote for a plain space. Paths therefore come from the NUL-delimited numstat.
#[tokio::test]
async fn a_path_containing_a_space_survives() {
    let repo = every_shape();
    let files = staged(&repo).await;

    let f = files
        .iter()
        .find(|f| f.path == "with space.txt")
        .expect("spaced path missing");
    assert_eq!(f.change, FileChange::Modified);
    assert!(
        !f.hunks.is_empty(),
        "the spaced file should still have hunks"
    );
}

#[tokio::test]
async fn line_numbers_and_kinds_track_through_a_hunk() {
    let repo = every_shape();
    let files = staged(&repo).await;
    let f = files.iter().find(|f| f.path == "mod.txt").unwrap();

    assert_eq!(f.added, Some(2));
    assert_eq!(f.removed, Some(1));
    let h = &f.hunks[0];
    assert_eq!((h.old_start, h.new_start), (1, 1));

    let kinds: Vec<_> = h.lines.iter().map(|l| l.kind).collect();
    assert_eq!(
        kinds,
        vec![
            LineKind::Context,
            LineKind::Remove,
            LineKind::Add,
            LineKind::Context,
            LineKind::Add
        ]
    );
    // Context advances both sides; an add advances only the new side.
    assert_eq!((h.lines[0].old_no, h.lines[0].new_no), (Some(1), Some(1)));
    assert_eq!((h.lines[1].old_no, h.lines[1].new_no), (Some(2), None));
    assert_eq!((h.lines[2].old_no, h.lines[2].new_no), (None, Some(2)));
    assert_eq!((h.lines[4].old_no, h.lines[4].new_no), (None, Some(4)));
}

/// `\ No newline at end of file` annotates the line above rather than being a line itself.
#[tokio::test]
async fn a_missing_trailing_newline_annotates_its_line() {
    let repo = every_shape();
    let files = staged(&repo).await;
    let f = files.iter().find(|f| f.path == "nonl.txt").unwrap();

    let h = &f.hunks[0];
    assert!(h.lines.iter().all(|l| l.kind != LineKind::Context));
    assert!(
        h.lines.iter().all(|l| l.no_newline),
        "both sides lack a trailing newline, and neither backslash line became a line"
    );
    assert!(h.lines.iter().all(|l| !l.text.starts_with(b"\\")));
}

#[tokio::test]
async fn a_binary_file_reports_no_counts_and_no_hunks() {
    let repo = TestRepo::new();
    std::fs::write(repo.path().join("bin.dat"), [0_u8, 1, 2, 0, 255, 3]).unwrap();
    let repo = repo.commit("base");
    std::fs::write(repo.path().join("bin.dat"), [9_u8, 8, 0, 7, 0, 6]).unwrap();
    repo.git(["add", "--all"]);

    let files = staged(&repo).await;
    let f = &files[0];
    assert!(f.binary);
    assert_eq!((f.added, f.removed), (None, None));
    assert!(f.hunks.is_empty(), "{:?}", f.hunks);
}

/// A path Git LFS holds has no lines of its own to show.
///
/// LFS keeps a pointer of three lines in the repository and the asset outside it, so its diff
/// is two changed lines of pointer. Staging one of them left the index holding a pointer with
/// no object named in it: it commits, and the file is gone from every clone after it.
#[tokio::test]
async fn a_path_git_lfs_holds_reports_no_counts_and_no_hunks() {
    let repo = TestRepo::new();
    // The attribute is what decides, so the driver itself is stood down; see the same fixture
    // in tests/conflict.rs.
    repo.git(["config", "filter.lfs.process", ""]);
    repo.git(["config", "filter.lfs.clean", "cat"]);
    repo.git(["config", "filter.lfs.smudge", "cat"]);
    let repo = repo
        .write(".gitattributes", "*.png filter=lfs\n")
        .write("logo.png", "oid 0\nsize 1\n")
        .write("plain.txt", "one\ntwo\n")
        .commit("base");
    let repo = repo
        .write("logo.png", "oid 9\nsize 9\n")
        .write("plain.txt", "one\nTWO\n");
    repo.git(["add", "--all"]);

    let files = staged(&repo).await;
    let find = |p: &str| files.iter().find(|f| f.path == p).expect(p);

    let asset = find("logo.png");
    assert!(asset.binary);
    assert_eq!((asset.added, asset.removed), (None, None));
    assert!(asset.hunks.is_empty(), "{:?}", asset.hunks);
    // And an ordinary file in the same diff still carries its lines.
    assert_eq!(find("plain.txt").added, Some(1));
    let hunks = &find("plain.txt").hunks;
    assert!(!hunks.is_empty(), "{hunks:?}");
}

/// A mode change carries no hunks; the file must still be reported.
#[cfg(unix)]
#[tokio::test]
async fn a_mode_only_change_is_reported_without_hunks() {
    let repo = every_shape();
    let files = staged(&repo).await;
    let f = files.iter().find(|f| f.path == "mode.txt").unwrap();

    assert_eq!((f.added, f.removed), (Some(0), Some(0)));
    assert!(f.hunks.is_empty(), "{:?}", f.hunks);
}

#[tokio::test]
async fn hunks_land_on_the_right_files_when_several_change_at_once() {
    let repo = every_shape();
    let files = staged(&repo).await;

    for f in &files {
        for h in &f.hunks {
            for l in &h.lines {
                assert!(
                    !l.text.starts_with(b"diff --git"),
                    "{}: a section boundary leaked into a hunk",
                    f.path
                );
            }
        }
    }
    let modded = files.iter().find(|f| f.path == "mod.txt").unwrap();
    assert!(modded.hunks[0].lines.iter().any(|l| l.text == "TWO"));
    let added = files.iter().find(|f| f.path == "add.txt").unwrap();
    assert!(added.hunks[0].lines.iter().any(|l| l.text == "brand new"));
}

#[tokio::test]
async fn a_clean_repository_diffs_to_nothing() {
    let repo = TestRepo::new().write("a.txt", "a\n").commit("base");
    let files = staged(&repo).await;
    assert!(files.is_empty(), "{files:?}");
}

/// Regression: splitting a patch on newlines leaves a trailing empty element, which is
/// indistinguishable from a context line whose single space was stripped. Reading until the
/// prefix stopped matching therefore appended a phantom context line to the *last* file of
/// every patch — invisible until a generated patch was fed back to `git apply`, which
/// rejected it because the hunk claimed one line more than the file has.
#[tokio::test]
async fn the_last_file_in_a_patch_gets_no_phantom_trailing_line() {
    let repo = TestRepo::new()
        .write("only.txt", "keep\ndrop me\ntail\n")
        .commit("base");
    let repo = repo.write("only.txt", "keep\ntail\n");
    repo.git(["add", "--all"]);

    let files = staged(&repo).await;
    let hunk = &files[0].hunks[0];

    let old: u32 = hunk
        .lines
        .iter()
        .filter(|l| l.kind != coral_core::diff::LineKind::Add)
        .count()
        .try_into()
        .unwrap();
    let new: u32 = hunk
        .lines
        .iter()
        .filter(|l| l.kind != coral_core::diff::LineKind::Remove)
        .count()
        .try_into()
        .unwrap();

    assert_eq!(
        old, hunk.old_lines,
        "parsed old-side lines must match the header"
    );
    assert_eq!(
        new, hunk.new_lines,
        "parsed new-side lines must match the header"
    );
    assert!(
        hunk.lines.iter().all(|l| !l.text.is_empty()),
        "no phantom empty line"
    );
}

/// Every hunk of every file must agree with its own header, which is what makes a generated
/// patch applicable.
#[tokio::test]
async fn every_hunk_agrees_with_its_header() {
    let repo = every_shape();
    for f in staged(&repo).await {
        for h in &f.hunks {
            let old = h.lines.iter().filter(|l| l.kind != LineKind::Add).count();
            let new = h
                .lines
                .iter()
                .filter(|l| l.kind != LineKind::Remove)
                .count();
            assert_eq!(u32::try_from(old).unwrap(), h.old_lines, "{}: old", f.path);
            assert_eq!(u32::try_from(new).unwrap(), h.new_lines, "{}: new", f.path);
        }
    }
}

#[test]
fn a_commit_diff_carries_hunks_for_one_file() {
    let repo = TestRepo::new()
        .write("a.txt", "one\ntwo\nthree\n")
        .write("b.txt", "keep\n")
        .commit("first")
        .write("a.txt", "one\nTWO\nthree\n")
        .commit("second");

    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let runner = GitRunner::discover().await.unwrap();
        let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();

        let files = loc
            .commit_diff(&runner, "HEAD", &["a.txt"], DiffOptions::default())
            .await
            .unwrap();
        assert_eq!(files.len(), 1, "narrowed to the one path asked for");
        let f = &files[0];
        assert_eq!(f.path, "a.txt");
        assert_eq!((f.added, f.removed), (Some(1), Some(1)));

        let lines = &f.hunks[0].lines;
        let added: Vec<_> = lines
            .iter()
            .filter(|l| l.kind == LineKind::Add)
            .map(|l| l.text.to_string())
            .collect();
        assert_eq!(added, ["TWO"]);
        // Old and new numbering is what a side-by-side view lays its two columns out from.
        let two = lines.iter().find(|l| l.text == "TWO").unwrap();
        assert_eq!((two.old_no, two.new_no), (None, Some(2)));
        let one = lines.iter().find(|l| l.text == "one").unwrap();
        assert_eq!((one.old_no, one.new_no), (Some(1), Some(1)));
    });
}

#[test]
fn the_first_commit_shows_its_contents_rather_than_nothing() {
    // Without --root a root commit diffs against nothing and the panel would look empty.
    let repo = TestRepo::new().write("a.txt", "hello\n").commit("first");

    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let runner = GitRunner::discover().await.unwrap();
        let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
        let files = loc
            .commit_diff(&runner, "HEAD", &[], DiffOptions::default())
            .await
            .unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].change, FileChange::Added);
        assert_eq!(files[0].hunks[0].lines[0].text, "hello");
    });
}

#[test]
fn a_merge_diffs_against_its_first_parent() {
    let repo = TestRepo::new().write("base.txt", "base\n").commit("root");
    repo.git(["checkout", "-q", "-b", "side"]);
    let repo = repo.write("side.txt", "side\n").commit("on side");
    repo.git(["checkout", "-q", "-"]);
    let repo = repo.write("main.txt", "main\n").commit("on main");
    repo.git(["merge", "--no-ff", "-m", "merge side", "side"]);

    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let runner = GitRunner::discover().await.unwrap();
        let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
        let files = loc
            .commit_diff(&runner, "HEAD", &[], DiffOptions::default())
            .await
            .unwrap();
        // What the merge brought in relative to the branch it was merged into, which is the
        // only reading a patch parser can represent.
        let paths: Vec<_> = files.iter().map(|f| f.path.to_string()).collect();
        assert_eq!(paths, ["side.txt"]);
    });
}

/// A side-by-side view shows the change where it sits in the file, so it needs all of it.
#[test]
fn whole_file_context_carries_the_lines_no_hunk_would_reach() {
    let mut before = String::new();
    for n in 1..=60 {
        writeln!(before, "line {n}").unwrap();
    }
    let after = before.replace("line 30\n", "line 30 changed\n");
    let repo = TestRepo::new()
        .write("a.txt", &before)
        .commit("first")
        .write("a.txt", &after)
        .commit("second");

    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let runner = GitRunner::discover().await.unwrap();
        let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();

        let narrow = loc
            .commit_diff(&runner, "HEAD", &["a.txt"], DiffOptions::default())
            .await
            .unwrap();
        let wide = loc
            .commit_diff(
                &runner,
                "HEAD",
                &["a.txt"],
                DiffOptions::default().whole_file(true),
            )
            .await
            .unwrap();

        let reaches = |files: &[coral_core::diff::FileDiff], text: &str| {
            files[0]
                .hunks
                .iter()
                .flat_map(|h| h.lines.iter())
                .any(|l| l.text == text)
        };

        // Three lines either side of line 30, and nothing of the rest of the file.
        assert!(reaches(&narrow, "line 27"));
        assert!(!reaches(&narrow, "line 1"));
        assert!(!reaches(&narrow, "line 60"));

        // One hunk holding the file end to end, with the change still marked as one.
        assert_eq!(wide[0].hunks.len(), 1);
        assert!(reaches(&wide, "line 1"));
        assert!(reaches(&wide, "line 60"));
        assert_eq!((wide[0].added, wide[0].removed), (Some(1), Some(1)));
        let changed = wide[0].hunks[0]
            .lines
            .iter()
            .filter(|l| l.kind != LineKind::Context)
            .count();
        assert_eq!(changed, 2, "one line out, one line in");
    });
}

/// A file git has never seen is all change, and the panel has to show it as such.
#[test]
fn an_untracked_file_is_a_diff_against_nothing() {
    let repo = TestRepo::new()
        .write("tracked.txt", "same\n")
        .commit("first");
    std::fs::write(repo.path().join("new.sh"), "one\ntwo\nthree\n").unwrap();

    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let runner = GitRunner::discover().await.unwrap();
        let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();

        // `git diff` knows about tracked paths only, which is why this needs its own read.
        let tracked = loc
            .diff(&runner, false, &["new.sh"], DiffOptions::default())
            .await
            .unwrap();
        assert!(tracked.is_empty(), "{tracked:?}");

        let file = loc
            .untracked_diff(&runner, "new.sh", DiffOptions::default())
            .await
            .unwrap()
            .expect("an untracked file has a diff");
        assert_eq!(file.path, "new.sh");
        assert_eq!(file.change, FileChange::Added);
        assert_eq!((file.added, file.removed), (Some(3), Some(0)));
        let texts: Vec<_> = file.hunks[0]
            .lines
            .iter()
            .map(|l| (l.kind, l.text.to_string()))
            .collect();
        assert_eq!(
            texts,
            [
                (LineKind::Add, "one".to_owned()),
                (LineKind::Add, "two".to_owned()),
                (LineKind::Add, "three".to_owned()),
            ]
        );
    });
}

/// Answering for a tracked file would claim every line of it was new.
#[test]
fn a_tracked_file_has_no_untracked_diff() {
    let repo = TestRepo::new().write("a.txt", "same\n").commit("first");
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let runner = GitRunner::discover().await.unwrap();
        let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
        assert!(
            loc.untracked_diff(&runner, "a.txt", DiffOptions::default())
                .await
                .unwrap()
                .is_none()
        );
    });
}

/// A reformatting commit rewrites a file without changing what it says.
#[test]
fn ignoring_whitespace_leaves_a_reformatting_commit_with_nothing_in_it() {
    let repo = TestRepo::new()
        .write("a.txt", "one\ntwo\nthree\n")
        .commit("first")
        .write("a.txt", "one\n\ttwo   \nthree\n")
        .commit("reindent");

    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let runner = GitRunner::discover().await.unwrap();
        let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();

        let counted = loc
            .commit_diff(&runner, "HEAD", &["a.txt"], DiffOptions::default())
            .await
            .unwrap();
        assert_eq!((counted[0].added, counted[0].removed), (Some(1), Some(1)));
        assert!(!counted[0].hunks.is_empty(), "{:?}", counted[0].hunks);

        let ignored = loc
            .commit_diff(
                &runner,
                "HEAD",
                &["a.txt"],
                DiffOptions::default().ignoring_whitespace(true),
            )
            .await
            .unwrap();
        // The counts as well as the hunks: heading a diff of nothing with "+1 −1" is the panel
        // disagreeing with itself.
        assert_eq!((ignored[0].added, ignored[0].removed), (Some(0), Some(0)));
        assert!(ignored[0].hunks.is_empty(), "{:?}", ignored[0].hunks);
    });
}

/// Ignoring whitespace must not hide a change that only looks like one.
#[test]
fn ignoring_whitespace_keeps_a_real_change() {
    let repo = TestRepo::new()
        .write("a.txt", "one\ntwo\n")
        .commit("first")
        .write("a.txt", "one\n  TWO  \n")
        .commit("reword and reindent");

    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let runner = GitRunner::discover().await.unwrap();
        let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
        let files = loc
            .commit_diff(
                &runner,
                "HEAD",
                &["a.txt"],
                DiffOptions::default().ignoring_whitespace(true),
            )
            .await
            .unwrap();
        assert_eq!((files[0].added, files[0].removed), (Some(1), Some(1)));
    });
}

/// Two commits picked out of the graph, compared directly.
#[test]
fn two_commits_compare_by_their_trees() {
    let repo = TestRepo::new()
        .write("a.txt", "one\n")
        .commit("first")
        .write("a.txt", "two\n")
        .write("b.txt", "added later\n")
        .commit("second")
        .write("c.txt", "later still\n")
        .commit("third");

    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let runner = GitRunner::discover().await.unwrap();
        let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();

        // Two commits apart, so the answer is not any one commit's own diff.
        let files = loc.compare(&runner, "HEAD~2", "HEAD").await.unwrap();
        let named: Vec<_> = files
            .iter()
            .map(|f| (f.path.to_string(), f.change))
            .collect();
        assert_eq!(
            named,
            [
                ("a.txt".to_owned(), FileChange::Modified),
                ("b.txt".to_owned(), FileChange::Added),
                ("c.txt".to_owned(), FileChange::Added),
            ]
        );

        // And the patch for one of them, which is what clicking a file asks for.
        let patch = loc
            .compare_diff(
                &runner,
                "HEAD~2",
                "HEAD",
                &["a.txt"],
                DiffOptions::default(),
            )
            .await
            .unwrap();
        assert_eq!(patch.len(), 1);
        assert_eq!((patch[0].added, patch[0].removed), (Some(1), Some(1)));
        let added: Vec<_> = patch[0].hunks[0]
            .lines
            .iter()
            .filter(|l| l.kind == LineKind::Add)
            .map(|l| l.text.to_string())
            .collect();
        assert_eq!(added, ["two"]);
    });
}

/// Given the pair the other way round, git compares the same two trees in the other direction.
#[test]
fn comparing_backwards_reads_as_the_reverse() {
    let repo = TestRepo::new()
        .write("a.txt", "one\n")
        .commit("first")
        .write("b.txt", "new file\n")
        .commit("second");

    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let runner = GitRunner::discover().await.unwrap();
        let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();

        let forward = loc.compare(&runner, "HEAD~1", "HEAD").await.unwrap();
        assert_eq!(forward[0].change, FileChange::Added);

        let backward = loc.compare(&runner, "HEAD", "HEAD~1").await.unwrap();
        assert_eq!(backward[0].change, FileChange::Deleted);
    });
}

#[test]
fn a_patch_past_the_guard_is_reported_without_its_hunks() {
    // One generated file the size of a kernel header dump costs a visible pause to parse, so
    // the panel is told the size rather than made to wait for it.
    let mut files = vec![coral_core::diff::FileDiff {
        path: "huge.txt".into(),
        old_path: None,
        change: coral_core::diff::FileChange::Added,
        binary: false,
        added: Some(1),
        removed: Some(0),
        hunks: Vec::new(),
        mode: None,
        too_large: false,
    }];
    let mut patch = b"diff --git a/huge.txt b/huge.txt\n".to_vec();
    patch.extend(vec![b'x'; coral_core::diff::LARGE_PATCH_BYTES + 1]);
    coral_core::diff::apply_patch(&mut files, &patch, coral_core::diff::DiffOptions::default())
        .unwrap();
    assert!(files[0].too_large);
    assert!(files[0].hunks.is_empty(), "{:?}", files[0].hunks);
}

#[test]
fn a_file_past_the_guard_leaves_the_others_beside_it_whole() {
    // The guard was on the length of the whole patch, so one generated file in a commit took
    // the hunks of every small file with it: each came back "too large" with nothing to show.
    let big = "x\n".repeat(coral_core::diff::LARGE_PATCH_BYTES / 2 + 1);
    let repo = TestRepo::new()
        .write("small.txt", "hello\n")
        .write("big.txt", &big)
        .commit("both");

    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let runner = GitRunner::discover().await.unwrap();
        let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
        let files = loc
            .commit_diff(&runner, "HEAD", &[], DiffOptions::default())
            .await
            .unwrap();
        let small = files.iter().find(|f| f.path == "small.txt").unwrap();
        assert!(!small.too_large, "a five-byte file is not too large");
        assert_eq!(small.hunks[0].lines[0].text, "hello");
        let huge = files.iter().find(|f| f.path == "big.txt").unwrap();
        assert!(huge.too_large);
        assert!(huge.hunks.is_empty(), "{:?}", huge.hunks);
    });
}

#[test]
fn the_guard_can_be_turned_off_for_a_reader_who_asked() {
    // Saying only that the contents were not read left no way to ever see such a file, so the
    // panel can ask again with the guard down and take the one-off parse knowingly.
    let mut files = vec![coral_core::diff::FileDiff {
        path: "huge.txt".into(),
        old_path: None,
        change: coral_core::diff::FileChange::Modified,
        binary: false,
        added: Some(1),
        removed: Some(1),
        hunks: Vec::new(),
        mode: None,
        too_large: false,
    }];

    let context = format!(" {}\n", "x".repeat(1000));
    let rows = coral_core::diff::LARGE_PATCH_BYTES / context.len() + 1;
    let mut patch = format!(
        "diff --git a/huge.txt b/huge.txt\n--- a/huge.txt\n+++ b/huge.txt\n@@ -1,{} +1,{} @@\n-one\n+ONE\n",
        rows + 1,
        rows + 1
    );
    patch.push_str(&context.repeat(rows));
    assert!(patch.len() > coral_core::diff::LARGE_PATCH_BYTES);

    let options = coral_core::diff::DiffOptions::default().guarding_large(false);
    coral_core::diff::apply_patch(&mut files, patch.as_bytes(), options).unwrap();
    assert!(!files[0].too_large, "the reader asked for it");
    assert_eq!(files[0].hunks.len(), 1, "and the hunks came back");
}

#[cfg(unix)]
#[tokio::test]
async fn a_mode_only_change_says_which_modes() {
    // Without the two modes the panel had a file listed as modified and "No line changes." to
    // say about it, which is true and explains nothing.
    let repo = TestRepo::new().write("f.sh", "echo hi\n").commit("base");
    std::fs::set_permissions(
        repo.path().join("f.sh"),
        std::os::unix::fs::PermissionsExt::from_mode(0o755),
    )
    .unwrap();

    let runner = coral_core::process::GitRunner::discover().await.unwrap();
    let loc = coral_core::repo::RepoLocation::discover(&runner, repo.path())
        .await
        .unwrap();
    let files = loc
        .diff(
            &runner,
            false,
            &[],
            coral_core::diff::DiffOptions::default(),
        )
        .await
        .unwrap();

    let mode = files[0].mode.as_ref().expect("the modes are reported");
    assert_eq!(mode.old, "100644");
    assert_eq!(mode.new, "100755");
    assert!(files[0].hunks.is_empty(), "and there are no lines to show");
}

/// A new file too large to read is reported as too large without being read.
///
/// `--no-index` makes a patch as large as the file, and holding one only to be told it was too
/// large to show is the thing the guard exists to avoid: a 300 MB log file dropped into a
/// repository took the window from 190 MB to 485 MB on a single click.
#[tokio::test]
async fn an_untracked_file_past_the_guard_is_not_read() {
    let repo = TestRepo::new().write("a.txt", "a\n").commit("base");
    let big = "a line of perfectly ordinary text\n".repeat(200_000);
    assert!(big.len() > coral_core::diff::LARGE_PATCH_BYTES);
    std::fs::write(repo.path().join("dump.log"), &big).unwrap();

    let runner = GitRunner::discover().await.unwrap();
    let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
    let file = loc
        .untracked_diff(&runner, "dump.log", DiffOptions::default())
        .await
        .unwrap()
        .expect("an untracked file has a diff against nothing");

    assert!(file.too_large);
    assert!(file.hunks.is_empty(), "{:?}", file.hunks);
    assert!(!file.binary);
    // And it still says how much of it there is, which the guard used to answer with zero.
    assert_eq!(file.added, Some(200_000));
    assert_eq!(file.removed, Some(0));
}

/// Asked for anyway, the same file is read end to end.
#[tokio::test]
async fn the_same_file_is_read_when_the_guard_is_lifted() {
    let repo = TestRepo::new().write("a.txt", "a\n").commit("base");
    let big = "a line of perfectly ordinary text\n".repeat(200_000);
    std::fs::write(repo.path().join("dump.log"), &big).unwrap();

    let runner = GitRunner::discover().await.unwrap();
    let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
    let options = DiffOptions {
        guard_large: false,
        ..DiffOptions::default()
    };
    let file = loc
        .untracked_diff(&runner, "dump.log", options)
        .await
        .unwrap()
        .expect("an untracked file has a diff against nothing");

    assert!(!file.too_large);
    assert_eq!(file.added, Some(200_000));
}

#[tokio::test]
async fn the_working_tree_compares_with_any_commit_staged_or_not_but_without_untracked_files() {
    let repo = TestRepo::new()
        .write("a.txt", "a\n")
        .write("b.txt", "b\n")
        .write("c.txt", "c\n")
        .commit("first");
    let first = repo.git(["rev-parse", "HEAD"]).trim().to_owned();
    let repo = repo.write("a.txt", "a, committed since\n").commit("second");
    let repo = repo
        .write("b.txt", "b, staged\n")
        .write("c.txt", "c, not staged\n");
    repo.git(["add", "b.txt"]);
    let repo = repo.write("new.txt", "nobody added this\n");

    let runner = GitRunner::discover().await.unwrap();
    let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
    let mut listed: Vec<_> = loc
        .changed_since(&runner, &first)
        .await
        .unwrap()
        .into_iter()
        .map(|f| f.path)
        .collect();
    listed.sort();
    assert_eq!(listed, ["a.txt", "b.txt", "c.txt"]);

    let files = loc
        .diff_since(&runner, &first, &["a.txt"], DiffOptions::default())
        .await
        .unwrap();
    assert_eq!(files.len(), 1);
    let lines: Vec<_> = files[0].hunks[0]
        .lines
        .iter()
        .map(|l| (l.kind, l.text.to_string()))
        .collect();
    assert_eq!(
        lines,
        [
            (LineKind::Remove, "a".to_owned()),
            (LineKind::Add, "a, committed since".to_owned()),
        ]
    );
}

#[tokio::test]
async fn the_merge_base_is_where_two_branches_parted_and_none_for_unrelated_histories() {
    let repo = TestRepo::new().write("a.txt", "a\n").commit("base");
    let base = repo.git(["rev-parse", "HEAD"]).trim().to_owned();
    repo.git(["checkout", "--quiet", "-b", "side"]);
    let repo = repo.write("side.txt", "s\n").commit("on the side");
    repo.git(["checkout", "--quiet", "main"]);
    let repo = repo.write("main.txt", "m\n").commit("on main");
    repo.git(["checkout", "--quiet", "--orphan", "elsewhere"]);
    let repo = repo.write("other.txt", "o\n").commit("unrelated");

    let runner = GitRunner::discover().await.unwrap();
    let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();
    assert_eq!(
        loc.merge_base(&runner, "main", "side")
            .await
            .unwrap()
            .as_deref(),
        Some(base.as_str())
    );
    assert_eq!(
        loc.merge_base(&runner, "main", "elsewhere").await.unwrap(),
        None
    );
    assert!(
        loc.merge_base(&runner, "main", "nothing-by-that-name")
            .await
            .is_err()
    );
}

#[tokio::test]
async fn since_a_branch_named_like_a_folder_is_the_branch() {
    // git takes `docs` as either and refuses both, "ambiguous argument", unless something
    // after it says where the revisions end.
    let repo = TestRepo::new().write("docs/a.md", "one\n").commit("base");
    repo.git(["branch", "docs"]);
    let repo = repo.write("docs/a.md", "two\n");
    let runner = GitRunner::discover().await.unwrap();
    let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();

    let listed = loc.changed_since(&runner, "docs").await.unwrap();
    assert_eq!(listed.len(), 1);
    let files = loc
        .diff_since(&runner, "docs", &[], DiffOptions::default())
        .await
        .unwrap();
    assert_eq!(files.len(), 1);
}

/// A revision the command line took after `--` reached diff-tree as an option:
/// `--output=<file>` wrote the comparison over that file and said nothing differed.
#[tokio::test(flavor = "multi_thread")]
async fn a_compared_revision_spelled_like_an_option_is_not_read_as_one() {
    let repo = TestRepo::new()
        .write("a.txt", "one\n")
        .commit("first")
        .write("a.txt", "two\n")
        .commit("second");
    let dir = tempfile::tempdir().unwrap();
    let kept = dir.path().join("kept.txt");
    std::fs::write(&kept, "precious\n").unwrap();
    let runner = GitRunner::discover().await.unwrap();
    let loc = RepoLocation::discover(&runner, repo.path()).await.unwrap();

    let option = format!("--output={}", kept.display());
    let first = loc.compare(&runner, &option, "HEAD").await;
    let second = loc.compare(&runner, "HEAD~1", &option).await;

    assert!(first.is_err() && second.is_err(), "{first:?} {second:?}");
    assert_eq!(std::fs::read_to_string(&kept).unwrap(), "precious\n");
}

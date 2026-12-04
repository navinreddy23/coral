//! The topological walk over a commit-graph file, which is what the window's first paint and
//! its full graph both come from when a repository has one.

use std::collections::{HashMap, HashSet};

use coral_core::graph::{
    CommitNode, CommitStream, GixCommitStream, Order, StreamOpts, SubprocessCommitStream,
    WalkControl,
};
use coral_core::process::GitRunner;
use coral_core::testutil::TestRepo;

fn collect(stream: &dyn CommitStream, opts: &StreamOpts) -> Vec<CommitNode> {
    let mut out = Vec::new();
    stream
        .walk(opts, &mut |n| {
            out.push(n);
            WalkControl::Continue
        })
        .unwrap_or_else(|e| panic!("{} walk failed: {e}", stream.name()));
    out
}

/// Branches off old and new points, merges both ways, an octopus and a second root.
fn tangled() -> TestRepo {
    let r = TestRepo::new().write("base.txt", "0\n").commit("base");
    let r = r.write("base.txt", "1\n").commit("main 1");
    r.git(["checkout", "--quiet", "-b", "old-topic", "HEAD~1"]);
    let r = r.write("t.txt", "t1\n").commit("old topic 1");
    let r = r.write("t.txt", "t2\n").commit("old topic 2");
    r.git(["checkout", "--quiet", "main"]);
    let r = r.write("base.txt", "2\n").commit("main 2");
    r.git(["checkout", "--quiet", "-b", "a"]);
    let r = r.write("a.txt", "a\n").commit("a1");
    r.git(["checkout", "--quiet", "-b", "b", "main"]);
    let r = r.write("b.txt", "b\n").commit("b1");
    r.git(["checkout", "--quiet", "main"]);
    r.git(["merge", "--quiet", "--no-ff", "-m", "octopus", "a", "b"]);
    r.git([
        "merge",
        "--quiet",
        "--no-ff",
        "-m",
        "take the old topic",
        "old-topic",
    ]);
    r.git(["checkout", "--quiet", "a"]);
    r.git(["merge", "--quiet", "--no-ff", "-m", "a takes main", "main"]);
    r.git(["checkout", "--quiet", "--orphan", "orphan"]);
    r.git(["rm", "-rf", "--quiet", "--cached", "."]);
    let r = r.write("o.txt", "o\n").commit("orphan root");
    r.git(["checkout", "--quiet", "main"]);
    r.git(["tag", "-a", "-m", "old", "v0", "main~3"]);
    r
}

fn write_graph(repo: &TestRepo) {
    repo.git(["commit-graph", "write", "--reachable", "--no-progress"]);
    assert!(repo.path().join(".git/objects/info/commit-graph").exists());
}

/// Commits made after the commit-graph was written, including a merge of one in it and one not.
fn grow_past_the_graph(repo: TestRepo) -> TestRepo {
    let r = repo.write("late.txt", "1\n").commit("late 1");
    r.git(["checkout", "--quiet", "-b", "late-topic", "b"]);
    let r = r.write("lt.txt", "x\n").commit("late topic");
    r.git(["checkout", "--quiet", "main"]);
    r.git([
        "merge",
        "--quiet",
        "--no-ff",
        "-m",
        "late merge",
        "late-topic",
    ]);
    r
}

async fn streams(path: &std::path::Path) -> (GixCommitStream, SubprocessCommitStream) {
    let runner = GitRunner::discover().await.unwrap();
    (
        GixCommitStream::open(path).unwrap(),
        SubprocessCommitStream::new(runner, path),
    )
}

fn dag(nodes: &[CommitNode]) -> HashMap<gix::ObjectId, Vec<gix::ObjectId>> {
    nodes.iter().map(|n| (n.id, n.parents.to_vec())).collect()
}

fn assert_children_first(nodes: &[CommitNode]) {
    let mut seen = HashSet::new();
    for n in nodes {
        for p in &n.parents {
            assert!(
                !seen.contains(p),
                "parent {p} came before its child {}",
                n.id
            );
        }
        assert!(seen.insert(n.id), "{} came twice", n.id);
    }
}

/// Every prefix the walk can be stopped at is the start of the whole walk, which is what lets
/// the first paint be drawn in the order the full graph will have.
fn assert_prefixes(gix: &GixCommitStream, full: &[CommitNode], whole: &StreamOpts) {
    for k in 1..=full.len() {
        let opts = StreamOpts {
            max_count: Some(k as u64),
            ..whole.clone()
        };
        let ids: Vec<_> = collect(gix, &opts).into_iter().map(|n| n.id).collect();
        let want: Vec<_> = full[..k].iter().map(|n| n.id).collect();
        assert_eq!(
            ids, want,
            "the walk stopped at {k} is not the start of the full walk"
        );
    }
}

async fn check(repo: &TestRepo) {
    for order in [Order::Date, Order::Topological] {
        check_in(repo, order).await;
    }
}

async fn check_in(repo: &TestRepo, order: Order) {
    let (gix, sub) = streams(repo.path()).await;
    let opts = StreamOpts {
        order,
        ..StreamOpts::default()
    };
    let full = collect(&gix, &opts);
    assert_eq!(dag(&full), dag(&collect(&sub, &opts)));
    assert_children_first(&full);
    assert_prefixes(&gix, &full, &opts);
    assert_eq!(full, collect(&gix, &opts), "the same walk twice");
    assert_eq!(
        gix.count(&opts).unwrap(),
        Some(full.len() as u64),
        "counted without walking, the same number of rows"
    );

    let first = StreamOpts {
        first_parent: true,
        ..opts
    };
    let mainline = collect(&gix, &first);
    let ids: HashSet<_> = mainline.iter().map(|n| n.id).collect();
    let git: HashSet<_> = collect(&sub, &first).into_iter().map(|n| n.id).collect();
    assert_eq!(ids, git, "first-parent reaches what git's does");
    assert_prefixes(&gix, &mainline, &first);
    assert_eq!(gix.count(&first).unwrap(), Some(mainline.len() as u64));
}

/// A history made over days, an hour between each step: branches worked on in turn, an old
/// topic merged late, an octopus, a criss-cross, an orphan and a tag. With no two commits in
/// one second the date order has no ties to break, so it must be git's to the row.
struct ByTheHour {
    repo: TestRepo,
    hour: u32,
}

impl ByTheHour {
    fn git(&mut self, args: &[&str]) -> &mut Self {
        self.hour += 1;
        self.repo.git_at(self.hour, args);
        self
    }

    fn commit(&mut self, message: &str) -> &mut Self {
        self.git(&["commit", "--quiet", "--allow-empty", "-m", message])
    }

    fn switch(&mut self, args: &[&str]) -> &mut Self {
        let mut all = vec!["checkout", "--quiet"];
        all.extend_from_slice(args);
        self.repo.git(all);
        self
    }

    fn history() -> Self {
        let mut h = Self {
            repo: TestRepo::new(),
            hour: 0,
        };
        h.commit("base").commit("main 1");
        h.switch(&["-b", "old-topic", "HEAD~1"])
            .commit("old topic 1");
        h.switch(&["main"]).commit("main 2");
        h.switch(&["-b", "a"]).commit("a1");
        h.switch(&["old-topic"]).commit("old topic 2");
        h.switch(&["-b", "b", "main"]).commit("b1");
        h.switch(&["a"]).commit("a2");
        h.switch(&["main"]).commit("main 3");
        h.git(&["merge", "--quiet", "--no-ff", "-m", "octopus", "a", "b"]);
        h.switch(&["b"]).commit("b2");
        h.switch(&["main"]).git(&[
            "merge",
            "--quiet",
            "--no-ff",
            "-m",
            "take the old topic",
            "old-topic",
        ]);
        h.switch(&["a"])
            .git(&["merge", "--quiet", "--no-ff", "-m", "a takes main", "main"]);
        h.switch(&["main"])
            .git(&["merge", "--quiet", "--no-ff", "-m", "main takes a", "a~1"]);
        // Every commit here is empty, so the orphan starts with nothing staged to clear.
        h.switch(&["--orphan", "orphan"]);
        h.commit("orphan root").commit("orphan 2");
        h.switch(&["main"]).commit("main 4");
        h.repo.git(["tag", "-a", "-m", "old", "v0", "main~3"]);
        h
    }

    /// Commits after the commit-graph was written, one a merge of a commit in it.
    fn grow(&mut self) {
        self.switch(&["b"]).commit("late b");
        self.switch(&["main"]).commit("late main").git(&[
            "merge",
            "--quiet",
            "--no-ff",
            "-m",
            "late merge",
            "b",
        ]);
    }
}

/// The walk's rows are exactly git's `--date-order`, plain and first-parent.
async fn assert_as_git_dates(repo: &TestRepo) {
    let (gix, _) = streams(repo.path()).await;
    for first_parent in [false, true] {
        let opts = StreamOpts {
            first_parent,
            ..StreamOpts::default()
        };
        let ours: Vec<String> = collect(&gix, &opts)
            .iter()
            .map(|n| n.id.to_string())
            .collect();
        let mut args = vec!["rev-list", "--all", "--date-order"];
        if first_parent {
            args.push("--first-parent");
        }
        let git: Vec<String> = repo.git(args).lines().map(str::to_owned).collect();
        assert_eq!(
            ours, git,
            "not git's date order (first parent: {first_parent})"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn date_order_is_gits_in_a_repository_wholly_in_its_commit_graph() {
    let h = ByTheHour::history();
    write_graph(&h.repo);
    assert_as_git_dates(&h.repo).await;
    check(&h.repo).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn date_order_is_gits_with_commits_made_after_the_commit_graph() {
    let mut h = ByTheHour::history();
    write_graph(&h.repo);
    h.grow();
    assert_as_git_dates(&h.repo).await;
    check(&h.repo).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn date_order_is_gits_without_a_commit_graph() {
    let mut h = ByTheHour::history();
    h.grow();
    assert_as_git_dates(&h.repo).await;
}

/// Branches worked on in turn come out in turn, newest first, rather than each branch whole.
#[tokio::test(flavor = "multi_thread")]
async fn date_order_interleaves_branches_by_when_they_were_committed() {
    let mut h = ByTheHour::history();
    write_graph(&h.repo);
    h.grow();
    let (gix, _) = streams(h.repo.path()).await;
    let subjects = |order| -> Vec<String> {
        collect(
            &gix,
            &StreamOpts {
                order,
                ..StreamOpts::default()
            },
        )
        .iter()
        .map(|n| h.repo.git(["log", "-1", "--format=%s", &n.id.to_string()]))
        .collect()
    };
    let by_date = subjects(Order::Date);
    let at = |s: &str| by_date.iter().position(|x| x == s).unwrap();
    assert!(at("b2") < at("a2"), "b2, committed after a2, is above it");
    assert!(at("a2") < at("b1"), "and a2 above b1: {by_date:?}");
    assert!(at("orphan 2") < at("a takes main"), "{by_date:?}");

    let grouped = subjects(Order::Topological);
    let at = |s: &str| grouped.iter().position(|x| x == s).unwrap();
    assert_eq!(
        at("a1"),
        at("a2") + 1,
        "a's commits in one run: {grouped:?}"
    );
}

/// A rebase stamps a whole series with one second. Two such series on two branches stay each
/// in one run, where git's own tie-break alternates between them row by row.
#[tokio::test(flavor = "multi_thread")]
async fn series_committed_in_one_second_stay_together() {
    let repo = TestRepo::new();
    repo.git_at(1, ["commit", "--quiet", "--allow-empty", "-m", "base"]);
    for branch in ["x", "y"] {
        repo.git(["checkout", "--quiet", "-b", branch, "main"]);
        for n in 1..=3 {
            let message = format!("{branch}{n}");
            repo.git_at(
                2,
                ["commit", "--quiet", "--allow-empty", "-m", message.as_str()],
            );
        }
    }
    write_graph(&repo);
    let (gix, _) = streams(repo.path()).await;
    let rows: Vec<String> = collect(&gix, &StreamOpts::default())
        .iter()
        .map(|n| repo.git(["log", "-1", "--format=%s", &n.id.to_string()]))
        .collect();
    let joined = rows.join(" ");
    assert!(
        joined.contains("x3 x2 x1") && joined.contains("y3 y2 y1"),
        "each series in one run: {joined}"
    );
    assert_eq!(rows.last().map(String::as_str), Some("base"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_repository_wholly_in_its_commit_graph() {
    let repo = tangled();
    write_graph(&repo);
    check(&repo).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn commits_made_after_the_commit_graph_was_written() {
    let repo = tangled();
    write_graph(&repo);
    let repo = grow_past_the_graph(repo);
    check(&repo).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_merge_shows_the_line_it_brought_in_before_the_one_it_was_made_on() {
    let repo = TestRepo::new().write("a.txt", "0\n").commit("start");
    repo.git(["checkout", "--quiet", "-b", "topic"]);
    let repo = repo.write("t.txt", "t\n").commit("topic work");
    repo.git(["checkout", "--quiet", "main"]);
    let repo = repo.write("a.txt", "1\n").commit("main work");
    repo.git(["merge", "--quiet", "--no-ff", "-m", "merge topic", "topic"]);
    repo.git(["branch", "--quiet", "-D", "topic"]);
    write_graph(&repo);

    let (gix, _) = streams(repo.path()).await;
    let summaries: Vec<String> = collect(&gix, &StreamOpts::default())
        .iter()
        .map(|n| {
            repo.git(["log", "-1", "--format=%s", &n.id.to_string()])
                .trim()
                .to_owned()
        })
        .collect();
    assert_eq!(
        summaries,
        ["merge topic", "topic work", "main work", "start"]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stash_is_counted_as_the_one_row_it_is_drawn_as() {
    let repo = tangled();
    std::fs::write(repo.path().join("base.txt"), "changed\n").unwrap();
    std::fs::write(repo.path().join("new.txt"), "untracked\n").unwrap();
    repo.git(["stash", "push", "--quiet", "--include-untracked"]);
    write_graph(&repo);
    let (gix, _) = streams(repo.path()).await;
    let rows = collect(&gix, &StreamOpts::default()).len() as u64;
    assert_eq!(gix.count(&StreamOpts::default()).unwrap(), Some(rows));
}

#[tokio::test(flavor = "multi_thread")]
async fn without_a_commit_graph_nothing_is_counted() {
    let repo = tangled();
    let (gix, _) = streams(repo.path()).await;
    assert_eq!(gix.count(&StreamOpts::default()).unwrap(), None);
}

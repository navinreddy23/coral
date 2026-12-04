use gix::ObjectId;
use smallvec::SmallVec;

use crate::error::CoralError;

/// One node of the commit DAG, without the strings. Consumed immediately by the row builder
/// and never accumulated, so the 24 bytes of inline parent storage cost nothing at rest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitNode {
    pub id: ObjectId,
    pub parents: SmallVec<[ObjectId; 2]>,
    pub commit_time: i64,
    /// A stash whose index and untracked-files parents were dropped, so that it reads as an
    /// ordinary commit on the one it was taken from.
    pub stash: bool,
}

/// Emission order.
///
/// [`Order::Date`] and [`Order::Topological`] both never emit a parent before its children, and
/// without a commit-graph must count children over the entire graph before they can emit one
/// row (1.5 s on the kernel), while [`Order::CommitTime`] emits immediately (6 ms for a
/// screenful) but can place a child before its parent when committer clocks disagree. With one,
/// either of the first two is as cheap for a screenful; see
/// [`super::GixCommitStream::first_paint_order`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Order {
    /// Newest first across every branch, as `git log --date-order` and `GitKraken` show it: a
    /// branch worked on this week is near the top whatever else was merged since.
    #[default]
    Date,
    /// Each line followed down until something else leads to it, as `git log --topo-order`: a
    /// branch's commits in one run, but a long one pushes every other branch pages down.
    Topological,
    /// The quick stand-in for a first paint without a commit-graph, replaced by a final order.
    CommitTime,
}

impl Order {
    /// Whether rows in this order are where the full walk will put them.
    #[must_use]
    pub const fn is_final(self) -> bool {
        !matches!(self, Self::CommitTime)
    }
}

/// Where a walk starts.
///
/// Ref names rather than object ids, and deliberately so: resolving to an id here would pin the
/// walk to where the branch stood when the user picked it, so a commit made onto a soloed
/// branch would never appear. The names are resolved once per walk instead.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Tips {
    /// Every ref that resolves to a commit, plus HEAD.
    #[default]
    All,
    /// Every one of those but these, by full ref name. HEAD comes too unless it is one of them.
    Except(Vec<String>),
    /// Only these, by full ref name. Empty is an empty graph, and says so rather than quietly
    /// meaning "all" — which is what a bare `Vec` could not distinguish.
    Only(Vec<String>),
}

#[derive(Clone, Debug, Default)]
pub struct StreamOpts {
    pub tips: Tips,
    pub order: Order,
    pub first_parent: bool,
    pub max_count: Option<u64>,
}

impl StreamOpts {
    /// Rows the provisional walk stops at.
    ///
    /// Deliberately not [`super::wire::ROWS_PER_FRAME`], which it once shared: the frame cap
    /// exists to save round trips and the larger it grows the better, while this is on the
    /// 300 ms first-paint budget and every row costs. A few screenfuls is all it has to cover.
    pub const FIRST_PAINT_ROWS: u64 = 4096;

    /// The first screen: all tips, in whichever `order` the stream can give quickly.
    #[must_use]
    pub fn first_paint(rows: u64, order: Order) -> Self {
        Self {
            order,
            max_count: Some(rows),
            ..Self::default()
        }
    }
}

/// Returned by the sink to stop the walk early.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WalkControl {
    Continue,
    Stop,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WalkStats {
    pub commits: u64,
    pub edges: u64,
}

/// A source of commits in a defined order.
///
/// Deliberately synchronous: the gix implementation is mmap plus inflate, which is CPU-bound,
/// so making this async would box a future per commit to buy nothing. Callers run it on
/// `spawn_blocking`.
pub trait CommitStream: Send + Sync {
    /// Identifies the implementation in benchmarks and error messages.
    fn name(&self) -> &'static str;

    /// Emits commits in `opts.order`. Stopping after *k* emissions must leave a valid prefix
    /// of that order, which is what lets the UI paint before the walk finishes.
    ///
    /// # Errors
    /// Propagates repository read failures.
    fn walk(
        &self,
        opts: &StreamOpts,
        sink: &mut dyn FnMut(CommitNode) -> WalkControl,
    ) -> Result<WalkStats, CoralError>;

    /// The line the graph keeps in its first lane; `None` for an unborn or unreadable HEAD.
    fn trunk(&self) -> Option<Trunk>;
}

/// The line the user is on, which the graph keeps straight down its first lane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Trunk {
    /// The commit the kept line runs down from: HEAD's, or during a bisect the tip of the
    /// branch it started from, which stays put while the bisect moves HEAD about its history.
    pub head: ObjectId,
    /// Where the upstream of HEAD's branch is, when it has one. Ahead of HEAD after a fetch,
    /// and then the same line goes on up to it; a local branch built on HEAD is not.
    pub upstream: Option<ObjectId>,
    /// For a detached HEAD outside a bisect, where the main line it most likely sits on is:
    /// main, master or the remote's default. Where the history above HEAD forks, it says which
    /// way HEAD's line goes on up.
    pub left_from: Option<ObjectId>,
}

/// The branches a detached HEAD is looked for on, in order: the names a repository's main line
/// goes by.
pub(crate) const MAIN_LINES: [&str; 3] = [
    "refs/heads/main",
    "refs/heads/master",
    "refs/remotes/origin/HEAD",
];

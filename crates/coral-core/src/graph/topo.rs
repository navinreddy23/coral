//! A walk that never emits a parent before its children and can stop early for the cost of
//! what it emitted, in date order or in topological order.
//!
//! git's incremental topological walk, and gix's port of it, count every commit's children
//! down to the generation of the *lowest* tip before emitting anything. On the kernel that is
//! the whole history: its oldest tags sit a few commits above the root, so the first row costs
//! as much as all 1.5 million (`count_indegree_walked` equals the commit count in
//! `GIT_TRACE2_PERF`). That is why the window used to paint a commit-time walk first and
//! re-order every row once the real one landed.
//!
//! Here the bound is per commit instead. A commit's children all have a higher generation than
//! it does, so once discovery has gone below a commit's generation its count of children is
//! final, and it can be emitted as soon as they have been. The first screenful then costs only
//! the generations above it, and a walk stopped after *k* rows is exactly the first *k* rows of
//! the full one, so the first paint is already in the final order.
//! <https://git-scm.com/docs/commit-graph#_generation_numbers>
//!
//! Of the commits whose children have all been emitted, date order takes the newest and
//! topological order the one made ready last. Between two of the same second date order also
//! takes the one made ready last, where git takes the first: a rebase stamps a whole series
//! with one second, and taking the first zig-zags row by row between two such series on
//! different branches, where taking the last carries on down the line it is on.

use std::collections::{BinaryHeap, HashMap, HashSet};

use gix::ObjectId;
use gix::commitgraph::{Graph, Position};
use smallvec::SmallVec;

use super::stream::Order;
use crate::error::CoralError;

/// The generation given to commits newer than the commit-graph file. Their children are newer
/// still, so ordering them above everything in the file keeps the rule that a child's
/// generation is higher than its parent's.
const ABOVE_GRAPH: u32 = u32::MAX;

const DISCOVERED: u8 = 1;
const EXPLORED: u8 = 2;
const EMITTED: u8 = 4;

/// A commit the commit-graph does not have, read from the object database instead: one made
/// since it was written, or any commit at all in a repository without one.
struct Loose {
    id: ObjectId,
    parents: SmallVec<[ObjectId; 2]>,
    time: i64,
}

/// What [`walk`] hands each commit to: its id, every parent, and its commit time. Returns false
/// to stop the walk.
pub type Visit<'v> = dyn FnMut(ObjectId, &[ObjectId], i64) -> bool + 'v;

/// Emits every commit reachable from `tips` with no parent before any of its children.
///
/// In [`Order::Topological`], a merge's second parent's line comes before its first parent's,
/// and a line is followed down until it reaches a commit that something else still leads to —
/// the order `git log --topo-order` draws. Otherwise the newest commit whose children have all
/// been emitted comes next, as `git log --date-order` draws it.
///
/// Without a `graph`, every commit is read from the object database and none can be emitted
/// until all of them have been, which is what any such walk costs without generation numbers.
/// The commits in `boundary` are a shallow clone's edge and are read as having no parents.
///
/// # Errors
/// [`CoralError::Protocol`] for a commit-graph or a commit that cannot be read.
pub fn walk<S: std::hash::BuildHasher>(
    repo: &gix::Repository,
    (graph, boundary): (Option<&Graph>, &HashSet<ObjectId, S>),
    tips: &[ObjectId],
    first_parent: bool,
    order: Order,
    visit: &mut Visit<'_>,
) -> Result<(), CoralError> {
    let mut w = Walk::new(repo, graph, boundary, first_parent);
    w.by_date = order != Order::Topological;
    let mut starts = Vec::with_capacity(tips.len());
    for tip in tips {
        let node = w.node_of(*tip)?;
        w.discover(node);
        starts.push((w.time(node), node));
    }
    // Newest last, so that among tips of one second the newest is the first taken.
    starts.sort_unstable();
    for (_, node) in starts {
        w.make_ready(node);
    }
    w.run(visit)
}

/// How many of the commits reachable from `tips` are not in `hidden`: the row count a full
/// [`walk`] of them will have, for a fraction of its cost, so the first screen can already
/// say how long the history is and scroll as far as it goes.
///
/// # Errors
/// [`CoralError::Protocol`] for a commit-graph or a commit that cannot be read.
pub fn count<S: std::hash::BuildHasher>(
    repo: &gix::Repository,
    graph: &Graph,
    tips: &[ObjectId],
    first_parent: bool,
    hidden: &std::collections::HashSet<ObjectId, S>,
) -> Result<u64, CoralError> {
    let whole: HashSet<ObjectId> = HashSet::new();
    let mut w = Walk::new(repo, Some(graph), &whole, first_parent);
    let mut todo = Vec::with_capacity(tips.len());
    for tip in tips {
        let node = w.node_of(*tip)?;
        if w.state[node as usize] & DISCOVERED == 0 {
            w.state[node as usize] |= DISCOVERED;
            todo.push(node);
        }
    }
    let mut reached = 0_u64;
    while let Some(node) = todo.pop() {
        reached += 1;
        for p in w.walked_parents(node)? {
            if w.state[p as usize] & DISCOVERED == 0 {
                w.state[p as usize] |= DISCOVERED;
                todo.push(p);
            }
        }
    }
    let mut skipped = 0_u64;
    for id in hidden {
        let node = match graph.lookup(id) {
            Some(Position(pos)) => Some(pos),
            None => w.loose_nodes.get(id).copied(),
        };
        if node.is_some_and(|n| w.state[n as usize] & DISCOVERED != 0) {
            skipped += 1;
        }
    }
    Ok(reached - skipped)
}

struct Walk<'a, S> {
    repo: &'a gix::Repository,
    graph: Option<&'a Graph>,
    /// A shallow clone's edge: commits whose parents were never fetched.
    boundary: &'a HashSet<ObjectId, S>,
    first_parent: bool,
    /// Indexed by node: commit-graph positions first, then the loose commits in the order met.
    state: Vec<u8>,
    /// Children discovered and not yet emitted.
    pending: Vec<u32>,
    loose: Vec<Loose>,
    loose_nodes: HashMap<ObjectId, u32>,
    /// Discovered and not yet explored, highest generation first.
    frontier: BinaryHeap<(u32, u32)>,
    /// Ready to emit, as far as was known when each was pushed: by commit time when
    /// `by_date`, then by when it was made ready, the last first.
    ready: BinaryHeap<(i64, u64, u32)>,
    /// How many have been made ready, which orders the ones that share a time.
    made_ready: u64,
    by_date: bool,
}

impl<'a, S: std::hash::BuildHasher> Walk<'a, S> {
    fn new(
        repo: &'a gix::Repository,
        graph: Option<&'a Graph>,
        boundary: &'a HashSet<ObjectId, S>,
        first_parent: bool,
    ) -> Self {
        let n = graph.map_or(0, Graph::num_commits) as usize;
        Self {
            repo,
            graph,
            boundary,
            first_parent,
            state: vec![0; n],
            pending: vec![0; n],
            loose: Vec::new(),
            loose_nodes: HashMap::new(),
            frontier: BinaryHeap::new(),
            ready: BinaryHeap::new(),
            made_ready: 0,
            by_date: false,
        }
    }

    /// Queues `node` to be emitted. In topological order every node has the same time, so the
    /// last one made ready is the first taken: a stack.
    fn make_ready(&mut self, node: u32) {
        let time = if self.by_date { self.time(node) } else { 0 };
        self.made_ready += 1;
        self.ready.push((time, self.made_ready, node));
    }

    fn run(&mut self, visit: &mut Visit<'_>) -> Result<(), CoralError> {
        let mut parents: SmallVec<[ObjectId; 2]> = SmallVec::new();
        while let Some((_, _, node)) = self.ready.pop() {
            if self.state[node as usize] & EMITTED != 0 {
                continue;
            }
            self.settle(self.generation(node))?;
            // A child turned up below it after it was pushed; that child will push it again.
            if self.pending[node as usize] > 0 {
                continue;
            }
            if self.state[node as usize] & EXPLORED == 0 {
                self.explore(node)?;
            }
            self.state[node as usize] |= EMITTED;

            parents.clear();
            self.all_parents(node, &mut parents)?;
            if !visit(self.id(node), &parents, self.time(node)) {
                return Ok(());
            }
            // Made ready in order, so of parents with one time the last is taken first: a
            // merge shows the line it brought in before the line it was made on.
            for p in self.walked_parents(node)? {
                self.pending[p as usize] -= 1;
                if self.pending[p as usize] == 0 {
                    self.make_ready(p);
                }
            }
        }
        Ok(())
    }

    /// Explores everything above `generation`, which makes the child count of every commit at
    /// that generation final.
    fn settle(&mut self, generation: u32) -> Result<(), CoralError> {
        while let Some(&(top, node)) = self.frontier.peek() {
            if top <= generation && top != ABOVE_GRAPH {
                break;
            }
            self.frontier.pop();
            if self.state[node as usize] & EXPLORED == 0 {
                self.explore(node)?;
            }
        }
        Ok(())
    }

    /// Counts `node` as a child of each parent it walks to, discovering the ones not yet met.
    fn explore(&mut self, node: u32) -> Result<(), CoralError> {
        self.state[node as usize] |= EXPLORED;
        for p in self.walked_parents(node)? {
            self.pending[p as usize] += 1;
            self.discover(p);
        }
        Ok(())
    }

    fn discover(&mut self, node: u32) {
        if self.state[node as usize] & DISCOVERED == 0 {
            self.state[node as usize] |= DISCOVERED;
            self.frontier.push((self.generation(node), node));
        }
    }

    fn node_of(&mut self, id: ObjectId) -> Result<u32, CoralError> {
        if let Some(Position(pos)) = self.graph.and_then(|g| g.lookup(id)) {
            return Ok(pos);
        }
        if let Some(node) = self.loose_nodes.get(&id) {
            return Ok(*node);
        }
        let commit = self.repo.find_commit(id).map_err(walk_err)?;
        let time = commit.time().map_err(walk_err)?.seconds;
        let parents = if self.boundary.contains(&id) {
            SmallVec::new()
        } else {
            commit.parent_ids().map(gix::Id::detach).collect()
        };
        let node = u32::try_from(self.state.len()).map_err(walk_err)?;
        self.loose.push(Loose { id, parents, time });
        self.loose_nodes.insert(id, node);
        self.state.push(0);
        self.pending.push(0);
        Ok(node)
    }

    /// How many nodes the commit-graph holds; the loose ones are numbered after them.
    fn filed(&self) -> u32 {
        self.graph.map_or(0, Graph::num_commits)
    }

    /// The commit-graph holding `node`, when it is one of its commits.
    fn filed_in(&self, node: u32) -> Option<&'a Graph> {
        self.graph.filter(|g| node < g.num_commits())
    }

    fn generation(&self, node: u32) -> u32 {
        self.filed_in(node)
            .map_or(ABOVE_GRAPH, |g| g.commit_at(Position(node)).generation())
    }

    fn time(&self, node: u32) -> i64 {
        match self.filed_in(node) {
            Some(g) => {
                let seconds = g.commit_at(Position(node)).committer_timestamp();
                i64::try_from(seconds).unwrap_or(i64::MAX)
            }
            None => self.loose_of(node).time,
        }
    }

    fn id(&self, node: u32) -> ObjectId {
        match self.filed_in(node) {
            Some(g) => g.id_at(Position(node)).to_owned(),
            None => self.loose_of(node).id,
        }
    }

    /// The parents the walk goes on to: all of them, or the first alone.
    fn walked_parents(&mut self, node: u32) -> Result<SmallVec<[u32; 2]>, CoralError> {
        let mut out = SmallVec::new();
        if let Some(g) = self.filed_in(node) {
            for parent in g.commit_at(Position(node)).iter_parents() {
                out.push(parent.map_err(walk_err)?.0);
                if self.first_parent {
                    break;
                }
            }
            return Ok(out);
        }
        let ids = self.loose_of(node).parents.clone();
        for id in ids
            .iter()
            .take(if self.first_parent { 1 } else { ids.len() })
        {
            out.push(self.node_of(*id)?);
        }
        Ok(out)
    }

    fn all_parents(&self, node: u32, out: &mut SmallVec<[ObjectId; 2]>) -> Result<(), CoralError> {
        let Some(g) = self.filed_in(node) else {
            out.extend_from_slice(&self.loose_of(node).parents);
            return Ok(());
        };
        for parent in g.commit_at(Position(node)).iter_parents() {
            out.push(g.id_at(parent.map_err(walk_err)?).to_owned());
        }
        Ok(())
    }

    fn loose_of(&self, node: u32) -> &Loose {
        &self.loose[(node - self.filed()) as usize]
    }
}

fn walk_err(e: impl std::fmt::Display) -> CoralError {
    CoralError::Protocol {
        label: "topo-walk",
        detail: e.to_string(),
    }
}

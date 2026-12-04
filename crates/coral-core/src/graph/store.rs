use std::collections::HashMap;

use gix::ObjectId;

use super::lanes::{LaneAssigner, NO_LANE};
use super::stream::{CommitNode, CommitStream, StreamOpts, Trunk, WalkControl};
use crate::error::CoralError;

/// A parent that is not in the loaded set: a boundary of the walk, or a shallow graft.
pub const NO_ROW: u32 = u32::MAX;

/// Per-row bit flags.
pub mod flags {
    pub const MERGE: u8 = 1 << 0;
    pub const ROOT: u8 = 1 << 1;
    /// At least one parent lies outside the loaded rows.
    pub const BOUNDARY: u8 = 1 << 2;
    /// Placed by a commit-time walk, so its position is provisional until the full walk
    /// replaces it.
    pub const PROVISIONAL: u8 = 1 << 3;
}

/// The commit graph as a struct of arrays.
///
/// Nothing here is per-row heap-allocated. The naive shape — a `Vec` of structs holding
/// `String` summaries and a `Vec` of parent ids — costs roughly 400 MB on the kernel before
/// allocator overhead, against a 600 MB budget for the whole application.
///
/// Parents are stored CSR rather than as a `SmallVec` per row: `SmallVec<[u32; 2]>` is 24
/// bytes on x86-64, so 1.48M of them would cost 35 MB and scatter across the heap, where the
/// CSR pair costs 12 MB and scans linearly.
pub struct RowStore {
    /// Object ids packed end to end; `hash_len` bytes each, so SHA-256 repositories work
    /// without a second code path.
    oids: Vec<u8>,
    hash_len: usize,
    lane: Vec<u16>,
    open: Vec<u32>,
    join: Vec<u32>,
    flags: Vec<u8>,
    time: Vec<i64>,
    /// CSR offsets into `parent_row`; length is `len + 1`.
    parent_start: Vec<u32>,
    parent_row: Vec<u32>,
    parent_lane: Vec<u16>,
    /// Row numbers ordered by object id, so a lookup is a binary search rather than a hash
    /// map. A `HashMap<ObjectId, u32>` would cost about 60 MB here; this costs 6 MB.
    by_oid: Vec<u32>,
    max_lane: u16,
    total: u32,
}

impl RowStore {
    #[must_use]
    pub fn len(&self) -> u32 {
        u32::try_from(self.lane.len()).unwrap_or(u32::MAX)
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.lane.is_empty()
    }

    /// The rows the walk this store starts has: its own length, or more for the start of a
    /// walk that was stopped early and counted.
    #[must_use]
    pub const fn total(&self) -> u32 {
        self.total
    }

    /// Drops every row from `rows` on. A parent among them becomes one outside the loaded
    /// rows, as it would have been had the walk stopped there, but every lane stays where it
    /// was laid out knowing where that parent is.
    fn keep_first(&mut self, rows: u32) {
        if rows >= self.len() {
            return;
        }
        let n = rows as usize;
        let edges = self.parent_start[n] as usize;
        self.oids.truncate(n * self.hash_len);
        self.lane.truncate(n);
        self.open.truncate(n);
        self.join.truncate(n);
        self.flags.truncate(n);
        self.time.truncate(n);
        self.parent_start.truncate(n + 1);
        self.parent_row.truncate(edges);
        self.parent_lane.truncate(edges);
        for row in 0..n {
            let (start, end) = (
                self.parent_start[row] as usize,
                self.parent_start[row + 1] as usize,
            );
            for parent in &mut self.parent_row[start..end] {
                if *parent != NO_ROW && *parent >= rows {
                    *parent = NO_ROW;
                    self.flags[row] |= flags::BOUNDARY;
                }
            }
        }
        self.by_oid.retain(|&row| row < rows);
        self.max_lane = self
            .lane
            .iter()
            .chain(&self.parent_lane)
            .copied()
            .filter(|&lane| lane != NO_LANE)
            .max()
            .unwrap_or(0);
        self.total = rows;
    }

    /// Records how many rows the full walk has, for a store that holds only its start.
    pub fn claim_total(&mut self, total: u32) {
        self.total = total.max(self.len());
    }

    #[must_use]
    pub const fn max_lane(&self) -> u16 {
        self.max_lane
    }

    /// The commit drawn on `row`.
    #[must_use]
    pub fn oid(&self, row: u32) -> Option<ObjectId> {
        let start = (row as usize).checked_mul(self.hash_len)?;
        let bytes = self.oids.get(start..start + self.hash_len)?;
        ObjectId::from_bytes_or_panic(bytes).into()
    }

    #[must_use]
    pub fn lane(&self, row: u32) -> Option<u16> {
        self.lane.get(row as usize).copied()
    }

    /// Lanes with an edge entering `row` from above, as a bitmask over lanes 0..32.
    #[must_use]
    pub fn open(&self, row: u32) -> u32 {
        self.open.get(row as usize).copied().unwrap_or_default()
    }

    /// Lanes whose line ends on `row` by turning into its node, as a bitmask over lanes 0..32.
    #[must_use]
    pub fn joins(&self, row: u32) -> u32 {
        self.join.get(row as usize).copied().unwrap_or_default()
    }

    #[must_use]
    pub fn time(&self, row: u32) -> Option<i64> {
        self.time.get(row as usize).copied()
    }

    #[must_use]
    pub fn flags(&self, row: u32) -> u8 {
        self.flags.get(row as usize).copied().unwrap_or(0)
    }

    /// Rows of this commit's parents. [`NO_ROW`] marks a parent outside the loaded set.
    #[must_use]
    pub fn parents(&self, row: u32) -> &[u32] {
        self.slice(&self.parent_row, row)
    }

    /// The lane each parent is drawn in, positionally matching [`RowStore::parents`].
    #[must_use]
    pub fn parent_lanes(&self, row: u32) -> &[u16] {
        self.slice(&self.parent_lane, row)
    }

    fn slice<'a, T>(&'a self, flat: &'a [T], row: u32) -> &'a [T] {
        let (Some(&s), Some(&e)) = (
            self.parent_start.get(row as usize),
            self.parent_start.get(row as usize + 1),
        ) else {
            return &[];
        };
        flat.get(s as usize..e as usize).unwrap_or(&[])
    }

    /// The row a commit is drawn on, or `None` if it is not loaded.
    #[must_use]
    pub fn row_of(&self, id: &ObjectId) -> Option<u32> {
        let target = id.as_bytes();
        self.by_oid
            .binary_search_by(|probe| self.oid_bytes(*probe).cmp(target))
            .ok()
            .map(|i| self.by_oid[i])
    }

    fn oid_bytes(&self, row: u32) -> &[u8] {
        let start = row as usize * self.hash_len;
        self.oids.get(start..start + self.hash_len).unwrap_or(&[])
    }

    /// Bytes held by the store itself, which the kernel budget is asserted against.
    #[must_use]
    pub fn bytes_resident(&self) -> usize {
        self.oids.capacity()
            + self.lane.capacity() * 2
            + self.open.capacity() * 4
            + self.join.capacity() * 4
            + self.flags.capacity()
            + self.time.capacity() * 8
            + self.parent_start.capacity() * 4
            + self.parent_row.capacity() * 4
            + self.parent_lane.capacity() * 2
            + self.by_oid.capacity() * 4
    }
}

/// Accumulates rows as a [`CommitStream`] emits them.
///
/// Parent *rows* cannot be known while walking: both final orders put a parent after its
/// child, so the child is written before the parent has a row number. Parent object
/// ids are therefore buffered and resolved in one pass at the end — and lanes are laid out
/// after that, because where a branch's line goes depends on how far below it its fork is.
pub struct RowStoreBuilder {
    oids: Vec<u8>,
    hash_len: usize,
    flags: Vec<u8>,
    time: Vec<i64>,
    parent_start: Vec<u32>,
    parent_oids: Vec<u8>,
    provisional: bool,
    /// The line to keep left; see [`RowStoreBuilder::keep_left`].
    trunk: Option<Trunk>,
    /// Rows that are stashes, in order, which never carry HEAD's line on.
    stashes: Vec<u32>,
}

/// How far down HEAD may be for its line to be kept in lane 0.
///
/// A first screen's walk, so a first screen and the full walk agree: both keep HEAD's line in
/// lane 0, or neither does. A store whose lanes changed when the full walk landed would move
/// every line on screen.
const HEAD_WITHIN: u64 = StreamOpts::FIRST_PAINT_ROWS;

/// How far below a branch the commit it left from may be for the branch to keep its own lane
/// down to it.
///
/// A few screens, which is every branch in the histories measured but the kernel's: Coral's
/// own longest is 37 rows and a busy team's fixture 49. The kernel's subsystem branches fork
/// from a release candidate hundreds or thousands of rows down, and held lines for all of them
/// filled every lane of the column with lines nobody could follow to either end. Further than
/// this, a branch's line runs a few rows on under its oldest commit and stops.
const HOLD_ROWS: u32 = 100;

// A first paint lays out `HOLD_ROWS` past its last row, so it has to see as far as any line.
const _: () = assert!(super::lanes::SIGHT <= HOLD_ROWS as u64);

impl RowStoreBuilder {
    #[must_use]
    pub fn new(provisional: bool) -> Self {
        Self {
            oids: Vec::new(),
            hash_len: 0,
            flags: Vec::new(),
            time: Vec::new(),
            parent_start: vec![0],
            parent_oids: Vec::new(),
            provisional,
            trunk: None,
            stashes: Vec::new(),
        }
    }

    /// Keeps the line the user is on in lane 0: HEAD and its first parents, and its branch's
    /// upstream above it when that is ahead.
    ///
    /// Only when HEAD is among the first [`HEAD_WITHIN`] rows; hidden, or checked out further
    /// down, lanes are given in the order of the walk.
    pub fn keep_left(&mut self, trunk: Option<Trunk>) {
        self.trunk = trunk;
    }

    /// Reserves space for a known row count, avoiding repeated reallocation.
    pub fn reserve(&mut self, rows: usize) {
        self.flags.reserve(rows);
        self.time.reserve(rows);
        self.parent_start.reserve(rows + 1);
    }

    pub fn push(&mut self, node: &CommitNode) {
        if self.hash_len == 0 {
            self.hash_len = node.id.as_bytes().len();
        }
        if node.stash {
            self.stashes
                .push(u32::try_from(self.time.len()).unwrap_or(u32::MAX));
        }
        self.oids.extend_from_slice(node.id.as_bytes());
        self.time.push(node.commit_time);

        let mut f = 0_u8;
        if node.parents.len() > 1 {
            f |= flags::MERGE;
        }
        if node.parents.is_empty() {
            f |= flags::ROOT;
        }
        if self.provisional {
            f |= flags::PROVISIONAL;
        }
        self.flags.push(f);

        for p in &node.parents {
            self.parent_oids.extend_from_slice(p.as_bytes());
        }
        let edges = self.parent_start.last().copied().unwrap_or(0)
            + u32::try_from(node.parents.len()).unwrap_or(0);
        self.parent_start.push(edges);
    }

    /// Resolves parent ids to rows, builds the lookup index, and lays out the lanes.
    #[must_use]
    pub fn finish(self) -> RowStore {
        let hash_len = if self.hash_len == 0 {
            20
        } else {
            self.hash_len
        };
        let rows = self.time.len();

        let mut by_oid: Vec<u32> = (0..u32::try_from(rows).unwrap_or(u32::MAX)).collect();
        by_oid.sort_unstable_by(|a, b| {
            let (a, b) = (*a as usize * hash_len, *b as usize * hash_len);
            self.oids[a..a + hash_len].cmp(&self.oids[b..b + hash_len])
        });

        let lookup = |needle: &[u8]| -> u32 {
            by_oid
                .binary_search_by(|probe| {
                    let s = *probe as usize * hash_len;
                    self.oids[s..s + hash_len].cmp(needle)
                })
                .map_or(NO_ROW, |i| by_oid[i])
        };

        let mut parent_row = vec![NO_ROW; self.parent_oids.len() / hash_len];
        let mut flags = self.flags;
        let mut first_edge_to: HashMap<&[u8], u32> = HashMap::new();
        let mut missing = HashMap::new();
        // Walk rows rather than edges, so the owning row of each edge is known outright.
        for (row, window) in self.parent_start.windows(2).enumerate() {
            let (start, end) = (window[0] as usize, window[1] as usize);
            for (k, slot) in parent_row[start..end].iter_mut().enumerate() {
                let at = (start + k) * hash_len;
                let parent = &self.parent_oids[at..at + hash_len];
                *slot = lookup(parent);
                if *slot == NO_ROW {
                    flags[row] |= flags::BOUNDARY;
                    let edge = u32::try_from(start + k).unwrap_or(u32::MAX);
                    missing.insert(edge, *first_edge_to.entry(parent).or_insert(edge));
                }
            }
        }

        let graph = Edges {
            start: &self.parent_start,
            row: &parent_row,
            missing: &missing,
            stashes: &self.stashes,
        };
        let top = self.trunk.and_then(|trunk| {
            let row = |id: Option<ObjectId>| id.map(|id| lookup(id.as_bytes()));
            graph.trunk_top(
                lookup(trunk.head.as_bytes()),
                [row(trunk.upstream), row(trunk.left_from)],
            )
        });
        let lanes = graph.lay_out(top);

        RowStore {
            oids: self.oids,
            hash_len,
            lane: lanes.lane,
            open: lanes.open,
            join: lanes.join,
            flags,
            time: self.time,
            parent_start: self.parent_start,
            parent_row,
            parent_lane: lanes.parent_lane,
            by_oid,
            max_lane: lanes.max_width.saturating_sub(1),
            total: u32::try_from(rows).unwrap_or(u32::MAX),
        }
    }
}

/// Each row's parents as rows, in the store's CSR shape.
struct Edges<'a> {
    start: &'a [u32],
    row: &'a [u32],
    /// Each edge to a parent outside the walk -> the first edge to the same parent, which
    /// stands for that parent in the layout.
    ///
    /// The parent never arrives, but its children still share one line to it, as they would
    /// had the walk reached it. Keyed apart, every edge out of a walk cut short opened a lane
    /// of its own: the kernel's first paint filled the column from row 76 down, then every
    /// line there moved when the full walk landed.
    missing: &'a HashMap<u32, u32>,
    /// Rows that are stashes, in order.
    stashes: &'a [u32],
}

/// What [`Edges::lay_out`] gives every row.
struct Lanes {
    lane: Vec<u16>,
    open: Vec<u32>,
    join: Vec<u32>,
    parent_lane: Vec<u16>,
    max_width: u16,
}

impl Edges<'_> {
    fn parents(&self, row: u32) -> &[u32] {
        let (Some(&s), Some(&e)) = (
            self.start.get(row as usize),
            self.start.get(row as usize + 1),
        ) else {
            return &[];
        };
        self.row.get(s as usize..e as usize).unwrap_or(&[])
    }

    /// The row whose line is kept in lane 0: the first of `above` whose first parents lead
    /// down to HEAD — the upstream a fetch leaves ahead, or the branch a detached HEAD was left
    /// from — and otherwise the newest commit HEAD's line runs straight on into. `None` when
    /// HEAD is not within [`HEAD_WITHIN`] rows.
    fn trunk_top(&self, head: u32, above: [Option<u32>; 2]) -> Option<u32> {
        if head == NO_ROW || u64::from(head) >= HEAD_WITHIN {
            return None;
        }
        let on_the_line = above
            .into_iter()
            .flatten()
            .find(|&tip| tip != NO_ROW && self.leads_to(tip, head));
        Some(on_the_line.unwrap_or_else(|| self.straight_on_from(head)))
    }

    /// The newest commit HEAD's line runs straight on into above `row`: each step is to the
    /// commit above that has it for a first parent, or where branches leave it too, to the one
    /// merge among those, the main line merging a branch back.
    ///
    /// A HEAD left behind the tip by a bisect or an old tag is on the line above it, and
    /// keeping lane 0 for HEAD alone put the commits above in lane 1 turning into it: a fork
    /// drawn where the history has none, and a team's main line of merges drawn as a branch.
    /// A commit merging HEAD's in as a later parent is a branch taking it, not where the line
    /// goes, and a stash, its index parent dropped by the walk, is beside the line. Where the
    /// way on is not plain, the line stops at HEAD and both ways turn into it.
    fn straight_on_from(&self, row: u32) -> u32 {
        const NONE: u32 = u32::MAX;
        const MANY: u32 = u32::MAX - 1;
        let note = |slot: &mut u32, child: u32| {
            *slot = if *slot == NONE { child } else { MANY };
        };
        // Children are above their parents, so only the rows above `row` can be one.
        let mut child = vec![NONE; row as usize + 1];
        let mut merge = vec![NONE; row as usize + 1];
        for above in 0..row {
            if self.stashes.binary_search(&above).is_ok() {
                continue;
            }
            let parents = self.parents(above);
            let Some(&first) = parents.first() else {
                continue;
            };
            if let Some(slot) = child.get_mut(first as usize) {
                note(slot, above);
            }
            if parents.len() > 1
                && let Some(slot) = merge.get_mut(first as usize)
            {
                note(slot, above);
            }
        }
        let mut top = row;
        loop {
            let next = match child[top as usize] {
                MANY => merge[top as usize],
                one => one,
            };
            if next == NONE || next == MANY {
                return top;
            }
            top = next;
        }
    }

    /// Whether `from`'s first parents lead down to `to`.
    fn leads_to(&self, from: u32, to: u32) -> bool {
        let mut at = from;
        // A parent always comes after its child here, so the walk only goes down; the bound
        // is for a commit-time order that put a parent first.
        for _ in 0..self.start.len() {
            if at == to {
                return true;
            }
            match self.parents(at).first() {
                Some(&parent) if parent != NO_ROW && parent > at && parent <= to => at = parent,
                _ => return false,
            }
        }
        false
    }

    fn lay_out(&self, top: Option<u32>) -> Lanes {
        let rows = self.start.len().saturating_sub(1);
        let mut assigner: LaneAssigner<u64> = LaneAssigner::new();
        if let Some(top) = top {
            assigner.keep_left(u64::from(top));
        }
        let mut lanes = Lanes {
            lane: Vec::with_capacity(rows),
            open: Vec::with_capacity(rows),
            join: Vec::with_capacity(rows),
            parent_lane: Vec::with_capacity(self.row.len()),
            max_width: 0,
        };
        let mut keys: Vec<u64> = Vec::new();
        for row in 0..u32::try_from(rows).unwrap_or(u32::MAX) {
            keys.clear();
            let first = self.start[row as usize];
            for (k, &parent) in (first..).zip(self.parents(row)) {
                // Above every row, so a parent outside the walk is never taken for one in it.
                keys.push(if parent == NO_ROW {
                    u64::from(u32::MAX) + 1 + u64::from(self.missing.get(&k).copied().unwrap_or(k))
                } else {
                    u64::from(parent)
                });
            }
            let near = self
                .parents(row)
                .first()
                .is_some_and(|&p| p != NO_ROW && p > row && p - row <= HOLD_ROWS);
            let topo = if near {
                assigner.push(&u64::from(row), &keys)
            } else {
                assigner.push_far(&u64::from(row), &keys)
            };
            lanes.lane.push(topo.lane);
            lanes.open.push(topo.open);
            lanes.join.push(topo.joins);
            lanes.parent_lane.extend_from_slice(&topo.parent_lanes);
        }
        lanes.max_width = assigner.max_width();
        lanes
    }
}

/// Walks `stream` into a [`RowStore`].
///
/// A walk cut short at `max_count` rows walks [`HOLD_ROWS`] more and lays them out too, then
/// keeps the rows asked for: whether a branch keeps its lane down to its fork depends on how
/// far below the fork is, and a row near the cut has its fork just past it. Laid out without
/// them, a first paint differed from the full walk a screen above its last row, where date
/// order puts many forks, and those lines moved when the full walk landed.
///
/// # Errors
/// Propagates walk failures.
pub fn build(stream: &dyn CommitStream, opts: &StreamOpts) -> Result<RowStore, CoralError> {
    let mut builder = RowStoreBuilder::new(!opts.order.is_final());
    builder.keep_left(stream.trunk());
    let further = StreamOpts {
        max_count: opts
            .max_count
            .map(|n| n.saturating_add(u64::from(HOLD_ROWS))),
        ..opts.clone()
    };
    if let Some(n) = further.max_count {
        builder.reserve(usize::try_from(n).unwrap_or(0));
    }
    stream.walk(&further, &mut |node| {
        builder.push(&node);
        WalkControl::Continue
    })?;
    let mut store = builder.finish();
    if let Some(n) = opts.max_count {
        store.keep_first(u32::try_from(n).unwrap_or(u32::MAX));
    }
    Ok(store)
}

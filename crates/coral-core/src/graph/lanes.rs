use smallvec::SmallVec;

/// No lane assigned. A parent's edge is not drawn when its lane is this.
pub const NO_LANE: u16 = u16::MAX;

/// How many lanes the graph may be wide.
///
/// Not a tuning knob: [`RowTopology::open`] is a 32-bit mask, so a lane past 31 has no vertical
/// run and cannot be drawn as one, and a column wide enough for even this many is already most
/// of a pane. Left uncapped the assigner handed out lane 89 in the kernel's stable-tree
/// merges, where ninety branches are open at once — every node there was drawn off the side of
/// the column and the graph looked empty.
pub const MAX_LANES: u16 = 32;

/// How many rows a lane may be held open for a parent that has not arrived, counted from the
/// last commit that sent its edge down it.
///
/// A merge's second parent can be twenty thousand rows below it in the kernel, and a lane held
/// that long is a line nobody ever sees both ends of — but it costs a whole column for its
/// entire span. Sixty-odd of them are outstanding at once down there, which is more than the
/// column can show, so they crowded every commit into the lane of last resort. Held for eight
/// screenfuls and then given back, the graph stays about as wide as the branches actually in
/// view, which is what makes it readable at all.
const LINE_LIMIT: u64 = 500;

/// How many rows a branch's line runs on under its oldest commit when the commit it left from
/// is too far below to hold a line to; see [`LaneAssigner::push_far`].
///
/// Long enough to read as the branch carrying on down, short enough to cost no width: on the
/// kernel, where such branches are a third of all branches, the graph is no wider with these
/// than with none.
const FAR_TAIL: u64 = 8;

/// How many lines the column holds before any is given up for its length.
///
/// A line past [`LINE_LIMIT`], or a far branch's past its [`FAR_TAIL`], is due to be given up,
/// but stops only while more lines than this are open, the most overdue first. In date order a
/// branch worked on now and then runs thousands of rows between its commits, past everything
/// else committed in between, and `GitKraken` draws that line to its commit; with a few
/// branches on screen there is room to. Where a hundred are open at once, as in the kernel's,
/// the limits keep the column to the branches in view.
const ROOM: usize = 8;

/// How near its commit a line must be to count as almost there: never given up for its length
/// in a crowd, and the last a full column takes back.
///
/// Held for thousands of rows through a quiet stretch, a line was given up as the most overdue
/// where a crowd began, eighty rows short of its commit; on rpi-linux a branch's line ended in
/// nothing just above the commit it was drawn for. No further than the rows a first paint lays
/// out past its last, so a first paint and the full walk judge every line alike.
pub(crate) const SIGHT: u64 = 100;

/// A key that can say which row its commit will be drawn on, when that is known.
///
/// The row store's keys are rows, and a test's are indices into a list of rows, so all can.
pub trait Placed {
    /// The row, or `None` for a commit the walk does not reach.
    fn row(&self) -> Option<u64>;
}

impl Placed for usize {
    fn row(&self) -> Option<u64> {
        u64::try_from(*self).ok()
    }
}

impl Placed for u32 {
    fn row(&self) -> Option<u64> {
        Some(u64::from(*self))
    }
}

/// Rows are 32-bit; the row store keys a commit outside the walk above every row.
impl Placed for u64 {
    fn row(&self) -> Option<u64> {
        u32::try_from(*self).ok().map(u64::from)
    }
}

/// The lane a commit is drawn in when every other one is taken.
///
/// Never carries a reservation, and that is the whole point of setting it aside: a run in a
/// lane ends at the row drawn in that lane, so a lane holding both a reservation and an
/// unrelated node would cut the reservation's line short.
const SPILL: u16 = MAX_LANES - 1;

/// Where a row sits and where its edges go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowTopology {
    /// The lane the commit's node is drawn in.
    pub lane: u16,
    /// The lane each parent's line runs down from this row, in parent order.
    ///
    /// The first parent's is always the row's own lane, outside the lane of last resort: a
    /// branch runs straight down to the commit it left from, or a few rows towards it when
    /// that is far below. A later parent's may be another
    /// lane, reached across this row — a merge's corner is on the merge.
    pub parent_lanes: SmallVec<[u16; 2]>,
    /// Lanes occupied after this row, i.e. the graph's width here.
    pub width: u16,
    /// Bit `n` set when lane `n` has an edge entering this row from above.
    ///
    /// A renderer that only ever sees a window of rows cannot derive this: an edge spanning a
    /// million rows is owned by a child far off the top of the screen, and without this mask
    /// the lane simply is not drawn for the whole span between its endpoints. Lanes past 31
    /// are omitted; the graph column cannot show them.
    pub open: u32,
    /// Bit `n` set when lane `n`'s line ends on this row by turning into its node.
    ///
    /// A branch's line, held in its own lane down to the commit it left from: the corner is
    /// on that commit's row, as `GitKraken` draws it, so the branch is seen to start from it.
    /// Always to the right of [`Self::lane`], because a commit takes the leftmost of the lanes
    /// waiting for it, so every branch turns in from the same side.
    pub joins: u32,
}

/// Assigns commits to vertical lanes as the walk emits them.
///
/// The invariant that makes the wire format work: a lane carries one line at a time, and a
/// line is cleared only when the commit it leads to is emitted or when it is given up, which
/// the open mask records by closing the lane. So a lane reserved for parent `P` at row `c` is
/// continuously occupied from `c` until `P`'s own row or the row it is given up on, and on
/// `P`'s row it ends — in `P`'s node when `P` is drawn in it, or turning into `P`'s node when it is one of
/// [`RowTopology::joins`]. That is why no list of where runs end has to be sent beyond the
/// join mask.
///
/// Two shapes of edge, the two `GitKraken` draws. A merge's later parent is reached across the
/// merge's own row and then straight down the parent's lane. A first parent drawn elsewhere is
/// reached straight down the child's lane and then across the parent's row. Several lines may
/// wait for one commit — a branch and the line it left, or every branch off one release — and
/// the commit is drawn in the leftmost of them, so the trunk keeps its lane and every branch
/// joins it from the right.
///
/// Requires that children are emitted before their parents, which both final orders,
/// [`super::Order::Date`] and [`super::Order::Topological`], guarantee.
/// Keyed by whatever identifies a commit to the caller: an object id in the engine, a plain
/// index in the tests. A parent's row number is not known when its child is emitted, so the
/// key cannot be the row.
pub struct LaneAssigner<K> {
    /// Lane -> the commit its line leads to and the last row it is held open to, or `None`
    /// when free.
    lanes: Vec<Option<(K, u64)>>,
    /// Rows placed so far, which is what a line's last row is measured in.
    clock: u64,
    /// The earliest row at which any line could be due to be given up.
    ///
    /// Without it every row scans every lane for one that has expired, which is thirty-one
    /// checks a row and forty-six million over the kernel. This is the row that scan would
    /// first find something at, so until then there is nothing to look for.
    next_sweep: u64,
    /// Commit -> every lane whose line leads to it. Bounded by the graph's width, not its
    /// length: an entry lives only from the child that claims a lane until the parent that
    /// consumes it.
    reserved: std::collections::HashMap<K, SmallVec<[u16; 2]>>,
    /// Lanes freed on the current row; never reused until the next one, so a lane does not
    /// appear to teleport across a single row.
    ///
    /// A lane that joined this row's node is not among them: a merge here may carry its own
    /// edge on down that lane, which draws as the one line touching the node on its way past —
    /// `GitKraken`'s shape for a branch merged a second time, and a lane narrower.
    freed_this_row: SmallVec<[u16; 4]>,
    /// Lanes taken back on the current row and handed straight on, as a mask: their old line
    /// is closed in this row's `open` so that it stops above the row instead of running on into
    /// whatever the lane carries next.
    evicted_this_row: u32,
    /// Lanes this row has drawn a line down, opened or joined, as a mask: never taken back for
    /// another of its parents, whose line would then be drawn down the same lane as the
    /// first's.
    ///
    /// A tail is the line due soonest, so it is the first a full column would take, and in the
    /// kernel a merge's first parent was given a tail and its second parent the same lane. A
    /// joined line is the newest, so it is the last, but the kernel's 66-parent octopus came to
    /// a full column, joined seven lines and opened the rest, and its last seven parents were
    /// handed the lanes of the seven it had joined.
    used_this_row: u32,
    /// The lane the row above ended in when it was a root: no new line starts in it on this
    /// row.
    ///
    /// A tip taking it stacked straight under the root, in the one lane colour with only the
    /// gap between rows between them, and an orphan `gh-pages` above an unrelated branch read as
    /// one branch of both.
    root_above: Option<u16>,
    /// The commit lane 0 is kept for until it is placed; see [`Self::keep_left`].
    trunk: Option<K>,
    max_width: u16,
}

impl<K: Eq + std::hash::Hash + Clone + Placed> Default for LaneAssigner<K> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K: Eq + std::hash::Hash + Clone + Placed> LaneAssigner<K> {
    #[must_use]
    pub fn new() -> Self {
        Self {
            lanes: Vec::new(),
            clock: 0,
            next_sweep: u64::MAX,
            reserved: std::collections::HashMap::new(),
            freed_this_row: SmallVec::new(),
            evicted_this_row: 0,
            used_this_row: 0,
            root_above: None,
            trunk: None,
            max_width: 0,
        }
    }

    /// Keeps lane 0 for `key`: no other commit is placed there before it, and it is placed
    /// there whatever lines are waiting for it, which then turn into it from the right.
    ///
    /// For the line the user is on. Left to the order of the walk, lane 0 goes to whichever
    /// tip is newest, and an unmerged branch forked from far down holds it all the way to its
    /// fork, with the checked-out branch beside it for the whole of that span.
    pub fn keep_left(&mut self, key: K) {
        self.trunk = Some(key);
    }

    /// Widest the graph has been so far.
    #[must_use]
    pub const fn max_width(&self) -> u16 {
        self.max_width
    }

    /// Places one commit and reserves lanes for its parents.
    ///
    /// `index` identifies this commit and `parents` are the indices its parents will be given.
    /// Indices rather than object ids keep the assigner independent of the hash length.
    pub fn push(&mut self, key: &K, parents: &[K]) -> RowTopology {
        self.lay(key, parents, true)
    }

    /// As [`Self::push`], for a commit whose first parent is too far below for a line to be
    /// held down to it: when that parent already has a line, this commit's own line runs on
    /// [`FAR_TAIL`] rows and stops.
    ///
    /// No screen shows both ends of such a line, and on a history like the kernel's, where
    /// every subsystem branch forks from a release candidate thousands of rows down, holding
    /// them all fills the column with lines that end nowhere in sight. Joining the line
    /// already running to the fork, across this commit's own row, cost no width either, but
    /// it was the old sideways hook: a corner turning left or right on the branch's oldest
    /// commit, where the right-hand ones looked like merges.
    pub fn push_far(&mut self, key: &K, parents: &[K]) -> RowTopology {
        self.lay(key, parents, false)
    }

    fn lay(&mut self, key: &K, parents: &[K], hold: bool) -> RowTopology {
        self.freed_this_row.clear();
        self.evicted_this_row = 0;
        self.used_this_row = 0;
        self.clock += 1;
        self.retire_stale();
        let open = self.open_mask();

        let (lane, joins) = self.place(key);
        let mut parent_lanes = SmallVec::new();
        for (i, p) in parents.iter().enumerate() {
            let first = i == 0 && lane != SPILL;
            let waiting = self
                .reserved
                .get(p)
                .filter(|lanes| !lanes.is_empty())
                .map(|lanes| nearest(lanes, lane));
            // A first parent runs straight down this lane. When it already has a line, this is
            // a branch leaving it, or one side of a criss-cross: held down to the parent's own
            // row, where it turns in, or only a few rows when that is too far.
            let life = if first && waiting.is_some() && !hold {
                FAR_TAIL
            } else {
                LINE_LIMIT
            };
            let pl = match waiting {
                _ if first => Some(lane),
                // A merge into a line already running there: across this row and down it.
                Some(running) => {
                    self.renew(running);
                    parent_lanes.push(running);
                    continue;
                }
                // To the right of this commit, so the line bends one way. A free lane to the
                // left is closer, but taking it draws a branch that leaves leftwards and
                // comes back, and a screen of those reads as a knot rather than as a trunk
                // with branches off it.
                None => self.alloc_after(lane),
            };
            // Nowhere to put it. The edge is dropped and the parent becomes a tip when its own
            // row comes: a missing line in a region already too wide to draw is a smaller lie
            // than a line running to the wrong commit.
            let Some(pl) = pl else {
                parent_lanes.push(NO_LANE);
                continue;
            };
            self.claim(pl, p, life);
            parent_lanes.push(pl);
        }
        self.trim();
        self.root_above = parents.is_empty().then_some(lane);

        // The row is drawn in `lane` even when that lane dies here — a root — and its joins
        // reach across it, so width must cover both, not just the lanes still live after the
        // trim.
        let live = u16::try_from(self.lanes.len()).unwrap_or(u16::MAX);
        let joined = u16::try_from(32 - joins.leading_zeros()).unwrap_or(0);
        let width = live.max(lane.saturating_add(1)).max(joined);
        self.max_width = self.max_width.max(width);
        RowTopology {
            lane,
            parent_lanes,
            width,
            open: open & !self.evicted_this_row,
            joins,
        }
    }

    /// The lane `key` is drawn in, and the lanes whose lines turn into it there.
    ///
    /// The leftmost of the lines waiting for it, so the others all join from its right; a
    /// tip, with nothing waiting, takes the leftmost free lane. Every waiting lane is cleared.
    fn place(&mut self, key: &K) -> (u16, u32) {
        let waiting = self.reserved.remove(key).unwrap_or_default();
        let kept = self.trunk.as_ref() == Some(key);
        if kept {
            self.trunk = None;
            if self.lanes.is_empty() {
                self.lanes.push(None);
            }
        }
        let Some(lane) = (if kept {
            Some(0)
        } else {
            waiting.iter().min().copied()
        }) else {
            // Under a root, anywhere but its lane; in it only when the column has no other.
            let lane = self
                .root_above
                .and_then(|root| self.alloc_skipping(root))
                .or_else(|| self.alloc());
            return (lane.unwrap_or(SPILL), 0);
        };
        let mut joins = 0_u32;
        for &w in &waiting {
            if let Some(slot) = self.lanes.get_mut(w as usize) {
                *slot = None;
            }
            if w != lane && w < 32 {
                joins |= 1 << w;
            }
        }
        (lane, joins)
    }

    /// Starts the line in `lane` that leads to `key`, held open for `life` rows below this one
    /// unless a commit joins it or `key` comes first.
    fn claim(&mut self, lane: u16, key: &K, life: u64) {
        let until = self.clock.saturating_add(life);
        if let Some(slot) = self.lanes.get_mut(lane as usize) {
            *slot = Some((key.clone(), until));
        }
        self.next_sweep = self.next_sweep.min(until.saturating_add(1));
        self.reserved.entry(key.clone()).or_default().push(lane);
        if lane < 32 {
            self.used_this_row |= 1 << lane;
        }
    }

    /// Counts the line in `lane` as drawn from this row, which a commit has just sent its edge
    /// down.
    ///
    /// Its age is what decides when it is given up, and a line joined here has an end on this
    /// screen however long ago it was first drawn. Aged from its first row instead, a merge
    /// in the kernel joined a line that was given up on the very next row: the merge's edge
    /// went out to its lane and stopped, with its parent drawn as a tip right under it.
    fn renew(&mut self, lane: u16) {
        if let Some(Some((_, until))) = self.lanes.get_mut(lane as usize) {
            *until = self.clock.saturating_add(LINE_LIMIT);
        }
        if lane < 32 {
            self.used_this_row |= 1 << lane;
        }
    }

    /// Ends the line in `lane` that led to `key` without its commit having come.
    fn release(&mut self, key: &K, lane: u16) {
        if let Some(lanes) = self.reserved.get_mut(key) {
            lanes.retain(|l| *l != lane);
            if lanes.is_empty() {
                self.reserved.remove(key);
            }
        }
    }

    /// Lanes holding a live reservation, as a bitmask over lanes 0..32.
    fn open_mask(&self) -> u32 {
        let mut mask = 0_u32;
        for (i, slot) in self.lanes.iter().take(32).enumerate() {
            if slot.is_some() {
                mask |= 1 << i;
            }
        }
        mask
    }

    /// Leftmost free lane, skipping any freed on this row, the spill lane, and lane 0 while it
    /// is kept for the trunk.
    ///
    /// When every lane is taken, the one claimed longest ago is taken back. `None` only when
    /// even that is impossible, which is a row that has just claimed every lane itself.
    fn alloc(&mut self) -> Option<u16> {
        self.alloc_from(0, true)
    }

    /// As [`Self::alloc`], passing over `skip` and taking nothing back: `None` when `skip` was
    /// the only lane free.
    fn alloc_skipping(&mut self, skip: u16) -> Option<u16> {
        self.freed_this_row.push(skip);
        let lane = self.alloc_from(0, false);
        self.freed_this_row.retain(|l| *l != skip);
        lane
    }

    /// Leftmost free lane to the right of `lane`, falling back to anywhere.
    ///
    /// Preferred for a parent so that branch lines only ever bend one way. When the right is
    /// full the left is still better than nothing: a line bending the wrong way beats a
    /// commit with no lane at all.
    fn alloc_after(&mut self, lane: u16) -> Option<u16> {
        self.alloc_from(lane.saturating_add(1), false)
            .or_else(|| self.alloc_from(0, true))
    }

    /// Only the leftward pass may take a lane back; the rightward one gives way instead, so a
    /// preference does not cost somebody else their line.
    fn alloc_from(&mut self, first: u16, may_evict: bool) -> Option<u16> {
        let first = if self.trunk.is_some() {
            first.max(1)
        } else {
            first
        };
        for (i, slot) in self.lanes.iter().enumerate().skip(first as usize) {
            let lane = u16::try_from(i).unwrap_or(u16::MAX);
            if lane >= SPILL {
                break;
            }
            if slot.is_none() && !self.freed_this_row.contains(&lane) {
                return Some(lane);
            }
        }
        while u16::try_from(self.lanes.len()).unwrap_or(u16::MAX) < SPILL {
            self.lanes.push(None);
            let lane = u16::try_from(self.lanes.len() - 1).ok()?;
            // A lane trimmed off the end on this row is still one freed on it.
            if lane >= first && !self.freed_this_row.contains(&lane) {
                return Some(lane);
            }
        }
        if may_evict { self.evict() } else { None }
    }

    /// Gives back lanes held past their line's last row while more than [`ROOM`] are open,
    /// the most overdue first, but none within [`SIGHT`] of its commit.
    ///
    /// The lane is closed in this row's `open` mask and not handed out again until the next
    /// row, so the line stops with a gap under it rather than appearing to run on into
    /// whatever is drawn there next.
    fn retire_stale(&mut self) {
        if self.clock < self.next_sweep {
            return;
        }
        let mut soonest = u64::MAX;
        let mut live = 0_usize;
        let mut due: SmallVec<[(u64, usize); 8]> = SmallVec::new();
        for (i, slot) in self.lanes.iter().enumerate() {
            let Some((_, until)) = slot else { continue };
            live += 1;
            if *until >= self.clock {
                soonest = soonest.min(*until);
            } else if !self.almost_there(i) {
                due.push((*until, i));
            }
        }
        due.sort_unstable();
        let excess = live.saturating_sub(ROOM);
        for &(_, i) in due.iter().take(excess) {
            let key = self.lanes[i].take().map(|(key, _)| key);
            if let (Some(key), Ok(lane)) = (key, u16::try_from(i)) {
                self.release(&key, lane);
                self.freed_this_row.push(lane);
            }
        }
        // A line kept past its last row for want of a crowd is due again on every row.
        self.next_sweep = if due.len() > excess {
            self.clock.saturating_add(1)
        } else {
            soonest.saturating_add(1)
        };
        self.trim();
    }

    /// Takes back the lane whose line is due to be given up soonest: a tail before a line to
    /// a commit, and of those the one longest without a commit joining it.
    ///
    /// The kernel keeps more branches open at once than a column can show: the frontier is
    /// sixty-odd lanes deep in its history, so with thirty-one every lane was reserved for a
    /// merge parent tens of thousands of rows below and every commit after row 555 was drawn
    /// in the spill lane — one column of nodes beside thirty lines belonging to nothing on
    /// screen. Recycling the oldest reservation keeps the graph the width it can draw. What is
    /// lost is the line from a merge to a parent so far below that no screen shows both: the
    /// `open` mask closes it at this row, so it stops rather than joining the wrong commit.
    /// Closing it takes [`Self::evicted_this_row`]: the mask was read before the lane was
    /// taken, and the lane is handed straight to this row.
    ///
    /// A line within [`SIGHT`] of its commit is taken only when every other is.
    fn evict(&mut self) -> Option<u16> {
        let oldest = self
            .lanes
            .iter()
            .enumerate()
            .take(SPILL as usize)
            .filter_map(|(i, slot)| slot.as_ref().map(|(key, until)| (i, key, *until)))
            .filter(|(i, _, _)| {
                u16::try_from(*i).is_ok_and(|l| {
                    !self.freed_this_row.contains(&l) && self.used_this_row & (1 << l) == 0
                })
            })
            .min_by_key(|(i, _, until)| (self.almost_there(*i), *until))
            .map(|(i, key, _)| (i, key.clone()));

        let (index, key) = oldest?;
        let lane = u16::try_from(index).ok()?;
        self.release(&key, lane);
        self.lanes[index] = None;
        self.evicted_this_row |= 1 << lane;
        Some(lane)
    }

    /// Whether the line in lane `index` is within [`SIGHT`] rows of its commit.
    fn almost_there(&self, index: usize) -> bool {
        // The clock counts the row being placed.
        let now = self.clock.saturating_sub(1);
        self.lanes
            .get(index)
            .and_then(Option::as_ref)
            .and_then(|(key, _)| key.row())
            .is_some_and(|row| row.saturating_sub(now) <= SIGHT)
    }

    /// Drops trailing free lanes so `width` reflects the live graph.
    fn trim(&mut self) {
        while self.lanes.last().is_some_and(Option::is_none) {
            self.lanes.pop();
        }
    }
}

/// Of the lanes leading to one commit, the one a merge in `from` reaches across the fewest
/// lanes to join; to the right on a tie, the way a merge's new lane opens.
fn nearest(lanes: &[u16], from: u16) -> u16 {
    lanes
        .iter()
        .copied()
        .min_by_key(|&l| (l.abs_diff(from), l < from))
        .unwrap_or(NO_LANE)
}

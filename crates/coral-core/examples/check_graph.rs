//! Checks every row of a real repository's layout against the rules the lane tests hold
//! generated histories to, and the first paint against the full walk.
//!
//! `cargo run --release -p coral-core --example check_graph -- <repo> [topo]`
//!
//! In date order unless `topo` is given. A date-order walk is also proved to be one: every row
//! is a commit whose children are all above it and, of all such commits, a newest.
//!
//! The generated histories are small and the rules fail in crowds: lines given up, lanes taken
//! back, branches thousands of rows from their forks. A history like the kernel's is where
//! those happen, so this walks it as the window does and reads all of it.

use std::collections::BinaryHeap;
use std::time::Instant;

use coral_core::graph::{
    CommitStream, GixCommitStream, MAX_LANES, NO_LANE, NO_ROW, Order, RowStore, StreamOpts, Trunk,
    build,
};

const SPILL: u16 = MAX_LANES - 1;

/// Rows the window's first screens come from, where a line given up is most seen: the first
/// paint's, `StreamOpts::FIRST_PAINT_ROWS`.
const TOP: u32 = 4096;

#[derive(Default)]
struct Tally {
    edges: u64,
    ended: u64,
    stopped: u64,
    /// Of those, edges leaving a row in the first [`TOP`].
    stopped_top: u64,
    /// Where each of those stopped and where it was going, for `STOPS=1`.
    stops_top: Vec<(u32, u32, u32)>,
    dropped: u64,
    faults: Vec<String>,
}

impl Tally {
    fn stop(&mut self, row: u32, at: u32, parent: u32) {
        self.stopped += 1;
        if row < TOP {
            self.stopped_top += 1;
            self.stops_top.push((row, at, parent));
        }
    }

    fn fault(&mut self, what: String) {
        if self.faults.len() < 20 {
            self.faults.push(what);
        }
    }
}

fn bit(lane: u16) -> u32 {
    if lane < 32 { 1 << lane } else { 0 }
}

/// The rules one row keeps on its own.
fn check_row(store: &RowStore, row: u32, tally: &mut Tally) {
    let Some(lane) = store.lane(row) else { return };
    let joins = store.joins(row);
    if joins & bit(lane) != 0 {
        tally.fault(format!("row {row}: joins its own lane {lane}"));
    }
    for j in 0..32_u16 {
        if joins & bit(j) == 0 {
            continue;
        }
        if j <= lane {
            tally.fault(format!(
                "row {row}: lane {j} turns in from the left of lane {lane}"
            ));
        }
        if store.open(row) & bit(j) == 0 {
            tally.fault(format!("row {row}: lane {j} joins with no line in it"));
        }
    }
    let lanes = store.parent_lanes(row);
    if lane != SPILL
        && let Some(&first) = lanes.first()
        && first != NO_LANE
        && first != lane
    {
        tally.fault(format!(
            "row {row}: first parent leaves lane {lane} for {first} on its own row"
        ));
    }
    let parents = store.parents(row);
    for (k, &pl) in lanes.iter().enumerate() {
        if pl == NO_LANE {
            tally.dropped += 1;
            continue;
        }
        if pl == SPILL {
            tally.fault(format!("row {row}: a line in the lane of last resort"));
        }
        // git lets a commit name one parent twice, and both are rightly the one line to it.
        let shared = lanes[..k]
            .iter()
            .zip(parents)
            .any(|(&other, &p)| other == pl && Some(&p) != parents.get(k));
        if shared {
            tally.fault(format!("row {row}: two parents down lane {pl}"));
        }
    }
    // A line entering this row came from the row above: it ran on through it, or that row
    // drew an edge down it.
    if row > 0 {
        let above = row - 1;
        let carried = store.open(above) & !store.joins(above) & !store.lane(above).map_or(0, bit);
        let drawn = store.parent_lanes(above).iter().fold(0, |m, &l| m | bit(l));
        let appeared = store.open(row) & !(carried | drawn);
        if appeared != 0 {
            tally.fault(format!("row {row}: lanes {appeared:b} enter from nowhere"));
        }
    }
}

/// Where every edge drawn in `lane` goes, found in one pass up the graph: the next row below
/// that the lane is closed on, or whose node is in it or turns it in.
fn check_lane(store: &RowStore, lane: u16, tally: &mut Tally) {
    let mut next: Option<(u32, bool)> = None;
    for row in (0..store.len()).rev() {
        for (k, &pl) in store.parent_lanes(row).iter().enumerate() {
            if pl != lane {
                continue;
            }
            tally.edges += 1;
            let parent = store.parents(row).get(k).copied().unwrap_or(NO_ROW);
            match next {
                Some((at, true)) if at == parent => tally.ended += 1,
                Some((at, false)) if parent != NO_ROW && at <= parent => {
                    tally.stop(row, at, parent);
                }
                // A parent outside the walk: its line may only stop or run off the bottom.
                Some((at, false)) if parent == NO_ROW => tally.stop(row, at, parent),
                None if parent == NO_ROW => tally.stop(row, store.len(), parent),
                other => tally.fault(format!(
                    "row {row}: the line to row {parent} in lane {lane} goes to {other:?} \
                     (row, ends there)"
                )),
            }
        }
        let open = store.open(row) & bit(lane) != 0;
        let here = store.lane(row) == Some(lane) || store.joins(row) & bit(lane) != 0;
        if !open {
            next = Some((row, false));
        } else if here {
            next = Some((row, true));
        }
    }
}

/// The rows are a date order: each one's children are all above it, and no commit whose
/// children were all above it then is newer. Replays the walk over the rows' own parents.
fn prove_date_order(store: &RowStore, tally: &mut Tally) {
    let rows = store.len() as usize;
    let mut pending = vec![0_u32; rows];
    for row in 0..store.len() {
        for &p in store.parents(row) {
            if p != NO_ROW {
                pending[p as usize] += 1;
            }
        }
    }
    let time = |row: u32| store.time(row).unwrap_or_default();
    let mut ready: BinaryHeap<(i64, u32)> = (0..store.len())
        .filter(|&r| pending[r as usize] == 0)
        .map(|r| (time(r), r))
        .collect();
    let mut emitted = vec![false; rows];
    for row in 0..store.len() {
        if pending[row as usize] != 0 {
            tally.fault(format!("row {row}: drawn before all of its children"));
            return;
        }
        while ready.peek().is_some_and(|&(_, r)| emitted[r as usize]) {
            ready.pop();
        }
        if let Some(&(newest, other)) = ready.peek()
            && newest > time(row)
        {
            tally.fault(format!("row {row}: row {other} was ready and newer"));
            return;
        }
        emitted[row as usize] = true;
        for &p in store.parents(row) {
            if p != NO_ROW {
                pending[p as usize] -= 1;
                if pending[p as usize] == 0 {
                    ready.push((time(p), p));
                }
            }
        }
    }
    println!("date order: proved over all {rows} rows");
}

/// Lanes drawn on each row, a node's or a line's, at the middle, the ninetieth percentile and
/// the most, over the first screens and over everything.
fn report_width(store: &RowStore) {
    let drawn = |row: u32| {
        (store.open(row) | store.lane(row).map_or(0, bit) | store.joins(row)).count_ones()
    };
    for (what, end) in [
        ("first 4096 rows", TOP.min(store.len())),
        ("all rows", store.len()),
    ] {
        let mut lanes: Vec<u32> = (0..end).map(drawn).collect();
        lanes.sort_unstable();
        let at = |percent: usize| lanes.get(lanes.len().saturating_sub(1) * percent / 100);
        println!(
            "lanes per row, {what}: median {:?}, p90 {:?}, max {:?}",
            at(50),
            at(90),
            lanes.last()
        );
    }
    let mut wanted = wanted_lines(store, TOP.min(store.len()));
    wanted.sort_unstable();
    let at = |percent: usize| wanted.get(wanted.len().saturating_sub(1) * percent / 100);
    println!(
        "lines wanted per row, first 4096 rows: median {:?}, p90 {:?}, max {:?}",
        at(50),
        at(90),
        wanted.last()
    );
}

/// How many lines would cross each of the first `end` rows with every edge drawn whole: a
/// row's lines plus the edges passing it, which no lane rule can make fewer.
fn wanted_lines(store: &RowStore, end: u32) -> Vec<u32> {
    let mut delta = vec![0_i64; end as usize + 1];
    for row in 0..end {
        let mut targets: Vec<u32> = store.parents(row).to_vec();
        targets.sort_unstable();
        targets.dedup();
        for parent in targets {
            let last = if parent == NO_ROW {
                end
            } else {
                parent.min(end)
            };
            if last > row + 1 {
                delta[row as usize + 1] += 1;
                delta[last as usize] -= 1;
            }
        }
    }
    let mut live = 0_i64;
    (0..end)
        .map(|row| {
            live += delta[row as usize];
            u32::try_from(live).unwrap_or(0) + 1
        })
        .collect()
}

fn same_rows(full: &RowStore, first: &RowStore) -> Option<u32> {
    (0..first.len()).find(|&row| {
        full.oid(row) != first.oid(row)
            || full.lane(row) != first.lane(row)
            || full.open(row) != first.open(row)
            || full.joins(row) != first.joins(row)
            || full.parent_lanes(row) != first.parent_lanes(row)
    })
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::path::PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| ".".into()));
    let order = if std::env::args().nth(2).as_deref() == Some("topo") {
        Order::Topological
    } else {
        Order::Date
    };
    let stream = GixCommitStream::open(&path)?;
    let trunk: Option<Trunk> = stream.trunk();

    let t = Instant::now();
    let whole = StreamOpts {
        order,
        ..StreamOpts::default()
    };
    let full = build(&stream, &whole)?;
    println!(
        "{order:?} order: {} rows laid out in {} ms, {} lanes",
        full.len(),
        t.elapsed().as_millis(),
        full.max_lane() + 1
    );
    report_width(&full);

    if let Some(at) = std::env::var("CHECK_ROW")
        .ok()
        .and_then(|v| v.parse::<u32>().ok())
    {
        for row in at.saturating_sub(2)..=at + 1 {
            println!(
                "row {row}: lane {:?} parents {:?} lanes {:?} joins {:b} open {:b}",
                full.lane(row),
                full.parents(row),
                full.parent_lanes(row),
                full.joins(row),
                full.open(row)
            );
        }
    }
    let mut tally = Tally::default();
    for row in 0..full.len() {
        check_row(&full, row, &mut tally);
    }
    for lane in 0..SPILL {
        check_lane(&full, lane, &mut tally);
    }
    println!(
        "{} edges: {} end at their commit, {} stop before it ({} of them in the first {TOP} \
         rows), {} dropped in a full column",
        tally.edges, tally.ended, tally.stopped, tally.stopped_top, tally.dropped
    );
    if std::env::var_os("STOPS").is_some() {
        tally.stops_top.sort_unstable();
        for (row, at, parent) in &tally.stops_top {
            println!("  row {row}: line to row {parent} stops above row {at}");
        }
    }
    if order == Order::Date {
        prove_date_order(&full, &mut tally);
    }

    // Without a commit-graph the first paint is in commit-time order, a stand-in the full walk
    // replaces, so only one in the final order has to agree with it.
    let first_order = stream.first_paint_order(order);
    if first_order.is_final() {
        let first = build(
            &stream,
            &StreamOpts::first_paint(StreamOpts::FIRST_PAINT_ROWS, first_order),
        )?;
        match same_rows(&full, &first) {
            None => println!(
                "first paint: all {} rows as the full walk lays them out",
                first.len()
            ),
            Some(row) => tally.fault(format!(
                "first paint differs from the full walk at row {row}: lane {:?}/{:?}, open \
                 {:b}/{:b}, joins {:b}/{:b}, parent lanes {:?}/{:?}",
                first.lane(row),
                full.lane(row),
                first.open(row),
                full.open(row),
                first.joins(row),
                full.joins(row),
                first.parent_lanes(row),
                full.parent_lanes(row)
            )),
        }
    } else {
        println!("first paint: in commit-time order, no commit-graph, replaced by the full walk");
    }
    if let Some(trunk) = trunk
        && let Some(head) = full.row_of(&trunk.head)
    {
        println!("HEAD on row {head}, lane {:?}", full.lane(head));
    }

    if tally.faults.is_empty() {
        println!("no faults");
        Ok(())
    } else {
        for f in &tally.faults {
            println!("FAULT {f}");
        }
        Err("the layout broke a rule".into())
    }
}

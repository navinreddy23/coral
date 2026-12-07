use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, PoisonError};

use coral_core::CoralError;
use coral_core::graph::{GixCommitStream, Order, RowStore, StreamOpts, build, wire};

use crate::scope::{RepoScope, Scopes};
use tokio::sync::Mutex;

/// How many repositories keep their walk. A `RowStore` for the kernel is about eighty
/// megabytes, so this cannot be unbounded; it is comfortably more tabs than anyone switches
/// between, and the one that goes is the one nobody has looked at for longest.
const KEEP: usize = 6;

/// The row stores for the repositories that are open, one slot each.
///
/// Rebuilding the graph per frame would cost seconds, so the store is built once and sliced.
/// One slot for the whole application was worse than no cache at all past the first tab: every
/// switch evicted the walk it was switching away from, so switching back walked 1.8M commits
/// again, and — because the slot's lock was held for the whole walk — a fifteen-commit
/// repository could not be drawn until the kernel had finished being walked.
#[derive(Default)]
pub struct GraphCache {
    slots: std::sync::Mutex<HashMap<String, Arc<Slot>>>,
    /// Counts uses, so the least recently used slot can be named without a clock.
    tick: AtomicU64,
    /// Whether the window wants each branch's commits together rather than in date order.
    ///
    /// The person's preference, so one for every repository rather than one per slot: every
    /// reader of a walk asks for the same order without having to be told it.
    topological: AtomicBool,
}

/// The two orders a person can choose the graph in.
///
/// Not [`Order`] itself, which also has the commit-time stand-in a first paint falls back to:
/// nobody chooses that one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GraphOrder {
    #[default]
    Date,
    Topological,
}

impl From<GraphOrder> for Order {
    fn from(order: GraphOrder) -> Self {
        match order {
            GraphOrder::Date => Self::Date,
            GraphOrder::Topological => Self::Topological,
        }
    }
}

/// One repository's walk, and its own lock.
///
/// Per repository rather than one for all of them: the lock is held across the walk on purpose,
/// so two requests for the same repository share one walk instead of racing to do it twice.
/// Sharing it between repositories is what made them wait for each other.
#[derive(Default)]
struct Slot {
    held: Mutex<Option<Cached>>,
    /// The commit-time walk, kept where it can be read while the topological one is running.
    ///
    /// The point of painting in sixteen milliseconds is undone if the rows painted have no
    /// author and no message. They had none: asking for a row's metadata asked for the
    /// topological store, and waited the six seconds that store took to build, so a large
    /// repository showed a column of dots and nothing else for as long as it walked. This is a
    /// plain lock that is never held across an await, so reading it cannot wait for a walk.
    quick: std::sync::Mutex<Option<Arc<RowStore>>>,
    used: AtomicU64,
    /// What the refs hashed to when the held walk was asked for, so a tab switch back to a
    /// repository nobody has touched is free rather than another walk of it.
    refs: AtomicU64,
    /// What the scope and the order hashed to when this walk was built.
    ///
    /// The refs hash cannot stand in for it. Hiding a branch or soloing one moves no ref, so
    /// the freshness check above would find the repository exactly where it left it and keep
    /// serving the walk of everything — the eye and the solo banner would light up and the
    /// graph would not change at all. Choosing the other order moves nothing either.
    shape: AtomicU64,
}

impl Slot {
    fn quick_store(&self) -> Option<Arc<RowStore>> {
        self.quick
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn set_quick(&self, store: Option<Arc<RowStore>>) {
        *self.quick.lock().unwrap_or_else(PoisonError::into_inner) = store;
    }
}

struct Cached {
    /// True when this store came from a commit-time walk and is not yet in its final order.
    provisional: bool,
    store: Arc<RowStore>,
}

impl GraphCache {
    /// Chooses the order every walk from now on is in. A walk held in the other order is
    /// walked again when it is next asked for.
    pub fn set_order(&self, order: GraphOrder) {
        self.topological
            .store(order == GraphOrder::Topological, Ordering::Relaxed);
    }

    fn order(&self) -> GraphOrder {
        if self.topological.load(Ordering::Relaxed) {
            GraphOrder::Topological
        } else {
            GraphOrder::Date
        }
    }

    /// What a walk of `scope` in the chosen order hashes to.
    fn shape(&self, scope: &RepoScope) -> u64 {
        shape_hash(scope, self.order())
    }

    /// The slot for `path`, making one if this repository has not been walked yet.
    fn slot(&self, path: &str) -> Arc<Slot> {
        let now = self.tick.fetch_add(1, Ordering::Relaxed);
        let mut slots = self.slots.lock().unwrap_or_else(PoisonError::into_inner);

        if let Some(slot) = slots.get(path) {
            slot.used.store(now, Ordering::Relaxed);
            return Arc::clone(slot);
        }
        if slots.len() >= KEEP
            && let Some(oldest) = slots
                .iter()
                .min_by_key(|(_, slot)| slot.used.load(Ordering::Relaxed))
                .map(|(held, _)| held.clone())
        {
            slots.remove(&oldest);
        }

        let slot = Arc::new(Slot {
            held: Mutex::new(None),
            quick: std::sync::Mutex::new(None),
            used: AtomicU64::new(now),
            refs: AtomicU64::new(0),
            shape: AtomicU64::new(shape_hash(&RepoScope::default(), GraphOrder::default())),
        });
        slots.insert(path.to_owned(), Arc::clone(&slot));
        slot
    }

    /// Drops the walk held for `path` when `refs` says the repository has moved since.
    ///
    /// Dropping it unconditionally is what made every tab switch cost a full walk: coming back
    /// to a repository nobody had touched threw away a perfectly good six seconds of work and
    /// did it again. Returns whether the walk was dropped.
    async fn forget_if_moved(&self, path: &str, refs: u64) -> bool {
        let slot = self.slot(path);
        let mut held = slot.held.lock().await;
        if slot.refs.swap(refs, Ordering::Relaxed) == refs && held.is_some() {
            return false;
        }
        *held = None;
        slot.set_quick(None);
        true
    }

    /// The best walk in hand, without waiting for a better one to be built.
    ///
    /// The branch list needs a row per ref, and asking for the topological store meant waiting
    /// the six seconds it takes to walk the kernel — during which the sidebar said the
    /// repository had no branches, no remotes and no tags. The rows a commit-time walk gives
    /// are the rows the frame on screen is using at that moment anyway; the window asks again
    /// when the real walk lands.
    pub(crate) async fn best_store(
        &self,
        path: &str,
        scope: &RepoScope,
    ) -> Result<Arc<RowStore>, CoralError> {
        let slot = self.slot(path);
        if slot.shape.load(Ordering::Relaxed) == self.shape(scope)
            && let Ok(held) = slot.held.try_lock()
            && let Some(cached) = held.as_ref().filter(|c| !c.provisional)
        {
            return Ok(Arc::clone(&cached.store));
        }
        drop(slot);
        self.store(path, true, scope).await
    }

    /// Returns the store for `path`, building it if it is not held.
    async fn store(
        &self,
        path: &str,
        first_paint: bool,
        scope: &RepoScope,
    ) -> Result<Arc<RowStore>, CoralError> {
        let slot = self.slot(path);
        // Read once: a change of order landing between two reads cached a walk in the old
        // order under the new one's shape, and every later request took it as fresh.
        let chosen = self.order();
        let order = Order::from(chosen);
        let wanted = shape_hash(scope, chosen);
        // Answered without the lock, which the full walk holds for as long as it runs. Only
        // when it is a walk of the same shape: a quick store built before a branch was soloed
        // holds a different set of commits under the same row numbers.
        if first_paint
            && slot.shape.load(Ordering::Relaxed) == wanted
            && let Some(quick) = slot.quick_store()
        {
            return Ok(quick);
        }

        let mut held = slot.held.lock().await;
        // Under the lock, so two requests asking for different scopes cannot each decide the
        // other's walk is theirs.
        if slot.shape.swap(wanted, Ordering::Relaxed) != wanted {
            *held = None;
            slot.set_quick(None);
        }
        // Serving a provisional store to the request that wants the full walk would mean it
        // never ran and the user stayed on commit-time order for good.
        if let Some(cached) = held.as_ref()
            && (cached.provisional == first_paint || !cached.provisional)
        {
            return Ok(Arc::clone(&cached.store));
        }

        let owned = path.to_owned();
        let tips = scope.tips();
        let store = tokio::task::spawn_blocking(move || {
            let stream = GixCommitStream::open(std::path::Path::new(&owned))?;
            let opts = if first_paint {
                StreamOpts {
                    tips,
                    ..StreamOpts::first_paint(
                        StreamOpts::FIRST_PAINT_ROWS,
                        stream.first_paint_order(order),
                    )
                }
            } else {
                StreamOpts {
                    tips,
                    order,
                    ..StreamOpts::default()
                }
            };
            let mut store = build(&stream, &opts)?;
            // A first screen already in its final order can say how long the history is, so
            // the scroll range and the commit count do not jump when the full walk lands: that
            // jump was the last thing still moving on the kernel's first screen.
            if first_paint
                && opts.order.is_final()
                && let Some(total) = stream.count(&opts)?
            {
                store.claim_total(u32::try_from(total).unwrap_or(u32::MAX));
            }
            Ok::<_, CoralError>(store)
        })
        .await
        .map_err(|e| CoralError::Protocol {
            label: "graph",
            detail: e.to_string(),
        })??;

        let store = Arc::new(store);
        // The first walk stays readable beside the lock; the full one replaces it, because from
        // then on it is the walk the window is showing.
        slot.set_quick(first_paint.then(|| Arc::clone(&store)));
        *held = Some(Cached {
            provisional: first_paint,
            store: Arc::clone(&store),
        });
        Ok(store)
    }
}

/// What a scope and an order hash to, for telling one walk from another.
///
/// A hash rather than the two themselves, so the slot can hold it in an atomic and be compared
/// without a lock on the read path that answers a frame.
fn shape_hash(scope: &RepoScope, order: GraphOrder) -> u64 {
    use std::hash::{Hash as _, Hasher as _};

    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    scope.solo.hash(&mut hasher);
    scope.hidden.hash(&mut hasher);
    (order == GraphOrder::Topological).hash(&mut hasher);
    hasher.finish()
}

/// Returns one binary frame of graph rows.
///
/// The response is raw bytes rather than JSON: a million rows as JSON objects would cost
/// hundreds of megabytes in the webview and seconds of parsing.
/// # Errors
/// Propagates walk failures.
#[tauri::command]
pub async fn graph_frame(
    cache: tauri::State<'_, GraphCache>,
    scopes: tauri::State<'_, Scopes>,
    path: String,
    start_row: u32,
    first_paint: bool,
) -> Result<tauri::ipc::Response, crate::commands::IpcError> {
    tracing::info!(path, start_row, first_paint, "graph_frame");
    let store = cache.store(&path, first_paint, &scopes.read(&path)).await?;
    tracing::info!(rows = store.len(), "graph_frame served");
    let hash_len = store.oid(0).map_or(20, |id| id.as_bytes().len());
    Ok(tauri::ipc::Response::new(wire::encode(
        &store, start_row, hash_len,
    )))
}

/// Author and summary for a window of rows.
///
/// Kept separate from the frame because the commit-graph carries neither, so these cost an
/// object read each. Fetching them only for rows on screen is what keeps scrolling cheap.
///
/// `quick` says which walk the rows being asked about came from: the quick first walk or the
/// full one.
/// # Errors
/// Propagates git failures.
#[tauri::command]
pub async fn row_metadata(
    cache: tauri::State<'_, GraphCache>,
    scopes: tauri::State<'_, Scopes>,
    path: String,
    start_row: u32,
    count: u32,
    quick: bool,
) -> Result<Vec<coral_core::commit::CommitMeta>, crate::commands::IpcError> {
    // Against the walk the window is showing, not the one it will show next: a row is a
    // position in a particular walk, and reading it from the other one names a different commit.
    let store = cache.store(&path, quick, &scopes.read(&path)).await?;
    let end = (start_row + count).min(store.len());
    tracing::info!(
        start_row,
        rows = end.saturating_sub(start_row),
        "row_metadata"
    );
    let oids: Vec<String> = (start_row..end)
        .filter_map(|r| store.oid(r))
        .map(|id| id.to_string())
        .collect();

    let runner = coral_core::process::GitRunner::discover().await?;
    let loc =
        coral_core::repo::RepoLocation::discover(&runner, std::path::Path::new(&path)).await?;
    Ok(loc.commit_metadata(&runner, &oids).await?)
}

/// How many patch files a range would write.
///
/// Asked before the directory is chosen, so a pair of commits picked far apart can be refused
/// or confirmed rather than silently writing a file per commit — on the kernel that is very
/// nearly a million and a half of them.
/// # Errors
/// Propagates git failures.
#[tauri::command]
pub async fn patch_range_size(
    path: String,
    from: String,
    to: String,
) -> Result<u64, crate::commands::IpcError> {
    let runner = coral_core::process::GitRunner::discover().await?;
    let loc =
        coral_core::repo::RepoLocation::discover(&runner, std::path::Path::new(&path)).await?;
    Ok(loc.count_range(&runner, &from, &to).await?)
}

/// Everything the details panel shows for one commit.
/// # Errors
/// [`coral_core::CoralError::Refused`] for an unknown revision.
#[tauri::command]
pub async fn commit_detail(
    path: String,
    rev: String,
    listing: coral_core::commit::Listing,
) -> Result<coral_core::commit::CommitDetail, crate::commands::IpcError> {
    let runner = coral_core::process::GitRunner::discover().await?;
    let loc =
        coral_core::repo::RepoLocation::discover(&runner, std::path::Path::new(&path)).await?;
    Ok(loc.commit_detail(&runner, &rev, listing).await?)
}

/// What git makes of one commit's signature.
///
/// Apart from [`commit_detail`] so the panel never waits on it: checking runs the signing
/// program, which can be slow, and the files and message are already known.
///
/// # Errors
/// Propagates git failures, such as an unknown revision.
#[tauri::command]
pub async fn commit_verification(
    path: String,
    rev: String,
) -> Result<coral_core::verification::Verification, crate::commands::IpcError> {
    let runner = coral_core::process::GitRunner::discover().await?;
    let loc =
        coral_core::repo::RepoLocation::discover(&runner, std::path::Path::new(&path)).await?;
    Ok(loc
        .verification(&runner, &rev, coral_core::verification::CHECK_LIMIT)
        .await?)
}

/// Where a revision stands relative to `HEAD`.
///
/// Asked when a menu opens rather than carried on every ref: the answer needs an ancestry walk
/// per ref, which on Linux costs a fifth of a second for the whole list and would be paid on
/// every action, for a question only the menu asks.
///
/// # Errors
/// Propagates git failures, including an unknown revision.
#[tauri::command]
pub async fn rev_ancestry(
    path: String,
    rev: String,
) -> Result<coral_core::refs::Ancestry, crate::commands::IpcError> {
    let runner = coral_core::process::GitRunner::discover().await?;
    let loc =
        coral_core::repo::RepoLocation::discover(&runner, std::path::Path::new(&path)).await?;
    Ok(loc.ancestry(&runner, &rev).await?)
}

/// Whether the current branch has a merge its upstream does not, which a rebase pull would
/// flatten.
///
/// # Errors
/// Propagates git failures, including a branch with no upstream.
#[tauri::command]
pub async fn unpushed_merges(path: String) -> Result<bool, crate::commands::IpcError> {
    let runner = coral_core::process::GitRunner::discover().await?;
    let loc =
        coral_core::repo::RepoLocation::discover(&runner, std::path::Path::new(&path)).await?;
    Ok(loc.merges_since(&runner, "@{upstream}").await?)
}

/// A ref placed on the row it belongs to.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlacedRef {
    #[serde(flatten)]
    pub git_ref: coral_core::refs::GitRef,
    /// The row this ref labels, or `None` when its commit is outside the loaded graph.
    pub row: Option<u32>,
}

/// Every ref, each resolved to the row it labels.
///
/// The row lookup happens here rather than in the interface: the store already holds a sorted
/// index, so this is a binary search per ref instead of shipping 1.4M object ids to JavaScript
/// for it to build a map.
/// # Errors
/// Propagates git failures.
#[tauri::command]
pub async fn repo_refs(
    cache: tauri::State<'_, GraphCache>,
    scopes: tauri::State<'_, Scopes>,
    path: String,
) -> Result<Vec<PlacedRef>, crate::commands::IpcError> {
    let runner = coral_core::process::GitRunner::discover().await?;
    let loc =
        coral_core::repo::RepoLocation::discover(&runner, std::path::Path::new(&path)).await?;
    let refs = loc.refs(&runner).await?;
    let store = cache.best_store(&path, &scopes.read(&path)).await?;

    Ok(refs
        .into_iter()
        .map(|git_ref| {
            let row = gix::ObjectId::from_hex(git_ref.commit().as_bytes())
                .ok()
                .and_then(|id| store.row_of(&id));
            PlacedRef { git_ref, row }
        })
        .collect())
}

/// Chooses the order the graph's rows are in, for every repository.
///
/// The window sends it before it asks for a walk, so a walk is never built in the order the
/// person has just moved away from.
// Tauri requires `State` by value in a command signature; it is a handle, not the data.
#[allow(clippy::needless_pass_by_value)]
#[tauri::command]
pub fn set_graph_order(cache: tauri::State<'_, GraphCache>, order: GraphOrder) {
    tracing::info!(?order, "set_graph_order");
    cache.set_order(order);
}

/// Walks `path` again if it has moved, so the next frame shows what is there now.
///
/// The cache used to be one slot keyed by path, which made a rewalk of the repository already
/// in it impossible: a commit, a stash, a branch — none of them appeared until the user opened
/// another repository and came back, because that is what replaced the slot. Asking for a walk
/// has to mean a walk. It must not mean one when nothing moved, though, which is why this
/// hashes the refs first: two milliseconds against six seconds on a repository of this size.
///
/// # Errors
/// Propagates git failures from reading the refs.
#[tauri::command]
pub async fn graph_rewalk(
    cache: tauri::State<'_, GraphCache>,
    path: String,
) -> Result<(), crate::commands::IpcError> {
    let runner = coral_core::process::GitRunner::discover().await?;
    let loc =
        coral_core::repo::RepoLocation::discover(&runner, std::path::Path::new(&path)).await?;
    let refs = loc.refs_fingerprint(&runner).await?;
    let dropped = cache.forget_if_moved(&path, refs).await;
    tracing::info!(path, dropped, "graph_rewalk");
    Ok(())
}

/// A stash entry placed on the row it sits on.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlacedStash {
    #[serde(flatten)]
    pub entry: coral_core::stash::StashEntry,
    /// What to call it, which is not what git calls it: stashing twice from one commit gives
    /// both entries the same subject, and a list of identical names is a list nobody can act
    /// on. Computed here rather than in the window, so the two front ends cannot disagree.
    pub name: String,
    /// The row it is drawn on, or `None` when its commit is outside the loaded graph.
    pub row: Option<u32>,
}

/// The stash stack, each entry resolved to the row it is drawn on.
///
/// The stack, not the ref. `refs/stash` is the top of it and the only stash git keeps a ref
/// for, so listing refs finds one stash however many there are — and calls it "stash", which is
/// also what it calls the next one.
///
/// # Errors
/// Propagates git failures.
#[tauri::command]
pub async fn repo_stashes(
    cache: tauri::State<'_, GraphCache>,
    scopes: tauri::State<'_, Scopes>,
    path: String,
) -> Result<Vec<PlacedStash>, crate::commands::IpcError> {
    let runner = coral_core::process::GitRunner::discover().await?;
    let loc =
        coral_core::repo::RepoLocation::discover(&runner, std::path::Path::new(&path)).await?;
    let entries = loc.stashes(&runner).await?;
    let store = cache.store(&path, false, &scopes.read(&path)).await?;

    Ok(entries
        .into_iter()
        .map(|entry| {
            let row = gix::ObjectId::from_hex(entry.oid.as_bytes())
                .ok()
                .and_then(|id| store.row_of(&id));
            PlacedStash {
                name: entry.name(),
                entry,
                row,
            }
        })
        .collect())
}

/// The row a commit sits on, or `None` when it is outside the graph that is loaded.
///
/// Wanted for a commit that no ref names — a detached HEAD above all, which has a row to show
/// and no label to find it by.
///
/// # Errors
/// Propagates git failures.
#[tauri::command]
pub async fn graph_row_of(
    cache: tauri::State<'_, GraphCache>,
    scopes: tauri::State<'_, Scopes>,
    path: String,
    oid: String,
) -> Result<Option<u32>, crate::commands::IpcError> {
    let store = cache.store(&path, false, &scopes.read(&path)).await?;
    Ok(gix::ObjectId::from_hex(oid.as_bytes())
        .ok()
        .and_then(|id| store.row_of(&id)))
}

/// Every file the repository holds at one commit, for the panel's "all files" view.
///
/// # Errors
/// Propagates git failures, including an unknown revision.
#[tauri::command]
pub async fn commit_tree(
    path: String,
    rev: String,
) -> Result<Vec<String>, crate::commands::IpcError> {
    let runner = coral_core::process::GitRunner::discover().await?;
    let loc =
        coral_core::repo::RepoLocation::discover(&runner, std::path::Path::new(&path)).await?;
    Ok(loc.tree_files(&runner, &rev).await?)
}

/// A frame of known content, used once at startup to prove the binary path works.
///
/// Tauri's JavaScript falls back to `postMessage` permanently if the custom-protocol fetch
/// ever throws, and on that path a `Vec<u8>` is serialized as a JSON array of numbers — about
/// a hundred times slower, with no error anywhere. The UI checks this response's size and
/// contents at startup so the degradation is loud rather than silent.
#[tauri::command]
#[must_use]
pub fn binary_self_test() -> tauri::ipc::Response {
    tracing::info!("binary_self_test");
    // A recognisable pattern, long enough that a JSON-array fallback is obvious.
    let bytes: Vec<u8> = (0..4096_u32)
        .map(|i| u8::try_from(i % 251).unwrap_or(0))
        .collect();
    tauri::ipc::Response::new(bytes)
}

/// The repository's submodules, for the sidebar.
///
/// # Errors
/// Propagates git failures. A repository without a `.gitmodules` yields an empty list rather
/// than an error.
#[tauri::command]
pub async fn repo_submodules(
    path: String,
) -> Result<Vec<coral_core::submodule::Submodule>, crate::commands::IpcError> {
    let runner = coral_core::process::GitRunner::discover().await?;
    let loc =
        coral_core::repo::RepoLocation::discover(&runner, std::path::Path::new(&path)).await?;
    Ok(loc.submodules(&runner).await?)
}

/// The commit a submodule's working copy is sitting on, described.
///
/// Read from inside the submodule: the superproject records an object id and nothing else, so
/// the message and the date live only over there. Null when it has no working copy yet.
///
/// # Errors
/// Propagates git failures.
#[tauri::command]
pub async fn submodule_revision(
    path: String,
    submodule: String,
) -> Result<Option<coral_core::submodule::SubmoduleRevision>, crate::commands::IpcError> {
    let runner = coral_core::process::GitRunner::discover().await?;
    let loc =
        coral_core::repo::RepoLocation::discover(&runner, std::path::Path::new(&path)).await?;
    Ok(loc.submodule_revision(&runner, &submodule).await?)
}

/// Which ssh key a submodule is cloned and fetched with, and which one it falls back to.
///
/// A submodule reads none of the superproject's own configuration, so the key has to be handed
/// to it explicitly; this is what the panel shows while deciding which one.
///
/// # Errors
/// Propagates git failures, and refuses a path that declares no submodule.
#[tauri::command]
pub async fn submodule_ssh(
    path: String,
    submodule: String,
) -> Result<coral_core::submodule::SubmoduleSsh, crate::commands::IpcError> {
    let runner = coral_core::process::GitRunner::discover().await?;
    let loc =
        coral_core::repo::RepoLocation::discover(&runner, std::path::Path::new(&path)).await?;
    Ok(loc.submodule_ssh(&runner, &submodule).await?)
}

/// The repository's working trees, its own included, for the sidebar.
///
/// # Errors
/// Propagates git failures.
#[tauri::command]
pub async fn repo_worktrees(
    path: String,
) -> Result<Vec<coral_core::worktree::Worktree>, crate::commands::IpcError> {
    let runner = coral_core::process::GitRunner::discover().await?;
    let loc =
        coral_core::repo::RepoLocation::discover(&runner, std::path::Path::new(&path)).await?;
    Ok(loc.worktrees(&runner).await?)
}

/// One file's diff in one commit.
///
/// Fetched per file rather than with the commit: a kernel merge touches thousands of files,
/// and their patches together are far larger than anything the panel can show at once.
///
/// `whole_file` carries the unchanged text too, which is what a side-by-side view shows the
/// change inside rather than in a window cut out of the file.
///
/// # Errors
/// Propagates git failures.
#[tauri::command]
pub async fn file_diff(
    path: String,
    rev: String,
    file: String,
    old_file: Option<String>,
    options: ReadOptions,
) -> Result<Option<coral_core::diff::FileDiff>, crate::commands::IpcError> {
    let runner = coral_core::process::GitRunner::discover().await?;
    let loc =
        coral_core::repo::RepoLocation::discover(&runner, std::path::Path::new(&path)).await?;
    let files = loc
        .commit_diff(
            &runner,
            &rev,
            &both(&file, old_file.as_deref()),
            options.into(),
        )
        .await?;
    Ok(files.into_iter().next())
}

/// The paths to ask git about: the file, plus the name it had before, when it was renamed.
///
/// git pairs a deletion with an addition to see a rename, so asking for the new name alone
/// leaves it nothing to pair and it reports the file as freshly added — every line of it. A
/// kernel file moved with a one-line edit came out as four thousand additions.
fn both<'a>(file: &'a str, old: Option<&'a str>) -> Vec<&'a str> {
    match old {
        Some(was) if was != file => vec![file, was],
        _ => vec![file],
    }
}

/// How to ask for the patch: how much of the file, whether whitespace counts, and whether the
/// size guard still applies.
///
/// One argument rather than three, because every command that reads a patch carries all of
/// them and a row of bare booleans at a call site says nothing about which is which.
#[derive(Clone, Copy, Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadOptions {
    pub whole_file: bool,
    pub ignore_whitespace: bool,
    /// False once the reader has been shown the size guard and asked for the contents anyway.
    pub guard_large: bool,
}

impl From<ReadOptions> for coral_core::diff::DiffOptions {
    fn from(read: ReadOptions) -> Self {
        Self::default()
            .whole_file(read.whole_file)
            .ignoring_whitespace(read.ignore_whitespace)
            .guarding_large(read.guard_large)
    }
}

/// Who last changed each line of a file, and in which commit.
///
/// A whole-file answer rather than a window: git resolves a blame by walking the file's whole
/// history whatever is asked for, so narrowing it saves nothing and costs a second walk when
/// the reader scrolls.
///
/// # Errors
/// Propagates git failures.
#[tauri::command]
pub async fn file_blame(
    path: String,
    rev: String,
    file: String,
    old_file: Option<String>,
    listed: coral_core::blame::ListedCommits,
) -> Result<coral_core::blame::Blame, crate::commands::IpcError> {
    tracing::info!(path, rev, file, "file_blame");
    let runner = coral_core::process::GitRunner::discover().await?;
    let loc =
        coral_core::repo::RepoLocation::discover(&runner, std::path::Path::new(&path)).await?;
    Ok(loc
        .blame(&runner, &rev, &file, old_file.as_deref(), listed)
        .await?)
}

/// What to do with part of a file's changes.
#[derive(Clone, Copy, Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Part {
    Stage,
    Unstage,
    Discard,
}

impl Part {
    const fn direction(self) -> coral_core::index::Direction {
        match self {
            Self::Stage => coral_core::index::Direction::Stage,
            Self::Unstage => coral_core::index::Direction::Unstage,
            Self::Discard => coral_core::index::Direction::Discard,
        }
    }

    /// Which side of the working tree the hunk being named lives on.
    const fn staged_side(self) -> bool {
        matches!(self, Self::Unstage)
    }
}

/// Stages, unstages or discards one hunk of a file, or only some of its lines.
///
/// `hunk` indexes the file's hunks as the panel is showing them, and `lines` indexes that
/// hunk's own lines; an empty `lines` means the whole hunk. Both are read from the diff again
/// here rather than sent from the window: a patch built against a stale hunk applies perfectly
/// cleanly and stages the wrong thing. Read with the panel's own `options`, since a file shown
/// whole is one hunk where the default reading has several.
///
/// # Errors
/// Propagates git failures; [`coral_core::CoralError::Refused`] while whitespace is ignored,
/// since a patch read past whitespace does not apply to the file as it is; and
/// [`coral_core::CoralError::Protocol`] when the file has no changes on the side asked about.
#[tauri::command]
pub async fn apply_part(
    path: String,
    file: String,
    part: Part,
    hunk: usize,
    lines: Vec<usize>,
    options: ReadOptions,
) -> Result<coral_core::status::Status, crate::commands::IpcError> {
    tracing::info!(path, file, ?part, hunk, count = lines.len(), "apply_part");
    if options.ignore_whitespace {
        return Err(coral_core::CoralError::Refused {
            label: "apply",
            detail: "whitespace is being ignored, so the hunks on screen are not the file's. \
                     Show whitespace, then stage or discard part of it"
                .to_owned(),
        }
        .into());
    }
    let runner = coral_core::process::GitRunner::discover().await?;
    let loc =
        coral_core::repo::RepoLocation::discover(&runner, std::path::Path::new(&path)).await?;

    let files = loc
        .diff(
            &runner,
            part.staged_side(),
            &[file.as_str()],
            options.into(),
        )
        .await?;
    let target =
        files
            .iter()
            .find(|f| f.path == file)
            .ok_or_else(|| coral_core::CoralError::Protocol {
                label: "apply",
                detail: format!("{file} has no changes on that side"),
            })?;

    let selection = if lines.is_empty() {
        coral_core::index::Selection::WholeHunk
    } else {
        coral_core::index::Selection::Lines(lines)
    };
    let generated = coral_core::index::build_patch(target, &[(hunk, selection)], part.direction())?;
    loc.apply_to_index(&runner, &generated, part.direction())
        .await?;
    Ok(loc.status(&runner).await?)
}

/// Stages one hunk of a file as the user rewrote it rather than as the working tree has it.
///
/// `text` is the hunk's new side as edited. The hunk itself is read from the diff again here,
/// for the reason [`apply_part`] gives.
///
/// # Errors
/// Propagates git failures and whatever [`coral_core::index::build_edited_patch`] refuses;
/// refuses while whitespace is ignored, as [`apply_part`] does.
#[tauri::command]
pub async fn stage_edited(
    path: String,
    file: String,
    hunk: usize,
    text: String,
    options: ReadOptions,
) -> Result<coral_core::status::Status, crate::commands::IpcError> {
    tracing::info!(path, file, hunk, "stage_edited");
    if options.ignore_whitespace {
        return Err(coral_core::CoralError::Refused {
            label: "stage an edited hunk",
            detail: "whitespace is being ignored, so the hunks on screen are not the file's"
                .to_owned(),
        }
        .into());
    }
    let runner = coral_core::process::GitRunner::discover().await?;
    let loc =
        coral_core::repo::RepoLocation::discover(&runner, std::path::Path::new(&path)).await?;
    let files = loc
        .diff(&runner, false, &[file.as_str()], options.into())
        .await?;
    let target =
        files
            .iter()
            .find(|f| f.path == file)
            .ok_or_else(|| coral_core::CoralError::Protocol {
                label: "apply",
                detail: format!("{file} has no unstaged changes"),
            })?;
    let generated = coral_core::index::build_edited_patch(target, hunk, text.as_bytes())?;
    loc.apply_to_index(&runner, &generated, coral_core::index::Direction::Stage)
        .await?;
    Ok(loc.status(&runner).await?)
}

/// The files that differ between two commits, for the panel to list.
///
/// `from` is the older of the pair as the graph reads it, so what the newer one gained is an
/// addition. Names only: a comparison across a hundred commits touches thousands of files and
/// their patches together are far more than the panel can show at once.
///
/// # Errors
/// Propagates git failures, including an unknown revision.
#[tauri::command]
pub async fn compare_commits(
    path: String,
    from: String,
    to: String,
) -> Result<Vec<coral_core::commit::ChangedFile>, crate::commands::IpcError> {
    tracing::info!(path, from, to, "compare_commits");
    let runner = coral_core::process::GitRunner::discover().await?;
    let loc =
        coral_core::repo::RepoLocation::discover(&runner, std::path::Path::new(&path)).await?;
    Ok(loc.compare(&runner, &from, &to).await?)
}

/// One file's diff between two commits.
///
/// # Errors
/// Propagates git failures.
#[tauri::command]
pub async fn compare_file_diff(
    path: String,
    from: String,
    to: String,
    file: String,
    old_file: Option<String>,
    options: ReadOptions,
) -> Result<Option<coral_core::diff::FileDiff>, crate::commands::IpcError> {
    let runner = coral_core::process::GitRunner::discover().await?;
    let loc =
        coral_core::repo::RepoLocation::discover(&runner, std::path::Path::new(&path)).await?;
    let files = loc
        .compare_diff(
            &runner,
            &from,
            &to,
            &both(&file, old_file.as_deref()),
            options.into(),
        )
        .await?;
    Ok(files.into_iter().next())
}

/// The tracked files that differ between a commit and the working tree.
///
/// # Errors
/// Propagates git failures, including an unknown revision.
#[tauri::command]
pub async fn changed_since(
    path: String,
    rev: String,
) -> Result<Vec<coral_core::commit::ChangedFile>, crate::commands::IpcError> {
    let runner = coral_core::process::GitRunner::discover().await?;
    let loc =
        coral_core::repo::RepoLocation::discover(&runner, std::path::Path::new(&path)).await?;
    Ok(loc.changed_since(&runner, &rev).await?)
}

/// One file's diff between a commit and the working tree.
///
/// # Errors
/// Propagates git failures.
#[tauri::command]
pub async fn since_file_diff(
    path: String,
    rev: String,
    file: String,
    old_file: Option<String>,
    options: ReadOptions,
) -> Result<Option<coral_core::diff::FileDiff>, crate::commands::IpcError> {
    let runner = coral_core::process::GitRunner::discover().await?;
    let loc =
        coral_core::repo::RepoLocation::discover(&runner, std::path::Path::new(&path)).await?;
    let files = loc
        .diff_since(
            &runner,
            &rev,
            &both(&file, old_file.as_deref()),
            options.into(),
        )
        .await?;
    Ok(files.into_iter().next())
}

/// Where two revisions parted, or `None` for histories that never met.
///
/// # Errors
/// Propagates git failures, including an unknown revision.
#[tauri::command]
pub async fn merge_base(
    path: String,
    a: String,
    b: String,
) -> Result<Option<String>, crate::commands::IpcError> {
    let runner = coral_core::process::GitRunner::discover().await?;
    let loc =
        coral_core::repo::RepoLocation::discover(&runner, std::path::Path::new(&path)).await?;
    Ok(loc.merge_base(&runner, &a, &b).await?)
}

/// One file's contents at one revision, for the blame view to put its chunks beside.
///
/// # Errors
/// Propagates git failures, including an unknown path at that revision.
#[tauri::command]
pub async fn file_text(
    path: String,
    rev: String,
    file: String,
    old_file: Option<String>,
) -> Result<String, crate::commands::IpcError> {
    let runner = coral_core::process::GitRunner::discover().await?;
    let loc =
        coral_core::repo::RepoLocation::discover(&runner, std::path::Path::new(&path)).await?;
    let bytes = loc
        .file_at(&runner, &rev, &file, old_file.as_deref())
        .await?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// The commits that touched one file, newest first, walking back from `rev`.
///
/// From the commit being looked at rather than from HEAD, or the list would not hold the
/// change on screen: a file added after the currently checked-out revision has no history at
/// all when walked from there, which reads as "nothing has touched this file" about a file two
/// commits changed.
///
/// Follows renames: a file's history stops at the commit that created it under its current
/// name, and for anything that has ever been moved that is a fraction of what changed it.
///
/// # Errors
/// Propagates git failures.
#[tauri::command]
pub async fn file_history(
    path: String,
    rev: String,
    file: String,
    limit: u64,
) -> Result<Vec<coral_core::commit::Commit>, crate::commands::IpcError> {
    tracing::info!(path, rev, file, limit, "file_history");
    let runner = coral_core::process::GitRunner::discover().await?;
    let loc =
        coral_core::repo::RepoLocation::discover(&runner, std::path::Path::new(&path)).await?;
    let query = coral_core::history::LogQuery {
        rev: Some(rev),
        path: Some(file),
        follow: true,
        limit: Some(limit),
        ..Default::default()
    };
    Ok(loc.log(&runner, &query).await?)
}

/// The commits that changed some lines of one file, as the file stands at `rev`.
///
/// # Errors
/// Propagates git failures, and refuses a range that is not one.
#[tauri::command]
pub async fn line_history(
    path: String,
    rev: String,
    file: String,
    from: u32,
    to: u32,
    limit: u64,
) -> Result<Vec<coral_core::commit::Commit>, crate::commands::IpcError> {
    tracing::info!(path, rev, file, from, to, limit, "line_history");
    let runner = coral_core::process::GitRunner::discover().await?;
    let loc =
        coral_core::repo::RepoLocation::discover(&runner, std::path::Path::new(&path)).await?;
    Ok(loc
        .line_history(&runner, &rev, &file, (from, to), limit)
        .await?)
}

/// One file's diff in the working tree, staged or not.
///
/// Separate from [`file_diff`] because it is a different question: that one asks what a commit
/// changed, this one what has changed since. A file can be in both answers with different
/// hunks, which is the whole reason the staging panel has two lists.
///
/// # Errors
/// Propagates git failures.
#[tauri::command]
pub async fn worktree_diff(
    path: String,
    staged: bool,
    file: String,
    options: ReadOptions,
) -> Result<Option<coral_core::diff::FileDiff>, crate::commands::IpcError> {
    let runner = coral_core::process::GitRunner::discover().await?;
    let loc =
        coral_core::repo::RepoLocation::discover(&runner, std::path::Path::new(&path)).await?;
    let files = loc
        .diff(&runner, staged, &[file.as_str()], options.into())
        .await?;
    if let Some(found) = files.into_iter().next() {
        return Ok(Some(found));
    }
    // A file git has never seen has no diff, and the panel said it had no changes — about a
    // file that is nothing but change. Staged is not asked: a file staged for addition is in
    // the index, so the diff above already found it.
    if staged {
        return Ok(None);
    }
    Ok(loc.untracked_diff(&runner, &file, options.into()).await?)
}

#[cfg(test)]
mod tests {
    use super::{GraphCache, GraphOrder, KEEP};
    use crate::scope::RepoScope;
    use coral_core::testutil::TestRepo;
    use std::sync::Arc;

    fn a_repo() -> TestRepo {
        TestRepo::new().write("a.txt", "1\n").commit("base")
    }

    /// Switching to another repository and back must not walk the first one again.
    ///
    /// It did, because there was one slot: opening the second evicted the first, and coming
    /// back to a tab meant waiting out a full walk of it. On a kernel-sized repository that is
    /// six seconds of an empty window, every time.
    #[tokio::test]
    async fn a_second_repository_does_not_evict_the_first() {
        let one = a_repo();
        let two = a_repo();
        let cache = GraphCache::default();

        let first = cache
            .store(&one.path().to_string_lossy(), false, &RepoScope::default())
            .await
            .unwrap();
        let _ = cache
            .store(&two.path().to_string_lossy(), false, &RepoScope::default())
            .await
            .unwrap();
        let again = cache
            .store(&one.path().to_string_lossy(), false, &RepoScope::default())
            .await
            .unwrap();

        assert!(
            Arc::ptr_eq(&first, &again),
            "the first walk was thrown away"
        );
    }

    /// Choosing the other order walks a held repository again in it, and choosing back does
    /// too: a walk kept in the order the person just left would go on showing it.
    #[tokio::test]
    async fn choosing_the_other_order_walks_the_repository_again_in_it() {
        // Two branches worked on in turn, an hour apart.
        let repo = TestRepo::new();
        let commit = |hours: u32, message: &str| {
            repo.git_at(hours, ["commit", "--quiet", "--allow-empty", "-m", message]);
        };
        commit(0, "base");
        repo.git(["checkout", "--quiet", "-b", "side"]);
        commit(1, "side 1");
        repo.git(["checkout", "--quiet", "main"]);
        commit(2, "main 1");
        repo.git(["checkout", "--quiet", "side"]);
        commit(3, "side 2");
        repo.git(["checkout", "--quiet", "main"]);
        commit(4, "main 2");
        let id = |rev: &str| {
            gix::ObjectId::from_hex(repo.git(["rev-parse", rev]).trim().as_bytes()).unwrap()
        };
        let (side, side_before) = (id("side"), id("side~1"));
        let path = repo.path().to_string_lossy().into_owned();
        let cache = GraphCache::default();
        let together = |store: &coral_core::graph::RowStore| {
            store.row_of(&side).map(|row| row + 1) == store.row_of(&side_before)
        };

        let by_date = cache
            .store(&path, false, &RepoScope::default())
            .await
            .unwrap();
        assert!(!together(&by_date), "main 1 comes between side's commits");
        cache.set_order(GraphOrder::Topological);
        let topological = cache
            .store(&path, false, &RepoScope::default())
            .await
            .unwrap();
        assert!(together(&topological), "side's commits run together");
        cache.set_order(GraphOrder::Date);
        let again = cache
            .store(&path, false, &RepoScope::default())
            .await
            .unwrap();
        assert!(!Arc::ptr_eq(&topological, &again));
        assert!(!together(&again));
    }

    /// A held walk is eighty megabytes on a large repository, so they cannot all be kept.
    #[tokio::test]
    async fn the_least_recently_used_walk_is_the_one_that_goes() {
        let repos: Vec<TestRepo> = (0..=KEEP).map(|_| a_repo()).collect();
        let paths: Vec<String> = repos
            .iter()
            .map(|r| r.path().to_string_lossy().into_owned())
            .collect();
        let cache = GraphCache::default();

        let oldest = cache
            .store(&paths[0], false, &RepoScope::default())
            .await
            .unwrap();
        for path in &paths[1..] {
            let _ = cache
                .store(path, false, &RepoScope::default())
                .await
                .unwrap();
        }

        let after = cache
            .store(&paths[0], false, &RepoScope::default())
            .await
            .unwrap();
        assert!(!Arc::ptr_eq(&oldest, &after), "nothing was ever evicted");
        // The one asked for most recently is still there.
        let newest = cache
            .store(&paths[KEEP], false, &RepoScope::default())
            .await
            .unwrap();
        let newest_again = cache
            .store(&paths[KEEP], false, &RepoScope::default())
            .await
            .unwrap();
        assert!(Arc::ptr_eq(&newest, &newest_again));
    }

    /// A commit made in the terminal has to appear, so a repository that moved is walked again.
    #[tokio::test]
    async fn a_repository_that_moved_is_walked_again_and_its_neighbour_is_not() {
        let one = a_repo();
        let two = a_repo();
        let cache = GraphCache::default();
        let one_path = one.path().to_string_lossy().into_owned();
        let two_path = two.path().to_string_lossy().into_owned();

        cache.forget_if_moved(&one_path, 1).await;
        let held_one = cache
            .store(&one_path, false, &RepoScope::default())
            .await
            .unwrap();
        cache.forget_if_moved(&two_path, 1).await;
        let held_two = cache
            .store(&two_path, false, &RepoScope::default())
            .await
            .unwrap();

        assert!(cache.forget_if_moved(&one_path, 2).await, "refs moved");
        assert!(!Arc::ptr_eq(
            &held_one,
            &cache
                .store(&one_path, false, &RepoScope::default())
                .await
                .unwrap()
        ));
        assert!(Arc::ptr_eq(
            &held_two,
            &cache
                .store(&two_path, false, &RepoScope::default())
                .await
                .unwrap()
        ));
    }

    /// The rows painted in the first frame have to be nameable while the real walk runs.
    ///
    /// They were not: the metadata request asked for the topological store and waited the whole
    /// walk for it, so a large repository showed a column of dots with no messages beside them
    /// for six seconds — which is what the fast first paint exists to avoid.
    #[tokio::test]
    async fn the_quick_walk_answers_without_waiting_for_the_real_one() {
        let repo = a_repo();
        let path = repo.path().to_string_lossy().into_owned();
        let cache = GraphCache::default();

        let quick = cache
            .store(&path, true, &RepoScope::default())
            .await
            .unwrap();
        let slot = cache.slot(&path);
        // Held exactly as the topological walk holds it.
        let held = slot.held.lock().await;

        let again = cache
            .store(&path, true, &RepoScope::default())
            .await
            .unwrap();
        assert!(Arc::ptr_eq(&quick, &again));
        drop(held);
    }

    /// Once the real walk lands it is what the window shows, so it is what a row means.
    #[tokio::test]
    async fn the_real_walk_replaces_the_quick_one() {
        let repo = a_repo();
        let path = repo.path().to_string_lossy().into_owned();
        let cache = GraphCache::default();

        let quick = cache
            .store(&path, true, &RepoScope::default())
            .await
            .unwrap();
        let full = cache
            .store(&path, false, &RepoScope::default())
            .await
            .unwrap();
        assert!(!Arc::ptr_eq(&quick, &full));

        let asked = cache
            .store(&path, true, &RepoScope::default())
            .await
            .unwrap();
        assert!(Arc::ptr_eq(&full, &asked), "a row still meant the old walk");
    }

    /// Coming back to a tab nobody touched must cost nothing.
    #[tokio::test]
    async fn a_repository_that_did_not_move_keeps_its_walk() {
        let repo = a_repo();
        let path = repo.path().to_string_lossy().into_owned();
        let cache = GraphCache::default();

        cache.forget_if_moved(&path, 7).await;
        let first = cache
            .store(&path, false, &RepoScope::default())
            .await
            .unwrap();

        assert!(!cache.forget_if_moved(&path, 7).await, "nothing moved");
        assert!(Arc::ptr_eq(
            &first,
            &cache
                .store(&path, false, &RepoScope::default())
                .await
                .unwrap()
        ));
    }
    /// Narrowing the walk has to walk again.
    ///
    /// The slot is keyed by path and its freshness token is a hash of the refs. Hiding a
    /// branch moves no ref, so without the scope in that check the eye would light up in the
    /// panel and the graph would not change at all — which is exactly how it presented.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_narrower_scope_is_a_different_walk() {
        let repo = a_repo();
        // An orphan branch, so it is the one thing nothing else in the graph reaches.
        repo.git(["checkout", "--quiet", "--orphan", "spike"]);
        repo.git(["rm", "-rf", "--quiet", "--cached", "."]);
        let repo = repo.write("s.txt", "s\n").commit("spike work");
        repo.git(["checkout", "--quiet", "main"]);

        let path = repo.path().to_string_lossy().into_owned();
        let cache = GraphCache::default();
        let hide_spike = RepoScope {
            solo: None,
            hidden: vec!["refs/heads/spike".into()],
        };

        let all = cache
            .store(&path, false, &RepoScope::default())
            .await
            .unwrap();
        let narrowed = cache.store(&path, false, &hide_spike).await.unwrap();
        // And back, which must not be answered out of the narrowed walk still in the slot.
        let again = cache
            .store(&path, false, &RepoScope::default())
            .await
            .unwrap();

        assert_eq!(all.len(), 2, "the base commit and the orphan spike");
        assert_eq!(narrowed.len(), 1, "the spike, which nothing else reaches");
        assert_eq!(again.len(), 2, "widening it again walks again too");
    }

    /// The quick store is answered without the lock, and so needs the same check.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_fast_first_paint_is_not_served_across_a_scope_change() {
        let repo = a_repo();
        repo.git(["checkout", "--quiet", "--orphan", "spike"]);
        repo.git(["rm", "-rf", "--quiet", "--cached", "."]);
        let repo = repo.write("s.txt", "s\n").commit("spike work");
        repo.git(["checkout", "--quiet", "main"]);

        let path = repo.path().to_string_lossy().into_owned();
        let cache = GraphCache::default();

        let quick = cache
            .store(&path, true, &RepoScope::default())
            .await
            .unwrap();
        let narrowed = cache
            .store(
                &path,
                true,
                &RepoScope {
                    solo: Some("refs/heads/main".into()),
                    hidden: vec![],
                },
            )
            .await
            .unwrap();

        assert_eq!(quick.len(), 2);
        assert_eq!(narrowed.len(), 1, "soloing main leaves the base commit");
    }
}

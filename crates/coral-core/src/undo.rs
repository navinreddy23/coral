use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use crate::error::CoralError;
use crate::process::{GitCommand, GitRunner};
use crate::repo::{Head, OpState, RepoLocation};
use crate::status::{Change, StatusEntry};

/// Where every ref pointed at one moment.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RefSnapshot {
    /// Full ref name to object id.
    pub refs: BTreeMap<String, String>,
    /// The branch HEAD was on, or `None` when detached.
    pub head_branch: Option<String>,
    /// What HEAD resolved to. `None` on an unborn branch.
    pub head_oid: Option<String>,
    /// What each branch followed, by its full name. Deleting a branch deletes this with it,
    /// so it is what an undo has to put back beside the ref. Absent from older journals.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub upstreams: BTreeMap<String, Upstream>,
    /// Every `branch.<name>.*` setting, by the branch's full name, as `(key, value)` in the
    /// order git lists them: where it pushes, whether it pulls by rebasing, its description.
    /// Absent from journals written before it, which carry only `upstreams`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub branch_settings: BTreeMap<String, Vec<(String, Option<String>)>>,
    /// What was staged, as a tree, where HEAD had no commit yet: what an undo back to that
    /// moment leaves in the index and the files. Absent wherever HEAD had one, and from
    /// journals written before it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub staged: Option<String>,
}

/// A branch's `branch.<name>.remote` and `branch.<name>.merge`.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Upstream {
    pub remote: String,
    pub merge: String,
}

impl RefSnapshot {
    /// Refs that differ between two snapshots, as `(name, before, after)`. A missing side
    /// means the ref did not exist then.
    #[must_use]
    pub fn diff(&self, other: &Self) -> Vec<(String, Option<String>, Option<String>)> {
        let mut names: Vec<&String> = self.refs.keys().chain(other.refs.keys()).collect();
        names.sort_unstable();
        names.dedup();
        names
            .into_iter()
            .filter_map(|n| {
                let (a, b) = (self.refs.get(n), other.refs.get(n));
                (a != b).then(|| (n.clone(), a.cloned(), b.cloned()))
            })
            .collect()
    }

    // True when the two differ in nothing a step can put back. A branch's settings ride
    // along with its ref; changed on their own they are configuration, which the journal
    // does not keep.
    fn moves_nothing(&self, other: &Self) -> bool {
        self.refs == other.refs
            && self.head_branch == other.head_branch
            && self.head_oid == other.head_oid
            && self.upstreams == other.upstreams
    }

    fn has_settings_for(&self, name: &str) -> bool {
        self.branch_settings.contains_key(name) || self.upstreams.contains_key(name)
    }

    fn without(mut self, names: &[String]) -> Self {
        self.refs.retain(|name, _| !names.contains(name));
        self
    }

    /// The snapshot less the remote-tracking refs, for a step that cannot move them. A fetch
    /// on the timer can land while a commit is made, and the commit's entry carried it: undoing
    /// the commit put the remote's branches back where they were before the fetch.
    #[must_use]
    pub fn without_remote_tracking(mut self) -> Self {
        self.refs
            .retain(|name, _| !name.starts_with("refs/remotes/"));
        self
    }
}

const STASH: &str = "refs/stash";

// The first ref the step would move that is no longer where the journal left it.
//
// A ref that moved outside Coral — a commit in a terminal, another client — makes the whole
// step unsafe, not just that one ref: restoring the rest would leave a half-undone state.
fn moved_since(now: &RefSnapshot, from: &RefSnapshot, target: &RefSnapshot) -> Option<String> {
    from.diff(target)
        .into_iter()
        .find(|(name, expected, _)| now.refs.get(name) != expected.as_ref())
        .map(|(name, _, _)| name)
}

impl RepoLocation {
    // git's word that something the step changes is being changed, or was by a git that
    // stopped. HEAD's and the index's: `checkout` writes the other branch's files and only then
    // fails on them, past where a step is put back, and a rename taken back has made its branch
    // again by then, reflog and all. In a reftable repository the table list's lock is every
    // ref's, and a linked working tree keeps HEAD in a list of its own. Otherwise each ref has
    // its own, the branch HEAD lands on among them, and deleting one takes the packed list's:
    // a branch the undo deletes after its checkout stayed, with the step read as undone. The
    // configuration's, for a step that deletes or brings back a branch: its settings go or come
    // back after the ref has moved.
    fn held_lock(&self, from: &RefSnapshot, target: &RefSnapshot) -> Option<std::path::PathBuf> {
        let changed = from.diff(target);
        let mut locks = vec![
            self.git_path("HEAD.lock"),
            self.git_path("reftable/tables.list.lock"),
            self.common_dir.join("reftable").join("tables.list.lock"),
        ];
        if from.head_branch != target.head_branch || from.head_oid != target.head_oid {
            locks.push(self.git_path("index.lock"));
            // The reset after the checkout moves HEAD, and with it the branch it lands on,
            // which the step may leave alone: a stale lock there failed the undo once done.
            if let Some(branch) = &target.head_branch {
                locks.push(self.common_dir.join(format!("refs/heads/{branch}.lock")));
            }
        }
        for (name, _, then) in &changed {
            locks.push(self.common_dir.join(format!("{name}.lock")));
            if then.is_none() {
                locks.push(self.common_dir.join("packed-refs.lock"));
            }
        }
        let branch_comes_or_goes = changed.iter().any(|(name, now, then)| {
            name.starts_with("refs/heads/") && (now.is_none() || then.is_none())
        });
        if branch_comes_or_goes {
            locks.push(self.common_dir.join("config.lock"));
        }
        locks.into_iter().find(|lock| lock.exists())
    }

    // The two sides of a step as they stand now, or why it cannot be taken from here.
    //
    // Checked here rather than left to `update-ref`, which refuses with its own message:
    // "cannot lock ref 'refs/heads/main': is at <sha> but expected <sha>" says nothing about
    // the step being taken, and the user is looking at an Undo button, not at git.
    async fn step_from_here(
        &self,
        runner: &GitRunner,
        from: &RefSnapshot,
        target: &RefSnapshot,
        label: &str,
        verb: &'static str,
    ) -> Result<(RefSnapshot, RefSnapshot), CoralError> {
        if let Some(lock) = self.held_lock(from, target) {
            return Err(CoralError::Refused {
                label: verb,
                detail: format!(
                    "another git is at work here, or one that stopped left {} behind; delete it \
                     if no git is running",
                    lock.display()
                ),
            });
        }
        let now = self.snapshot_refs(runner).await?;
        let (from, target) = without_refetched(&now, from, target);
        // A symbolic ref follows its target, and snapshots leave them out, as they do the
        // stash; journals written before that still carry them.
        let mut left_out = self.symbolic_refs(runner).await?;
        left_out.push(STASH.to_owned());
        let (from, target) = (from.without(&left_out), target.without(&left_out));
        let from = already_in_place(&now, &from, &target);
        if let Some(name) = moved_since(&now, &from, &target)
            .or_else(|| head_moved(&now, &from, &target))
            .or_else(|| landing_moved(&now, &from, &target))
        {
            return Err(CoralError::Refused {
                label: verb,
                detail: format!(
                    "{name} has moved since {label}; there is nothing safe to {verb} here"
                ),
            });
        }
        if let Some((branch, path)) = self.checked_out_elsewhere(runner, &from, &target).await? {
            return Err(CoralError::Refused {
                label: verb,
                detail: format!(
                    "{branch} is checked out in the working tree at {path}; remove that \
                     working tree first"
                ),
            });
        }
        if let Some((branch, read_as)) = landing_read_as_another(&from, &target) {
            return Err(CoralError::Refused {
                label: verb,
                detail: format!(
                    "git reads a branch named {branch} as {read_as}, not as the branch, and \
                     would move another branch in its place"
                ),
            });
        }
        Ok((from, target))
    }
}

// HEAD moved since the step, when the step would move it or the branch it is on now. A branch
// made here and checked out in a terminal was deleted from under HEAD by the undo of its
// making. A step that touches neither, a tag say, is no business of where HEAD went.
fn head_moved(now: &RefSnapshot, from: &RefSnapshot, target: &RefSnapshot) -> Option<String> {
    let at = |s: &RefSnapshot| (s.head_branch.clone(), s.head_oid.clone());
    if at(now) == at(from) {
        return None;
    }
    let on_now = now
        .head_branch
        .as_ref()
        .map(|branch| format!("refs/heads/{branch}"));
    let moves_it = from
        .diff(target)
        .iter()
        .any(|(name, _, _)| Some(name) == on_now.as_ref());
    (at(target) != at(from) || moves_it).then(|| "HEAD".to_owned())
}

// The names a branch can have that `git checkout` reads as somewhere else whatever comes ahead
// of them: `@` is HEAD and `-` the branch checked out before (git-checkout(1), gitrevisions(7)),
// and `--` the end of the revisions. Going back to one stayed on HEAD's branch or went to that
// other, and the reset after it moved that branch instead.
fn landing_read_as_another<'a>(
    from: &RefSnapshot,
    target: &'a RefSnapshot,
) -> Option<(&'a str, &'static str)> {
    let branch = target.head_branch.as_deref()?;
    if from.head_branch.as_deref() == Some(branch) {
        return None;
    }
    match branch {
        "@" => Some((branch, "HEAD")),
        "-" => Some((branch, "the branch checked out before")),
        "--" => Some((branch, "the end of the revisions")),
        _ => None,
    }
}

// The branch the step puts HEAD back on, when the step itself leaves it alone. Going back to
// it resets it to where HEAD was then, so whatever it gained since, from a fetch or a commit in
// another working tree, was left on no branch at all; one deleted since was read as a folder.
fn landing_moved(now: &RefSnapshot, from: &RefSnapshot, target: &RefSnapshot) -> Option<String> {
    let branch = target.head_branch.as_ref()?;
    if from.head_branch.as_ref() == Some(branch) {
        return None;
    }
    let name = format!("refs/heads/{branch}");
    let stepped = from.diff(target).iter().any(|(moved, _, _)| *moved == name);
    (!stepped && now.refs.get(&name) != target.head_oid.as_ref()).then_some(name)
}

impl RepoLocation {
    // A cherry-pick or revert of several commits that stopped, concluded with a plain commit:
    // that removes CHERRY_PICK_HEAD and leaves the rest of the run in `sequencer/todo`, which
    // git still reads as under way and `--continue` picks onto whatever an undo left. Its
    // first word is what the run does, as `git status` reads it.
    pub(crate) fn run_left(&self) -> Option<&'static str> {
        let todo = std::fs::read(self.git_path("sequencer/todo")).ok()?;
        let word = todo.split(u8::is_ascii_whitespace).next()?;
        match word {
            b"pick" | b"p" => Some("cherry-pick"),
            b"revert" | b"r" => Some("revert"),
            _ => None,
        }
    }
}

fn under_way(state: OpState) -> Option<&'static str> {
    match state {
        OpState::Clean => None,
        OpState::Merge => Some("merge"),
        OpState::Rebase => Some("rebase"),
        OpState::CherryPick => Some("cherry-pick"),
        OpState::Revert => Some("revert"),
        OpState::Bisect => Some("bisect"),
    }
}

// A ref already where the step puts it is that much of the step done, rather than moved since:
// the branch an undo left when deleting it failed on a lock after its checkout made the redo
// refuse for good. HEAD's own branch moved by hand is still caught, by `head_moved`. A branch
// brought back is in place with its settings: made again by hand without them, the undo said
// it was done and what it followed stayed lost. So is HEAD, back where the step found it: a
// rebase that stopped and was aborted in a terminal had every undo after it say HEAD had moved
// since, and the steps under it out of reach.
fn already_in_place(now: &RefSnapshot, from: &RefSnapshot, target: &RefSnapshot) -> RefSnapshot {
    let mut from = from.clone();
    if (&now.head_branch, &now.head_oid) == (&target.head_branch, &target.head_oid) {
        from.head_branch.clone_from(&target.head_branch);
        from.head_oid.clone_from(&target.head_oid);
    }
    for (name, _, then) in from.diff(target) {
        let as_it_was =
            then.is_none() || now.branch_settings.get(&name) == target.branch_settings.get(&name);
        if as_it_was && now.refs.get(&name) == then.as_ref() {
            match then {
                Some(oid) => from.refs.insert(name, oid),
                None => from.refs.remove(&name),
            };
        }
    }
    from
}

// The step without the remote-tracking refs a fetch has moved since it was taken.
//
// What a remote has is not the step's to take back once a later fetch has said otherwise, and
// a fetch on the timer moves those refs every few minutes: undoing a pull was refused every
// time over them. The branch the pull moved still comes back; what the remote has stays as the
// last fetch found it. One nothing has moved since is put back as before.
fn without_refetched(
    now: &RefSnapshot,
    from: &RefSnapshot,
    target: &RefSnapshot,
) -> (RefSnapshot, RefSnapshot) {
    let (mut from, mut target) = (from.clone(), target.clone());
    for (name, expected, _) in from.diff(&target) {
        if name.starts_with("refs/remotes/") && now.refs.get(&name) != expected.as_ref() {
            from.refs.remove(&name);
            target.refs.remove(&name);
        }
    }
    (from, target)
}

// `git diff --raw -z` as pairs of whether the two modes differ, where both sides have the
// file, and its path. Each entry is `:<mode> <mode> <oid> <oid> <status>`, then the path.
fn raw_entries(stdout: &[u8]) -> Vec<(bool, &[u8])> {
    let mut fields = stdout.split(|b| *b == 0);
    let mut entries = Vec::new();
    while let (Some(meta), Some(path)) = (fields.next(), fields.next()) {
        let meta = String::from_utf8_lossy(meta);
        let mut words = meta.trim_start_matches(':').split(' ');
        let (old, new) = (words.next().unwrap_or(""), words.next().unwrap_or(""));
        let both = old != "000000" && new != "000000";
        entries.push((both && old != new, path));
    }
    entries
}

// Whether a file the commit has and an untracked path are one place on disk, or one holds the
// other. `reset --hard` writes a file over a folder of untracked files, and a folder over an
// untracked file, as readily as a file over a file. Where `core.ignorecase` says the disk
// does not tell `README.MD` from `README.md`, neither does this.
fn same_place(tracked: &[u8], untracked: &[u8], fold_case: bool) -> bool {
    let untracked = untracked.strip_suffix(b"/").unwrap_or(untracked);
    same_name(tracked, untracked, fold_case)
        || inside(tracked, untracked, fold_case)
        || inside(untracked, tracked, fold_case)
}

// Compared where they lie rather than copied: this runs for every pair of a tree's paths and
// the untracked ones, and copying both put seconds on an undo in a large tree.
fn same_name(a: &[u8], b: &[u8], fold_case: bool) -> bool {
    if fold_case {
        a.eq_ignore_ascii_case(b)
    } else {
        a == b
    }
}

// A tree part way through a rebase or a bisect shows as detached, but the branch is still its:
// the rebase writes it at the end, and git's own `branch -f` refuses to move it meanwhile. So
// are the branches an `--update-refs` rebase will move as it ends, which
// `rebase-merge/update-refs` lists as a name and two commits each.
fn being_worked_on(admin: &Path) -> Vec<String> {
    let read = |name: &str| std::fs::read_to_string(admin.join(name)).ok();
    let rebased = read("rebase-merge/head-name").or_else(|| read("rebase-apply/head-name"));
    let Some(name) = rebased else {
        // The branch the bisect started on, or a commit when it started detached.
        return read("BISECT_START")
            .map(|name| name.trim().to_owned())
            .into_iter()
            .collect();
    };
    let updated = read("rebase-merge/update-refs").unwrap_or_default();
    std::iter::once(name.trim())
        .chain(updated.lines().step_by(3))
        .filter_map(|name| name.strip_prefix("refs/heads/").map(str::to_owned))
        .collect()
}

// What is on disk where a commit puts a file.
enum Spot {
    Free,
    Taken,
    // A folder, holding whatever it holds.
    Folder,
    // Something other than a folder where one of the file's folders goes: the name, as the
    // first so many bytes of the path.
    Blocked(usize),
}

// The folders of a ref's name below its namespace: `refs/heads/a` and `refs/heads/a/b` of
// `refs/heads/a/b/c`.
fn folders_of(name: &str) -> Vec<&str> {
    name.match_indices('/')
        .skip(2)
        .map(|(at, _)| &name[..at])
        .collect()
}

// Whether one ref stands where a folder of the other's name has to go.
fn in_the_way(one: &str, other: &str) -> bool {
    let under = |a: &str, b: &str| a.strip_prefix(b).is_some_and(|rest| rest.starts_with('/'));
    under(one, other) || under(other, one)
}

// The error for a ref move that failed after deleting refs and could not put them back: each
// is named with the commit it was at, which nothing else now holds the way back to.
fn lost(failed: &CoralError, gone: &[&Move]) -> CoralError {
    let named: Vec<String> = gone
        .iter()
        .filter_map(|(name, now, _)| now.as_ref().map(|oid| format!("{name} {oid}")))
        .collect();
    CoralError::Refused {
        label: "move the refs back",
        detail: format!(
            "{failed}. Putting back what was deleted first failed too, so these are gone: {}. \
             `git update-ref <name> <commit>` makes each again",
            named.join(", ")
        ),
    }
}

fn spot(root: &std::path::Path, path: &[u8]) -> Spot {
    let mut at = root.to_path_buf();
    let mut end = 0;
    for part in path.split(|b| *b == b'/') {
        end += part.len();
        at.push(on_disk(part));
        match std::fs::symlink_metadata(&at) {
            Err(_) => return Spot::Free,
            Ok(meta) if end == path.len() && meta.is_dir() => return Spot::Folder,
            Ok(_) if end == path.len() => return Spot::Taken,
            Ok(meta) if !meta.is_dir() => return Spot::Blocked(end),
            Ok(_) => end += 1,
        }
    }
    Spot::Free
}

// A name as git gives it, as the disk names it. A unix name is bytes, and one that is not
// UTF-8, read as text, named another file; git for Windows writes its names in UTF-8.
#[cfg(unix)]
fn on_disk(name: &[u8]) -> std::ffi::OsString {
    use std::os::unix::ffi::OsStrExt;
    std::ffi::OsStr::from_bytes(name).to_os_string()
}

#[cfg(not(unix))]
fn on_disk(name: &[u8]) -> std::ffi::OsString {
    String::from_utf8_lossy(name).into_owned().into()
}

// Put before the command of every checkout, `read-tree` and reset an undo runs. With
// `submodule.recurse` set, git takes each of those into the submodules too, forcing their
// files to the recorded commit over whatever edits they hold. See git-config(1),
// "submodule.recurse". The undo moves a submodule's commit in the index alone.
const ONLY_HERE: [&str; 2] = ["-c", "submodule.recurse=false"];

// The two modes of a `diff-index --raw` line, ":<tree mode> <index mode> ...".
fn raw_modes(meta: &[u8]) -> (&[u8], &[u8]) {
    let mut parts = meta
        .strip_prefix(b":")
        .unwrap_or(meta)
        .split(|b| *b == b' ');
    (
        parts.next().unwrap_or_default(),
        parts.next().unwrap_or_default(),
    )
}

// The submodules in the index a tree puts a file in place of, at their path, a folder above it
// or inside it, read from `diff-index --cached -z <tree>`, which gives the tree's mode first.
fn covered_submodules(raw: &[u8]) -> Vec<&[u8]> {
    let fields: Vec<&[u8]> = raw.split(|b| *b == 0).collect();
    let (pairs, _) = fields.as_chunks::<2>();
    let files: Vec<&[u8]> = pairs
        .iter()
        .filter(|[meta, _]| matches!(raw_modes(meta).0, b"100644" | b"100755" | b"120000"))
        .map(|[_, path]| *path)
        .collect();
    pairs
        .iter()
        .filter(|[meta, _]| {
            let (tree, index) = raw_modes(meta);
            index == b"160000" && tree != b"160000"
        })
        .map(|[_, path]| *path)
        .filter(|path| {
            files
                .iter()
                .any(|file| path == file || inside(path, file, false) || inside(file, path, false))
        })
        .collect()
}

fn file_in_the_way(label: &'static str) -> CoralError {
    CoralError::Refused {
        label,
        detail: "a file git does not track is where this puts one back; move it or commit it \
                 first"
            .to_owned(),
    }
}

fn staged_file_in_the_way(label: &'static str) -> CoralError {
    CoralError::Refused {
        label,
        detail: "a file staged and in no commit is in the way of a file or folder this puts back \
                 or takes away; commit or stash it first"
            .to_owned(),
    }
}

// Whether `path` is somewhere under the folder `folder`.
fn inside(path: &[u8], folder: &[u8], fold_case: bool) -> bool {
    path.len() > folder.len()
        && path[folder.len()] == b'/'
        && same_name(&path[..folder.len()], folder, fold_case)
}

// A pathspec that matches `path` and nothing else, whatever characters it holds.
fn literal(path: &[u8]) -> std::ffi::OsString {
    let mut spec = std::ffi::OsString::from(":(literal)");
    spec.push(on_disk(path));
    spec
}

// Which copy of the tracked files a comparison is about.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Worktree,
    Index,
}

/// How the working copy comes back when the refs do.
///
/// Restoring refs is only half of an undo. The other half is what happens to the files, and
/// the right answer depends on what is being undone. Reversing a merge or a rebase means the
/// worktree must match the commit that comes back, because the files on disk belong to the
/// operation being taken away. Reversing a *commit* means the opposite: the work is the point,
/// and matching the parent commit would delete it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Restore {
    /// Make the files match the commit being restored. The default, and what every operation
    /// that rewrites history needs.
    #[default]
    Worktree,
    /// Move the refs and leave the files alone, so what the operation recorded comes back
    /// staged and uncommitted. `git reset --soft`, and the only safe way to undo a commit.
    KeepChanges,
    /// Move the refs and the index and leave the files, so the difference comes back as
    /// unstaged changes. `git reset --mixed`, for redoing a mixed reset.
    KeepWorktree,
}

// A ref, where it is now and where the step puts it; `None` is no ref.
type Move = (String, Option<String>, Option<String>);

// How the files follow HEAD back, chosen once a step is known to lose nothing: a reset in one
// of git's three modes, or `Carry` from the commit the index describes, which a `Worktree`
// restore takes when other files hold work of their own.
#[derive(Debug)]
enum Files {
    Hard,
    Soft,
    Mixed,
    Carry { from: String },
}

impl Restore {
    /// How a reset left the files, which is how a redo of it has to leave them.
    #[must_use]
    pub const fn after_reset(mode: crate::ops::ResetMode) -> Self {
        match mode {
            crate::ops::ResetMode::Hard => Self::Worktree,
            crate::ops::ResetMode::Soft => Self::KeepChanges,
            crate::ops::ResetMode::Mixed => Self::KeepWorktree,
        }
    }
}

/// One reversible operation.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct JournalEntry {
    /// What the user did, for the undo tooltip.
    pub label: String,
    pub before: RefSnapshot,
    pub after: RefSnapshot,
    /// Seconds since the epoch.
    pub at: i64,
    /// Absent in a journal written before this existed, which is every entry that wants the
    /// default anyway.
    #[serde(default)]
    pub restore: Restore,
    /// How a redo leaves the files: as the operation itself left them. A commit is redone by
    /// matching them to it, and so is anything absent here.
    #[serde(default)]
    pub redo: Restore,
    /// Whether it left a merge, rebase, cherry-pick or revert stopped part way.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub left_open: bool,
}

impl JournalEntry {
    // A fetch on the timer can move the remote's branches between two steps, and a step taken
    // at a stop is journaled without them, so those are left out of the comparison. So are
    // the branches' settings, which an editor can write at the stop.
    fn leads_to(&self, next: &RefSnapshot) -> bool {
        let refs_of = |snapshot: &RefSnapshot| RefSnapshot {
            branch_settings: BTreeMap::new(),
            staged: None,
            ..snapshot.clone().without_remote_tracking()
        };
        refs_of(&self.after) == refs_of(next)
    }

    fn moved_local_refs(&self) -> Vec<String> {
        let before = self.before.clone().without_remote_tracking();
        let after = self.after.clone().without_remote_tracking();
        before
            .diff(&after)
            .into_iter()
            .map(|(name, _, _)| name)
            .collect()
    }
}

/// A bounded, persisted history of ref-changing operations.
///
/// Only refs are journaled, so only what moved a ref can be stepped back. A discard moves no
/// ref and keeps nothing: the window says so before doing it. A worktree that has moved on
/// since the operation makes an undo unsafe, and [`RepoLocation::restore_refs`] refuses rather
/// than overwriting the user's work.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Journal {
    pub entries: Vec<JournalEntry>,
    /// How many entries from the end have been undone and can be redone.
    pub undone: usize,
}

// Kept small deliberately: this is an undo stack, not an audit log, and it is rewritten on
// every operation.
const MAX_ENTRIES: usize = 50;

impl Journal {
    /// Where the journal lives for a repository. Inside the git dir, so it travels with the
    /// repository but is never committed.
    #[must_use]
    pub fn path(loc: &RepoLocation) -> PathBuf {
        loc.git_dir.join("coral").join("journal.json")
    }

    /// Reads the journal, treating any unreadable or malformed file as empty.
    ///
    /// A corrupt undo stack must never stop the application from opening a repository.
    #[must_use]
    pub fn load(loc: &RepoLocation) -> Self {
        std::fs::read(Self::path(loc))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    /// Writes the journal.
    ///
    /// # Errors
    /// [`CoralError::Io`] if the file cannot be written.
    pub fn save(&self, loc: &RepoLocation) -> Result<(), CoralError> {
        let path = Self::path(loc);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let json = serde_json::to_vec_pretty(self).map_err(|e| CoralError::Protocol {
            label: "journal",
            detail: e.to_string(),
        })?;
        std::fs::write(path, json)?;
        Ok(())
    }

    /// Records an operation, discarding anything that had been undone.
    ///
    /// Doing something new after undoing abandons the redo stack, which is what every editor
    /// does and what users expect.
    pub fn record(&mut self, entry: JournalEntry) {
        // Saturating: a journal edited by hand can claim more undone than it holds.
        self.entries
            .truncate(self.entries.len().saturating_sub(self.undone));
        self.undone = 0;
        let Some(entry) = self.finishing(entry) else {
            return;
        };
        self.entries.push(entry);
        if self.entries.len() > MAX_ENTRIES {
            self.entries.remove(0);
        }
    }

    // A rebase that stops is journaled as its start, each step at the stop, and the Continue
    // that ends it. Undone one at a time, the first undo put the branch back and left HEAD
    // detached on the rewritten commit with no rebase in progress, so the whole of it is folded
    // into one entry. Only that exact shape is: HEAD taken off one branch, steps at the stop
    // that move no local ref, and HEAD put back on that branch moving nothing but branches —
    // with `rebase.updateRefs` or `--update-refs`, those inside the range move as it finishes.
    // Anything more — a stash, a branch or a tag made at the stop, an autostash git could not
    // put back — stays its own entry, since undoing the rebase must not take it away. The remote's
    // branches are left out of the comparison and of the folded entry alike, so a fetch at the
    // stop is neither undone nor in the way. `None` when the whole came to nothing, as an
    // abort does.
    fn finishing(&mut self, entry: JournalEntry) -> Option<JournalEntry> {
        if let Some(start) = self.aborted_from(&entry) {
            self.entries.truncate(start);
            return None;
        }
        let Some(branch) = entry.after.head_branch.clone() else {
            return Some(entry);
        };
        if entry.left_open
            || entry.before.head_branch.is_some()
            || entry
                .moved_local_refs()
                .iter()
                .any(|name| !name.starts_with("refs/heads/"))
        {
            return Some(entry);
        }
        let mut reached = entry.before.clone();
        let mut at = self.entries.len();
        let start = loop {
            let Some(open) = at.checked_sub(1).and_then(|i| self.entries.get(i)) else {
                return Some(entry);
            };
            if !open.left_open || !open.leads_to(&reached) || !open.moved_local_refs().is_empty() {
                return Some(entry);
            }
            at -= 1;
            match (&open.before.head_branch, &open.after.head_branch) {
                (None, None) => reached = open.before.clone(),
                (Some(from), None) if *from == branch => break at,
                _ => return Some(entry),
            }
        };
        let opened = self.entries.remove(start);
        self.entries.truncate(start);
        let before = opened.before.without_remote_tracking();
        let after = entry.after.clone().without_remote_tracking();
        (!before.moves_nothing(&after)).then_some(JournalEntry {
            label: opened.label,
            before,
            after,
            restore: opened.restore,
            ..entry
        })
    }

    // Where an operation that stopped on its branch, as `git am` does, and was aborted there
    // began: the abort took back exactly what the stops had moved, and undoing it brought the
    // patches back with no `git am` under way, so they all come to nothing. Carried on past a
    // stop and stopped again, it is a chain of entries each left open, and the abort leads back
    // to where the first began.
    fn aborted_from(&self, entry: &JournalEntry) -> Option<usize> {
        if entry.left_open {
            return None;
        }
        let mut reached = &entry.before;
        for (at, open) in self.entries.iter().enumerate().rev() {
            if !open.left_open || !open.leads_to(reached) {
                return None;
            }
            if entry.leads_to(&open.before) {
                return Some(at);
            }
            reached = &open.before;
        }
        None
    }

    /// The entry `undo` would reverse.
    #[must_use]
    pub fn undoable(&self) -> Option<&JournalEntry> {
        self.entries
            .len()
            .checked_sub(self.undone + 1)
            .and_then(|i| self.entries.get(i))
    }

    /// The entry `redo` would replay.
    #[must_use]
    pub fn redoable(&self) -> Option<&JournalEntry> {
        (self.undone > 0)
            .then(|| self.entries.len().checked_sub(self.undone))
            .flatten()
            .and_then(|i| self.entries.get(i))
    }
}

// The refs `for-each-ref` listed, and the upstreams of those that have one.
fn refs_listed(stdout: &[u8]) -> (BTreeMap<String, String>, BTreeMap<String, Upstream>) {
    let mut refs = BTreeMap::new();
    let mut upstreams = BTreeMap::new();
    for line in stdout.split(|b| *b == b'\n').filter(|l| !l.is_empty()) {
        let text = String::from_utf8_lossy(line);
        let mut fields = text.split('\0');
        let (Some(name), Some(oid), Some(symref)) = (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        // `refs/remotes/origin/HEAD` names `origin/main` and moves whenever it does. Kept, it
        // was put back too, through to `origin/main`, and the undo failed on the lock. The
        // stash list is the reflog of `refs/stash`: putting that ref back deleted the whole
        // list with it, so a stash is taken back by popping it, never by Undo.
        if !symref.is_empty() || name == STASH {
            continue;
        }
        refs.insert(name.to_owned(), oid.to_owned());
        if let (Some(remote), Some(merge)) = (fields.next(), fields.next())
            && !remote.is_empty()
            && !merge.is_empty()
        {
            let (remote, merge) = (remote.to_owned(), merge.to_owned());
            upstreams.insert(name.to_owned(), Upstream { remote, merge });
        }
    }
    (refs, upstreams)
}

// Reads `git config --null --get-regexp ^branch\.`: records end in NUL, the key is split from
// its value by a newline, and a key with no value at all (a bare `rebase`) has no newline.
// A branch name may hold dots, so the setting is what follows the last one.
fn parse_branch_settings(stdout: &[u8]) -> BTreeMap<String, Vec<(String, Option<String>)>> {
    let mut out: BTreeMap<String, Vec<(String, Option<String>)>> = BTreeMap::new();
    for record in stdout.split(|b| *b == 0).filter(|r| !r.is_empty()) {
        let text = String::from_utf8_lossy(record);
        let (key, value) = match text.split_once('\n') {
            Some((key, value)) => (key, Some(value.to_owned())),
            None => (text.as_ref(), None),
        };
        let Some((branch, setting)) = key
            .strip_prefix("branch.")
            .and_then(|rest| rest.rsplit_once('.'))
        else {
            continue;
        };
        out.entry(format!("refs/heads/{branch}"))
            .or_default()
            .push((setting.to_owned(), value));
    }
    out
}

impl RepoLocation {
    /// Captures every ref and where HEAD points.
    ///
    /// # Errors
    /// Propagates git failures.
    pub async fn snapshot_refs(&self, runner: &GitRunner) -> Result<RefSnapshot, CoralError> {
        let out = runner
            .output(
                GitCommand::read("for-each-ref", self.display_path())
                    .arg("for-each-ref")
                    .arg(
                        "--format=%(refname)%00%(objectname)%00%(symref)%00\
                         %(upstream:remotename)%00%(upstream:remoteref)",
                    ),
            )
            .await?;
        let (refs, upstreams) = refs_listed(&out.stdout);
        let (head_branch, head_oid, staged) = match self.head(runner).await? {
            Head::Branch { name } => (Some(name), self.rev_parse(runner, "HEAD").await.ok(), None),
            Head::Detached { oid } => (None, Some(oid), None),
            Head::Unborn { name } => (Some(name), None, self.staged_tree(runner).await),
        };
        Ok(RefSnapshot {
            refs,
            head_branch,
            head_oid,
            staged,
            upstreams,
            branch_settings: self.branch_settings(runner).await?,
        })
    }

    // Every `branch.<name>.*` in the repository's own config, by the branch's full name.
    async fn branch_settings(
        &self,
        runner: &GitRunner,
    ) -> Result<BTreeMap<String, Vec<(String, Option<String>)>>, CoralError> {
        let cmd = GitCommand::read("config", self.display_path()).args([
            "config",
            "--local",
            "--null",
            "--get-regexp",
            r"^branch\.",
        ]);
        // 1 is "no such key": a repository whose branches carry no settings.
        let out = runner.output_allowing(cmd, &[1]).await?;
        Ok(parse_branch_settings(&out.stdout))
    }

    // A branch's settings go with it: forgotten with a branch the step deletes, put back with
    // one it brings back.
    async fn settle_branch(
        &self,
        runner: &GitRunner,
        name: &str,
        now: Option<&str>,
        then: Option<&str>,
        target: &RefSnapshot,
    ) {
        match (now, then) {
            // A branch with no commit yet keeps its settings, as a clone of an empty
            // repository's does: undoing the first commit took its upstream with the ref.
            (_, None) if !target.has_settings_for(name) => self.forget_branch(runner, name).await,
            (None, Some(_)) => self.follow_again(runner, name, target).await,
            _ => {}
        }
    }

    // Puts back what a branch brought back by an undo followed.
    //
    // Best effort: the ref is what an undo is for, and a branch that comes back following
    // nothing is where every undo of a deletion left it before this.
    async fn follow_again(&self, runner: &GitRunner, name: &str, target: &RefSnapshot) {
        let Some(branch) = name.strip_prefix("refs/heads/") else {
            return;
        };
        let settings: Vec<(String, Option<String>)> = match target.branch_settings.get(name) {
            Some(settings) => settings.clone(),
            None => target
                .upstreams
                .get(name)
                .map(|up| {
                    vec![
                        ("remote".to_owned(), Some(up.remote.clone())),
                        ("merge".to_owned(), Some(up.merge.clone())),
                    ]
                })
                .unwrap_or_default(),
        };
        if settings.is_empty() {
            return;
        }
        // In their place, not beside them: a branch whose settings outlived its ref, as an
        // unborn one's do, had each of them twice once its first commit was redone.
        self.forget_branch(runner, name).await;
        for (key, value) in settings {
            // `--add`, because a key may hold several values (a merge of two branches does).
            let cmd = GitCommand::write("config", self.display_path())
                .args(["config", "--local", "--add"])
                .arg(format!("branch.{branch}.{key}"))
                .arg(value.unwrap_or_else(|| "true".to_owned()));
            if let Err(e) = runner.output(cmd).await {
                tracing::warn!(error = %e, branch, "could not put back a setting of the branch");
            }
        }
    }

    // Clears a branch's settings once a step has deleted it, as `git branch -D` does, so a
    // later branch of the same name does not quietly follow what this one did.
    async fn forget_branch(&self, runner: &GitRunner, name: &str) {
        let Some(branch) = name.strip_prefix("refs/heads/") else {
            return;
        };
        let cmd = GitCommand::write("config", self.display_path())
            .args(["config", "--remove-section"])
            .arg(format!("branch.{branch}"));
        // Exits 128 when there is no such section, which is the usual case.
        let _ = runner.output_allowing(cmd, &[128]).await;
    }

    // A branch the step would move or delete that another working tree has checked out, and
    // that tree's path.
    //
    // `update-ref` moves a branch wherever it is checked out, unlike `git branch`, so without
    // this an undo in one tree pulled the branch out from under another.
    async fn checked_out_elsewhere(
        &self,
        runner: &GitRunner,
        from: &RefSnapshot,
        target: &RefSnapshot,
    ) -> Result<Option<(String, String)>, CoralError> {
        let mut moving: Vec<String> = from
            .diff(target)
            .into_iter()
            .filter_map(|(name, _, _)| name.strip_prefix("refs/heads/").map(str::to_owned))
            .collect();
        // So does the branch HEAD goes back to, which git will not check out where another
        // tree has it: the refs had moved by the time it said so.
        if let Some(branch) = &target.head_branch
            && from.head_branch.as_ref() != Some(branch)
        {
            moving.push(branch.clone());
        }
        if moving.is_empty() {
            return Ok(None);
        }
        let here = match self.head(runner).await? {
            Head::Branch { name } | Head::Unborn { name } => Some(name),
            Head::Detached { .. } => None,
        };
        let held = |b: &String| moving.contains(b) && here.as_deref() != Some(b.as_str());
        let trees = self.worktrees(runner).await?;
        for tree in &trees {
            if let Some(branch) = tree.branch.as_ref().filter(|b| held(b)) {
                return Ok(Some((branch.clone(), tree.path.clone())));
            }
        }
        let main = trees
            .iter()
            .find(|t| t.main && !t.bare)
            .map(|t| t.path.as_str());
        for (admin, path) in self.trees_at_work(main) {
            if let Some(branch) = being_worked_on(&admin).into_iter().find(|b| held(b)) {
                return Ok(Some((branch, path)));
            }
        }
        Ok(None)
    }

    // Every working tree's own git directory, with where its files are. Read where git keeps
    // them rather than opened at the path listed: a tree moved with `mv` still works, and is
    // still listed where it was. This tree's is among them, and holds nothing by now: a step
    // is refused while an operation of its own is under way.
    fn trees_at_work(&self, main: Option<&str>) -> Vec<(PathBuf, String)> {
        let mut trees: Vec<(PathBuf, String)> = main
            .map(|path| (self.common_dir.clone(), path.to_owned()))
            .into_iter()
            .collect();
        let linked = std::fs::read_dir(self.common_dir.join("worktrees"));
        for admin in linked.into_iter().flatten().flatten().map(|e| e.path()) {
            let Ok(gitdir) = std::fs::read(admin.join("gitdir")) else {
                continue;
            };
            let gitdir = gitdir.trim_ascii_end();
            let files = gitdir.strip_suffix(b"/.git").unwrap_or(gitdir);
            trees.push((admin, String::from_utf8_lossy(files).into_owned()));
        }
        trees
    }

    /// Restores refs to a snapshot.
    ///
    /// Refuses when the worktree has changes that the restore would overwrite, because moving
    /// refs underneath uncommitted work silently changes what those changes mean.
    ///
    /// `label` is the step being taken, and it is the caller's because this serves both
    /// directions: a redo stopped by the guard used to report "cannot undo", which names a
    /// button the user did not press.
    ///
    /// # Errors
    /// [`CoralError::Refused`] if the worktree would lose work; otherwise propagates git
    /// failures.
    pub async fn restore_refs(
        &self,
        runner: &GitRunner,
        target: &RefSnapshot,
        from: &RefSnapshot,
        restore: Restore,
        label: &'static str,
    ) -> Result<(), CoralError> {
        self.restore_refs_following(runner, target, from, restore, false, label)
            .await
    }

    // `follow` is for redoing a commit: its files come back with it where nothing of the
    // user's is in their way, as `git checkout` brings them, rather than staying as they are.
    async fn restore_refs_following(
        &self,
        runner: &GitRunner,
        target: &RefSnapshot,
        from: &RefSnapshot,
        restore: Restore,
        follow: bool,
        label: &'static str,
    ) -> Result<(), CoralError> {
        // A step that leaves HEAD on the same branch at the same commit puts refs back and
        // nothing else: the files describe that commit before and after. Restoring a deleted
        // branch nobody had checked out was refused over work it never touches. Not while an
        // operation is under way, whose conflicts the worktree holds.
        let head_stays = target.head_branch == from.head_branch
            && target.head_oid == from.head_oid
            && self.op_state() == OpState::Clean;
        let files = if head_stays {
            None
        } else {
            Some(
                self.files_for(runner, target, from, restore, follow, label)
                    .await?,
            )
        };

        // `diff` is called on the current state, so the second side is where to end up.
        let mut moves = from.diff(target);
        // The branch HEAD leaves for another commit goes once HEAD has left it. Gone first, the
        // checkout began from a HEAD naming nothing, where git reads every file the index holds
        // as a change; moved first, from its other commit with this one's files staged, which
        // git refused over every file the two differ in. Not for a rename, whose new name may
        // stand where the old one's directory has to go, and whose files are the same before
        // and after.
        let left = match (&files, &from.head_branch) {
            (Some(_), Some(branch)) => {
                let name = format!("refs/heads/{branch}");
                let leaves = target.head_branch.as_ref() != Some(branch);
                moves
                    .iter()
                    .position(|(n, now, then)| {
                        *n == name
                            && match then {
                                None => *now != target.head_oid,
                                Some(_) => leaves,
                            }
                    })
                    .map(|at| moves.remove(at))
            }
            _ => None,
        };
        self.room_for(runner, &moves, label).await?;
        self.move_refs(runner, &moves).await?;
        if let Some(files) = files
            && let Err(e) = self.put_head_back(runner, target, from, files).await
        {
            // The refs go back, so the step is undone whole or not at all and can be tried
            // again: left moved, every undo after it said they had moved since. Only while
            // HEAD is still where it was, which a failed checkout or reset leaves it.
            if self.head_is(runner, from).await {
                let back: Vec<Move> = moves
                    .iter()
                    .map(|(name, now, then)| (name.clone(), then.clone(), now.clone()))
                    .collect();
                let _ = self.move_refs(runner, &back).await;
            } else if self.head_is(runner, target).await {
                // HEAD went where the step puts it, so the step is taken and the rest of it
                // goes too: the branch it left stayed, and the redo said it had moved since.
                let _ = self.finish_refs(runner, moves, left, target).await;
            }
            return Err(e);
        }
        self.finish_refs(runner, moves, left, target).await
    }

    // What follows the files: the branch HEAD left goes, and each branch moved is settled.
    async fn finish_refs(
        &self,
        runner: &GitRunner,
        mut moves: Vec<Move>,
        left: Option<Move>,
        target: &RefSnapshot,
    ) -> Result<(), CoralError> {
        if let Some(gone) = left {
            self.move_refs(runner, std::slice::from_ref(&gone)).await?;
            moves.push(gone);
        }
        for (name, now, then) in moves {
            self.settle_branch(runner, &name, now.as_deref(), then.as_deref(), target)
                .await;
        }
        Ok(())
    }

    // Whether HEAD is on the branch, or at the commit, `snapshot` had it.
    async fn head_is(&self, runner: &GitRunner, snapshot: &RefSnapshot) -> bool {
        match self.head(runner).await {
            Ok(Head::Branch { name } | Head::Unborn { name }) => {
                snapshot.head_branch.as_deref() == Some(name.as_str())
            }
            Ok(Head::Detached { oid }) => {
                snapshot.head_branch.is_none() && snapshot.head_oid.as_deref() == Some(oid.as_str())
            }
            Err(_) => false,
        }
    }

    // Moves the refs in two transactions, each whole or not at all: the deletions, then the
    // rest. One would not do, as undoing a rename of `foo` to `foo/bar` makes `foo` again,
    // which git refuses while `foo/bar` stands where its directory has to go, even when the
    // same transaction deletes it. When the second fails, as on a `foo/x` made since, the
    // first is put back: deleted one at a time, undoing a rename lost both names.
    async fn move_refs(&self, runner: &GitRunner, moves: &[Move]) -> Result<(), CoralError> {
        let (gone, kept): (Vec<&Move>, Vec<&Move>) =
            moves.iter().partition(|(_, _, then)| then.is_none());
        self.ref_transaction(runner, &gone).await?;
        if let Err(e) = self.ref_transaction(runner, &kept).await {
            let back: Vec<Move> = gone
                .iter()
                .map(|(name, now, then)| (name.clone(), then.clone(), now.clone()))
                .collect();
            if self
                .ref_transaction(runner, &back.iter().collect::<Vec<_>>())
                .await
                .is_err()
            {
                return Err(lost(&e, &gone));
            }
            return Err(e);
        }
        Ok(())
    }

    // Refuses, before anything moves, a ref to be made where one that stays stands in its way:
    // a `foo/x` made since beside the `foo` to come back, or the other way round. Found by the
    // second of `move_refs`'s transactions, the first had deleted what the step made, and what
    // it made again had lost its reflog.
    async fn room_for(
        &self,
        runner: &GitRunner,
        moves: &[Move],
        label: &'static str,
    ) -> Result<(), CoralError> {
        let made: Vec<&str> = moves
            .iter()
            .filter(|(_, now, then)| now.is_none() && then.is_some())
            .map(|(name, ..)| name.as_str())
            .collect();
        if made.is_empty() {
            return Ok(());
        }
        let going: Vec<&str> = moves
            .iter()
            .filter(|(.., then)| then.is_none())
            .map(|(name, ..)| name.as_str())
            .collect();
        // A name matches itself and what is under it, so each folder of each name is asked too.
        let mut cmd = GitCommand::read("for-each-ref", self.display_path())
            .args(["for-each-ref", "--format=%(refname)"]);
        for name in &made {
            cmd = cmd.arg(*name).args(folders_of(name));
        }
        let out = runner.output(cmd).await?;
        let listed = String::from_utf8_lossy(&out.stdout);
        for stays in listed.lines().filter(|r| !going.contains(r)) {
            if let Some(name) = made.iter().find(|name| in_the_way(stays, name)) {
                return Err(CoralError::Refused {
                    label,
                    detail: format!(
                        "{stays} stands where {name} goes back; rename or delete it, then try again"
                    ),
                });
            }
        }
        Ok(())
    }

    // Each ref is moved only from where it was read. See git-update-ref(1), "--stdin".
    async fn ref_transaction(&self, runner: &GitRunner, moves: &[&Move]) -> Result<(), CoralError> {
        let script: String = moves
            .iter()
            .filter_map(|(name, now, then)| match (now, then) {
                (Some(now), Some(then)) => Some(format!("update {name} {then} {now}\n")),
                (None, Some(then)) => Some(format!("create {name} {then}\n")),
                (Some(now), None) => Some(format!("delete {name} {now}\n")),
                (None, None) => None,
            })
            .collect();
        if script.is_empty() {
            return Ok(());
        }
        runner
            .output(
                GitCommand::write("update-ref", self.display_path())
                    .args(["update-ref", "--stdin"])
                    .stdin_bytes(script.into_bytes()),
            )
            .await
            .map(|_| ())
    }

    // How the files come back for a step that moves HEAD, once it is known to lose nothing.
    async fn files_for(
        &self,
        runner: &GitRunner,
        target: &RefSnapshot,
        from: &RefSnapshot,
        restore: Restore,
        follow: bool,
        label: &'static str,
    ) -> Result<Files, CoralError> {
        // Before the first commit there is no commit to write the files from: HEAD comes back
        // naming a branch. A commit undone there keeps its change staged, as any commit undone
        // does; refused, it said "commit or stash them first", and git stashes nothing before
        // a first commit. A step that brought a commit's files there, a pull into a new
        // repository or a checkout from an orphan branch, goes back to what was staged then:
        // its files stayed staged, for the next commit to take. Not to nothing: what was
        // staged before it, as `checkout --orphan` leaves every file, was taken off the disk.
        // A journal that did not record it keeps them all.
        if target.head_oid.is_none() {
            return match (&from.head_oid, &target.staged, restore) {
                (Some(was), Some(staged), Restore::Worktree) => {
                    self.taken_back(runner, was, staged, label).await
                }
                _ => Ok(Files::Soft),
            };
        }
        // Files that already hold where this lands are written by neither reset, and the hard
        // one leaves the index matching them too: soft, a commit redone after its change was
        // unstaged came back with that change staged against itself.
        // Not on an undo: right after a commit the index holds it, so a file put back by hand
        // made the files "hold" the parent, and the reset was hard over the staged change.
        let restore = if restore == Restore::KeepChanges
            && follow
            && self.already_holds(runner, target).await?
        {
            Restore::Worktree
        } else {
            restore
        };
        // Only asked of a restore that will touch the files. Keeping the changes overwrites
        // nothing, so refusing over a dirty worktree there would refuse the one case where
        // undoing is always safe.
        match restore {
            Restore::Worktree => self.nothing_in_the_way(runner, target, from, label).await,
            Restore::KeepChanges if follow => {
                self.carried_forward(runner, target, from, label).await
            }
            Restore::KeepChanges => Ok(Files::Soft),
            Restore::KeepWorktree => {
                self.no_staged_version_alone(runner, label).await?;
                Ok(Files::Mixed)
            }
        }
    }

    // A commit redone where its files cannot be carried is not redone at all. A soft reset
    // stood in for it, and left a change discarded since staged against the commit, in
    // reverse, for the next commit to take back out.
    async fn carried_forward(
        &self,
        runner: &GitRunner,
        target: &RefSnapshot,
        from: &RefSnapshot,
        label: &'static str,
    ) -> Result<Files, CoralError> {
        match self.carries(runner, target, from).await? {
            Some(from) => {
                if self
                    .staged_in_the_way(runner, &from, target.head_oid.as_deref())
                    .await?
                {
                    return Err(staged_file_in_the_way(label));
                }
                // `read-tree` turns away an untracked file where the commit puts one, and
                // writes over an ignored one: a file taken out of the commit and kept out of
                // commits since was written over, edits and all.
                if self
                    .overwrites_ignored(runner, target.head_oid.as_deref())
                    .await?
                {
                    return Err(file_in_the_way(label));
                }
                self.no_submodule_in_the_way(runner, target.head_oid.as_deref(), label)
                    .await?;
                Ok(Files::Carry { from })
            }
            None => Err(CoralError::Refused {
                label,
                detail: "files this commit changes have changes of their own; commit or stash \
                         them first"
                    .to_owned(),
            }),
        }
    }

    // A mixed reset rewrites the index, and a staged version of a file whose working copy has
    // moved on since is kept nowhere else.
    async fn no_staged_version_alone(
        &self,
        runner: &GitRunner,
        label: &'static str,
    ) -> Result<(), CoralError> {
        let status = self.status(runner).await?;
        let alone = status.entries.iter().any(|e| {
            e.index != Change::Unmodified
                && !matches!(
                    e.worktree,
                    Change::Unmodified | Change::Untracked | Change::Ignored
                )
        });
        if alone {
            return Err(CoralError::Refused {
                label,
                detail: "a file has a staged version its working copy has moved on from, and \
                         this would lose it; commit or stash it first"
                    .to_owned(),
            });
        }
        Ok(())
    }

    // A branch with no commit yet cannot be checked out: git answers "pathspec did not match".
    // HEAD naming it is all there is to it, which is all `git checkout -b` changes before the
    // first commit, and all that is left once the first commit is undone.
    // A name that is no longer a branch is not read as a folder to check out, nor as a
    // remote's branch of that name to make one from, nor, starting with a dash, as an option.
    async fn switch_to(&self, runner: &GitRunner, rev: &str) -> Result<(), CoralError> {
        runner
            .output(
                GitCommand::write("checkout", self.display_path())
                    .args(ONLY_HERE)
                    .args(["checkout", "--quiet", "--no-guess"])
                    .args(runner.options_end_before("check out", &[rev])?)
                    .args([rev, "--"]),
            )
            .await
            .map(|_| ())
    }

    async fn point_head_at(&self, runner: &GitRunner, branch: &str) -> Result<(), CoralError> {
        let full = format!("refs/heads/{branch}");
        runner
            .output(
                GitCommand::write("symbolic-ref", self.display_path()).args([
                    "symbolic-ref",
                    "HEAD",
                    &full,
                ]),
            )
            .await
            .map(|_| ())
    }

    async fn put_head_back(
        &self,
        runner: &GitRunner,
        target: &RefSnapshot,
        from: &RefSnapshot,
        files: Files,
    ) -> Result<(), CoralError> {
        // HEAD last, so the checkout lands on refs that are already correct.
        let detached = target.head_branch.is_none() && from.head_branch.is_none();
        self.move_head(runner, target, from, detached).await?;

        // Checking out the branch you are already on is a no-op, so moving its ref underneath
        // leaves the index and worktree describing the old commit.
        //
        // Hard is safe only because the guard established that the worktree holds nothing
        // this would overwrite. Soft is what undoes a commit: the branch steps back and the
        // change it carried lands in the index, which is where the user left it a moment ago
        // and where they can put it straight back.
        let Some(oid) = &target.head_oid else {
            if let (Files::Carry { from }, Some(staged)) = (files, &target.staged) {
                self.carry(runner, &from, staged, false).await?;
            }
            return Ok(());
        };
        if target.head_branch.is_none() && !detached {
            return Ok(());
        }
        let mode = match files {
            // The files first; then HEAD, which on a branch is already there.
            Files::Carry { from } => {
                self.carry(runner, &from, oid, false).await?;
                crate::ops::ResetMode::Soft
            }
            Files::Hard => crate::ops::ResetMode::Hard,
            Files::Soft => crate::ops::ResetMode::Soft,
            Files::Mixed => crate::ops::ResetMode::Mixed,
        };
        runner
            .output(
                GitCommand::write("reset", self.display_path())
                    .args(ONLY_HERE)
                    // `--`: a file at the top named for the commit made git read it as both.
                    .args(["reset", "--quiet", mode.flag(), oid, "--"]),
            )
            .await?;
        Ok(())
    }

    // Not onto the branch HEAD is on, which checks nothing out and could still fail on a lock
    // after the refs had moved. Nor from one detached commit to another, as a commit made
    // there is undone: checking out the parent took the change out of the index and the
    // files, and the reset after this moves HEAD keeping them, as it does for a branch.
    async fn move_head(
        &self,
        runner: &GitRunner,
        target: &RefSnapshot,
        from: &RefSnapshot,
        detached: bool,
    ) -> Result<(), CoralError> {
        let moved = match (&target.head_branch, &target.head_oid) {
            (Some(branch), Some(_)) if from.head_branch.as_ref() != Some(branch) => {
                self.switch_to(runner, branch).await
            }
            (Some(branch), None) => self.point_head_at(runner, branch).await,
            // As a commit: git takes a branch named for it first, at that branch's commit, and
            // `--detach` reads the name the same way before detaching.
            (None, Some(oid)) if !detached => {
                self.switch_to(runner, &format!("{oid}^{{commit}}")).await
            }
            _ => Ok(()),
        };
        match moved {
            // A post-checkout hook's exit is checkout's, given after the switch, as git-lfs's
            // is where git-lfs is not installed: where HEAD is says whether it happened.
            // See githooks(5), post-checkout.
            Err(CoralError::GitExit { .. }) if self.head_is(runner, target).await => Ok(()),
            other => other,
        }
    }

    // Changes in files the two commits share go along, as `git checkout` takes them: a two-way
    // `read-tree` writes only the files that differ between the commits, keeps the index for
    // the rest, and refuses, writing nothing, when a file it would write has changes of its
    // own. `dry` asks that question alone. See git-read-tree(1), "Two Tree Merge".
    async fn carry(
        &self,
        runner: &GitRunner,
        from: &str,
        to: &str,
        dry: bool,
    ) -> Result<(), CoralError> {
        let cmd = if dry {
            // It takes the index lock as writing does, so it waits out a `git status` the
            // same way: refused, that moment read as work in the way.
            GitCommand::write("read-tree", self.display_path())
                .args(ONLY_HERE)
                .args(["read-tree", "-m", "-u", "-n"])
        } else {
            GitCommand::write("read-tree", self.display_path())
                .args(ONLY_HERE)
                .args(["read-tree", "-m", "-u"])
        };
        runner.output(cmd.args([from, to])).await?;
        Ok(())
    }

    async fn symbolic_refs(&self, runner: &GitRunner) -> Result<Vec<String>, CoralError> {
        let out = runner
            .output(
                GitCommand::read("for-each-ref", self.display_path())
                    .args(["for-each-ref", "--format=%(symref)%00%(refname)"]),
            )
            .await?;
        Ok(out
            .stdout
            .split(|b| *b == b'\n')
            .filter_map(|line| {
                let (target, name) = line.split_at(line.iter().position(|b| *b == 0)?);
                (!target.is_empty()).then(|| String::from_utf8_lossy(&name[1..]).into_owned())
            })
            .collect())
    }

    // Refuses when putting the files back would write over work that exists nowhere else.
    async fn nothing_in_the_way(
        &self,
        runner: &GitRunner,
        target: &RefSnapshot,
        from: &RefSnapshot,
        label: &'static str,
    ) -> Result<Files, CoralError> {
        // Every untracked file by name: with `status.showUntrackedFiles=no` the guard saw none,
        // and a directory git does not track was one entry, `dir/`, matching no file in it.
        let status = self.status_every_untracked(runner).await?;
        // A file git does not track is left alone by `reset --hard`, unless the commit it lands
        // on has something at that place: then it is written over, and that was its only copy.
        let (untracked, tracked): (Vec<&StatusEntry>, Vec<&StatusEntry>) = status
            .entries
            .iter()
            .partition(|e| e.worktree == Change::Untracked);
        let trusted = !self.edited_unseen(runner).await?;
        let files = if trusted && (tracked.is_empty() || self.already_holds(runner, target).await?)
        {
            Files::Hard
        } else if let Some(from) = self.carries(runner, target, from).await? {
            Files::Carry { from }
        } else {
            return Err(CoralError::Refused {
                label,
                detail: "the worktree has changes; commit or stash them first".to_owned(),
            });
        };
        if let Files::Carry { from: was } = &files
            && self
                .staged_in_the_way(runner, was, target.head_oid.as_deref())
                .await?
        {
            return Err(staged_file_in_the_way(label));
        }
        if self
            .overwrites_untracked(runner, target, &untracked)
            .await?
            || self
                .overwrites_ignored(runner, target.head_oid.as_deref())
                .await?
        {
            return Err(file_in_the_way(label));
        }
        self.no_submodule_in_the_way(runner, target.head_oid.as_deref(), label)
            .await?;
        Ok(files)
    }

    async fn no_submodule_in_the_way(
        &self,
        runner: &GitRunner,
        tree: Option<&str>,
        label: &'static str,
    ) -> Result<(), CoralError> {
        match self.submodule_in_the_way(runner, tree).await? {
            Some(detail) => Err(CoralError::Refused { label, detail }),
            None => Ok(()),
        }
    }

    // A submodule checked out where the step puts a file, at its path, a folder above it or
    // inside it: git takes the folder and everything in it. Checked out is enough, not what
    // its status shows, which leaves out an edit marked `--assume-unchanged`, an ignored file
    // in a submodule of its own and a repository cloned inside it, commits and all. One only
    // taken out of the index keeps its folder. A file standing where its folder was is no file
    // git tracks, and `read-tree` writes a gitlink's path over without a look.
    async fn submodule_in_the_way(
        &self,
        runner: &GitRunner,
        tree: Option<&str>,
    ) -> Result<Option<String>, CoralError> {
        let (Some(oid), Some(root)) = (tree, &self.workdir) else {
            return Ok(None);
        };
        let out = runner
            .output(GitCommand::read("diff-index", self.display_path()).args([
                "diff-index",
                "--cached",
                "--no-renames",
                "-z",
                oid,
                "--",
            ]))
            .await?;
        Ok(covered_submodules(&out.stdout)
            .into_iter()
            .find_map(|path| {
                let at = root.join(on_disk(path));
                let path = String::from_utf8_lossy(path);
                match std::fs::symlink_metadata(&at) {
                Ok(meta) if meta.is_dir() => std::fs::read_dir(&at)
                    .is_ok_and(|mut inside| inside.next().is_some())
                    .then(|| {
                        format!(
                            "this puts a file where the submodule {path} is checked out, and its \
                             folder would go with everything in it; run git submodule deinit \
                             {path} first"
                        )
                    }),
                Ok(_) => Some(format!(
                    "{path} stands where the index has a submodule, and this puts the commit's \
                     file over it; move it or commit it first"
                )),
                Err(_) => None,
            }
            }))
    }

    // Whether a file marked `--assume-unchanged` has been edited. `status` and `diff` take such
    // a file on trust and `reset --hard` writes over it all the same: undoing a merge took a
    // local setting kept out of commits that way. Asked of a copy of the index with the marks
    // taken off, so git compares the files as it would any other, its filters and all.
    pub(crate) async fn edited_unseen(&self, runner: &GitRunner) -> Result<bool, CoralError> {
        self.edited_behind_marks(runner, false).await
    }

    // As above, and with `skipped` a file marked `--skip-worktree` too, which `reset --hard`
    // refuses to write over but deleting the folder takes. Only one on disk: a sparse checkout
    // marks the files it leaves out the same way, and absent, they read as deleted.
    pub(crate) async fn edited_behind_marks(
        &self,
        runner: &GitRunner,
        skipped: bool,
    ) -> Result<bool, CoralError> {
        let listed = runner
            .output(
                GitCommand::read("ls-files", self.display_path()).args(["ls-files", "-v", "-z"]),
            )
            .await?;
        // `-v` tags an entry marked unchanged in lower case, `h` for `H`, and one skipped `S`.
        let on_disk = |path: &[u8]| {
            self.workdir.as_deref().is_some_and(|top| {
                bstr::ByteSlice::to_path(path)
                    .is_ok_and(|p| std::fs::symlink_metadata(top.join(p)).is_ok())
            })
        };
        let marked: Vec<&[u8]> = listed
            .stdout
            .split(|b| *b == 0)
            .filter_map(|entry| match entry {
                [b's' | b'S', b' ', path @ ..] if skipped => on_disk(path).then_some(path),
                [tag, b' ', path @ ..] if tag.is_ascii_lowercase() => Some(path),
                _ => None,
            })
            .collect();
        if marked.is_empty() {
            return Ok(false);
        }
        let copy = tempfile::NamedTempFile::new()?;
        std::fs::copy(self.git_path("index"), copy.path())?;
        // One mark a run: git takes the first one given and returns (update-index.c, `update_one`).
        let unmark = ["--no-assume-unchanged", "--no-skip-worktree"];
        for mark in &unmark[..if skipped { 2 } else { 1 }] {
            runner
                .output(
                    GitCommand::write("update-index", self.display_path())
                        .args(["update-index", mark, "-z", "--stdin"])
                        .env("GIT_INDEX_FILE", copy.path())
                        .stdin_bytes(marked.join(&0)),
                )
                .await?;
        }
        let compared = runner
            .output_allowing(
                GitCommand::read("diff-files", self.display_path())
                    .args(["diff-files", "--quiet", "--"])
                    .env("GIT_INDEX_FILE", copy.path()),
                &[1],
            )
            .await?;
        Ok(compared.code == 1)
    }

    // Only for a step that leaves HEAD on its branch, or detached, and not while an
    // operation's conflicts fill the index. What is returned is the tree to carry from: by the
    // time the files move, the branch already points at the other. Before the first commit
    // that is the empty tree, which a soft reset stood in for and left a file deleted since
    // staged as deleted.
    async fn carries(
        &self,
        runner: &GitRunner,
        target: &RefSnapshot,
        from: &RefSnapshot,
    ) -> Result<Option<String>, CoralError> {
        let Some(to) = &target.head_oid else {
            return Ok(None);
        };
        if target.head_branch != from.head_branch || self.op_state() != OpState::Clean {
            return Ok(None);
        }
        let was = match &from.head_oid {
            Some(was) => was.clone(),
            None => self.empty_tree(runner).await?,
        };
        match self.carry(runner, &was, to, true).await {
            Ok(()) => Ok(Some(was)),
            // 128 is also another git holding the index past the wait, which is no answer
            // about the files.
            Err(CoralError::GitExit {
                code: 128,
                ref stderr,
                ..
            }) if !stderr.contains("index.lock") => Ok(None),
            Err(e) => Err(e),
        }
    }

    // The files of `was` taken back to what was `staged`, as a checkout from one tree to the
    // other would: what was staged beside them stays, and a file changed since refuses it,
    // writing nothing.
    async fn taken_back(
        &self,
        runner: &GitRunner,
        was: &str,
        staged: &str,
        label: &'static str,
    ) -> Result<Files, CoralError> {
        // The tree is reachable from nothing, and `gc` takes it in time: gone, the files are
        // kept as they are.
        let there = GitCommand::read("cat-file", self.display_path())
            .args(["cat-file", "-e"])
            .arg(format!("{staged}^{{tree}}"));
        if runner.output_allowing(there, &[1, 128]).await?.code != 0 {
            return Ok(Files::Soft);
        }
        // As for any undo that puts files back: `read-tree` writes over an ignored file, and
        // takes a checked-out submodule's folder, without a word.
        if self.overwrites_ignored(runner, Some(staged)).await? {
            return Err(file_in_the_way(label));
        }
        self.no_submodule_in_the_way(runner, Some(staged), label)
            .await?;
        if self.staged_in_the_way(runner, was, Some(staged)).await? {
            return Err(staged_file_in_the_way(label));
        }
        match self.carry(runner, was, staged, true).await {
            Ok(()) => Ok(Files::Carry {
                from: was.to_owned(),
            }),
            Err(CoralError::GitExit {
                code: 128,
                ref stderr,
                ..
            }) if !stderr.contains("index.lock") => Err(CoralError::Refused {
                label,
                detail: "the worktree has changes; commit or stash them first".to_owned(),
            }),
            Err(e) => Err(e),
        }
    }

    // Its name depends on the repository's hash, so it is asked for rather than written down.
    // The index as a tree, or `None` where it cannot be one, mid-conflict.
    async fn staged_tree(&self, runner: &GitRunner) -> Option<String> {
        let out = runner
            .output(GitCommand::write("write-tree", self.display_path()).arg("write-tree"))
            .await
            .ok()?;
        Some(String::from_utf8_lossy(&out.stdout).trim().to_owned())
    }

    async fn empty_tree(&self, runner: &GitRunner) -> Result<String, CoralError> {
        let out = runner
            .output(
                GitCommand::read("hash-object", self.display_path())
                    .args(["hash-object", "-t", "tree", "--stdin"])
                    .stdin_bytes(Vec::new()),
            )
            .await?;
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
    }

    // Whether the tracked worktree already holds exactly what `target` points at.
    //
    // A soft or mixed reset leaves the worktree dirty by construction: what shows as changed
    // is the content of the commits it just took off the branch. Undoing one puts those
    // commits back and syncs the worktree to them, which writes nothing the files do not
    // already contain — so the dirty-worktree refusal has nothing to protect, and refusing
    // meant the one action people most want back was the one that could never be taken back.
    //
    // Anything the user actually wrote makes this false and the refusal stands. Untracked
    // files do not enter into it: `diff` does not see them and `reset --hard` does not touch
    // them.
    async fn already_holds(
        &self,
        runner: &GitRunner,
        target: &RefSnapshot,
    ) -> Result<bool, CoralError> {
        let Some(oid) = target.head_oid.as_deref() else {
            return Ok(false);
        };
        // The worktree has to hold the target already, or the restore overwrites something
        // written by hand.
        if !self.holds(runner, oid, Side::Worktree).await? {
            return Ok(false);
        }
        // And so does the index, with one exception: a mixed reset leaves it holding the tree
        // of the commit HEAD is on now, which is a commit that still exists, so nothing in
        // there is the only copy of anything. Anything else staged is, and this is where work
        // that lives nowhere but the index was being thrown away.
        if self.holds(runner, oid, Side::Index).await? {
            return Ok(true);
        }
        let Ok(head) = self.rev_parse(runner, "HEAD").await else {
            return Ok(false);
        };
        self.holds(runner, &head, Side::Index).await
    }

    // Whether landing on the commit `target` leaves HEAD on would write over an untracked file
    // with something else: the commit has a file in the same place, and what is on disk there
    // is not it. A file a mixed reset just took out of the index is untracked with the
    // commit's own content, and writing that back loses nothing.
    //
    // The whole tree is listed and matched here rather than handed to `ls-tree` as paths,
    // which it reads as patterns: a file called `[id].tsx` would match `d.tsx`.
    async fn overwrites_untracked(
        &self,
        runner: &GitRunner,
        target: &RefSnapshot,
        untracked: &[&StatusEntry],
    ) -> Result<bool, CoralError> {
        let Some(oid) = target.head_oid.as_deref() else {
            return Ok(false);
        };
        if untracked.is_empty() {
            return Ok(false);
        }
        let listed = runner
            .output(GitCommand::read("ls-tree", self.display_path()).args([
                "ls-tree",
                "-r",
                "-z",
                "--name-only",
                oid,
            ]))
            .await?;
        let fold_case = self.folds_case(runner).await?;
        let in_the_way = |t: &&[u8]| {
            untracked
                .iter()
                .any(|entry| same_place(t, entry.path.as_ref(), fold_case))
        };
        for path in listed.stdout.split(|b| *b == 0).filter(in_the_way) {
            if !self.on_disk_as(runner, oid, path).await? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    async fn folds_case(&self, runner: &GitRunner) -> Result<bool, CoralError> {
        Ok(self
            .config_get(runner, crate::config::Scope::Repository, "core.ignorecase")
            .await?
            .is_some_and(|v| crate::config::truthy(&v)))
    }

    // A file staged and in no commit where the step puts a folder, or inside a folder of the
    // name of a file it puts or takes away: `read-tree` takes the entry for up to date and
    // drops it, or swaps it for the step's, without a word, as `git checkout` does, and its
    // only copies go with it. An edit staged to a file the step had is as much in no commit,
    // and goes the same way. One at the step's own path is `read-tree`'s to refuse, or to keep
    // where the two agree. What the step leaves as it was, `read-tree` leaves too, and one the
    // step puts as it stands is kept: counted, the step's own file turned it away.
    async fn staged_in_the_way(
        &self,
        runner: &GitRunner,
        from: &str,
        to: Option<&str>,
    ) -> Result<bool, CoralError> {
        let Some(to) = to else {
            return Ok(false);
        };
        let changed = self
            .staged_against(runner, from, "--diff-filter=AMT")
            .await?;
        if changed.is_empty() {
            return Ok(false);
        }
        let unlike: HashSet<Vec<u8>> = self
            .staged_against(runner, to, "--diff-filter=AMT")
            .await?
            .into_iter()
            .collect();
        let staged: Vec<Vec<u8>> = changed.into_iter().filter(|p| unlike.contains(p)).collect();
        if staged.is_empty() {
            return Ok(false);
        }
        let puts = runner
            .output(GitCommand::read("diff-tree", self.display_path()).args([
                "diff-tree",
                "-r",
                "--no-renames",
                "--name-only",
                "-z",
                from,
                to,
                "--",
            ]))
            .await?;
        let fold_case = self.folds_case(runner).await?;
        Ok(puts.stdout.split(|b| *b == 0).any(|put| {
            staged
                .iter()
                .any(|s| inside(put, s, fold_case) || inside(s, put, fold_case))
        }))
    }

    // The staged paths that differ from `tree` in the ways `filter` names.
    async fn staged_against(
        &self,
        runner: &GitRunner,
        tree: &str,
        filter: &str,
    ) -> Result<Vec<Vec<u8>>, CoralError> {
        let out = runner
            .output(GitCommand::read("diff-index", self.display_path()).args([
                "diff-index",
                "--cached",
                "--no-renames",
                filter,
                "--name-only",
                "-z",
                tree,
                "--",
            ]))
            .await?;
        Ok(out
            .stdout
            .split(|b| *b == 0)
            .filter(|p| !p.is_empty())
            .map(<[u8]>::to_vec)
            .collect())
    }

    // `status` lists nothing git ignores, and `reset --hard` writes over an ignored file as
    // readily as an untracked one. Only a path the commit has and the index does not can be
    // written, so those few are looked for on disk rather than every ignored file listed: a
    // built tree ignores tens of thousands.
    async fn overwrites_ignored(
        &self,
        runner: &GitRunner,
        tree: Option<&str>,
    ) -> Result<bool, CoralError> {
        let (Some(oid), Some(root)) = (tree, &self.workdir) else {
            return Ok(false);
        };
        let out = runner
            .output(GitCommand::read("diff-index", self.display_path()).args([
                "diff-index",
                "--cached",
                "--no-renames",
                "--diff-filter=D",
                "--name-only",
                "-z",
                oid,
                "--",
            ]))
            .await?;
        // A tracked file or folder standing there is the step's own, and `reset --hard` swaps
        // one for the other; edits to it are the guard on tracked files'.
        for path in out.stdout.split(|b| *b == 0).filter(|p| !p.is_empty()) {
            let in_the_way = match spot(root, path) {
                Spot::Free => false,
                Spot::Taken => !self.on_disk_as(runner, oid, path).await?,
                Spot::Folder => self.untracked_within(runner, path).await?,
                Spot::Blocked(end) => !self.tracked(runner, &path[..end]).await?,
            };
            if in_the_way {
                return Ok(true);
            }
        }
        Ok(false)
    }

    // Whether anything under the folder `path` is a file the index does not have, ignored or
    // not: `reset --hard` takes the folder, and all of it, to put a file there.
    async fn untracked_within(&self, runner: &GitRunner, path: &[u8]) -> Result<bool, CoralError> {
        let out = runner
            .output(
                GitCommand::read("ls-files", self.display_path())
                    .args([
                        "ls-files",
                        "--others",
                        "--directory",
                        "--no-empty-directory",
                        "-z",
                        "--",
                    ])
                    .arg(literal(path)),
            )
            .await?;
        Ok(!out.stdout.is_empty())
    }

    // Whether the index has `path` itself. A pathspec also matches what is under a folder of
    // that name, and a folder there, its files skip-worktree and gone from the disk, made an
    // ignored file of the name read as tracked.
    async fn tracked(&self, runner: &GitRunner, path: &[u8]) -> Result<bool, CoralError> {
        let out = runner
            .output(
                GitCommand::read("ls-files", self.display_path())
                    .args(["ls-files", "-z", "--"])
                    .arg(literal(path)),
            )
            .await?;
        Ok(out.stdout.split(|b| *b == 0).any(|entry| entry == path))
    }

    // Whether one side of the repository holds exactly what `oid` points at.
    async fn holds(&self, runner: &GitRunner, oid: &str, side: Side) -> Result<bool, CoralError> {
        // `--name-only` rather than `--quiet`, whose answer is the exit code: a non-zero exit
        // is an error to the runner, and this one is not an error.
        // No renames: a rename is three fields to `--raw -z`, and two names to look at anyway.
        let mut cmd = GitCommand::read("diff", self.display_path()).args(["diff", "--no-renames"]);
        if side == Side::Index {
            cmd = cmd.arg("--cached");
        }
        let out = runner.output(cmd.args(["-z", "--raw", oid, "--"])).await?;
        if side == Side::Index {
            return Ok(out.stdout.is_empty());
        }
        // `git diff` calls a file the commit has and the index does not deleted, whatever is on
        // disk: a mixed reset over a commit that added a file leaves exactly that, with the
        // commit's own content, and undoing the reset was refused over it. A file whose mode
        // alone changed, made executable since, has the commit's content and is not its copy.
        for (modes_differ, path) in raw_entries(&out.stdout) {
            if modes_differ || !self.on_disk_as(runner, oid, path).await? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    // Whether `path` is on disk with exactly the content it has at `oid`.
    async fn on_disk_as(
        &self,
        runner: &GitRunner,
        oid: &str,
        path: &[u8],
    ) -> Result<bool, CoralError> {
        let Some(root) = &self.workdir else {
            return Ok(false);
        };
        let name = on_disk(path);
        // Not `is_file`, which follows a link, as `hash-object` does: a link to a file with the
        // content was taken for the file, and written over.
        let file = std::fs::symlink_metadata(root.join(&name)).is_ok_and(|m| m.is_file());
        if !file {
            return Ok(false);
        }
        let mut rev = std::ffi::OsString::from(format!("{oid}:"));
        rev.push(&name);
        let Ok(there) = runner
            .output(
                GitCommand::read("rev-parse", self.display_path())
                    .args(["rev-parse", "--verify"])
                    .arg(rev),
            )
            .await
        else {
            return Ok(false);
        };
        let there = String::from_utf8_lossy(&there.stdout).trim().to_owned();
        let out = runner
            .output(
                GitCommand::read("hash-object", self.display_path())
                    .args(["hash-object", "--"])
                    .arg(name),
            )
            .await?;
        Ok(String::from_utf8_lossy(&out.stdout).trim() == there)
    }
}

impl RepoLocation {
    /// Records an entry when an operation moved a ref.
    ///
    /// Snapshots are taken either side of the mutation rather than the operation describing
    /// what it changed, so undo works for operations the journal knows nothing about.
    ///
    /// `restore` serves both directions. A commit redone with the files made to match it was
    /// refused over any other work in the worktree, which undoing it had left alone.
    ///
    /// # Errors
    /// Propagates a failure to write the journal file.
    pub fn journal_change(
        &self,
        label: &str,
        before: RefSnapshot,
        after: RefSnapshot,
        restore: Restore,
    ) -> Result<(), CoralError> {
        self.record_change(label, before, after, restore, restore)
    }

    /// Records a reset, which a redo has to repeat in the same mode.
    ///
    /// # Errors
    /// Propagates a failure to write the journal file.
    pub fn journal_reset(
        &self,
        label: &str,
        before: RefSnapshot,
        after: RefSnapshot,
        mode: crate::ops::ResetMode,
    ) -> Result<(), CoralError> {
        self.record_change(
            label,
            before,
            after,
            Restore::Worktree,
            Restore::after_reset(mode),
        )
    }

    fn record_change(
        &self,
        label: &str,
        before: RefSnapshot,
        after: RefSnapshot,
        restore: Restore,
        redo: Restore,
    ) -> Result<(), CoralError> {
        if before.moves_nothing(&after) {
            return Ok(());
        }
        let mut journal = Journal::load(self);
        journal.record(JournalEntry {
            label: label.to_owned(),
            before,
            after,
            at: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0)),
            restore,
            redo,
            left_open: matches!(
                self.op_state(),
                OpState::Merge | OpState::Rebase | OpState::CherryPick | OpState::Revert
            ),
        });
        journal.save(self)
    }

    /// Moves one step through the journal, backwards to undo or forwards to redo.
    ///
    /// Returns what it did, phrased for the user.
    ///
    /// # Errors
    /// [`CoralError::Refused`] when there is nothing to step to, or the worktree is dirty.
    pub async fn undo_step(
        &self,
        runner: &GitRunner,
        backwards: bool,
    ) -> Result<String, CoralError> {
        let verb = if backwards { "undo" } else { "redo" };
        let mut journal = Journal::load(self);
        let picked = if backwards {
            journal.undoable()
        } else {
            journal.redoable()
        };
        let entry = picked.cloned().ok_or_else(|| CoralError::Refused {
            label: verb,
            detail: format!("nothing to {verb}"),
        })?;
        // An operation under way holds HEAD, the index and state of its own. A step taken
        // under a stopped merge moved the branch and then failed on the conflicts, and one at a
        // rebase's edit stop put the branch back while git went on rebasing it.
        if let Some(op) = under_way(self.op_state()).or_else(|| self.run_left()) {
            let detail = format!("a {op} is under way; finish or abort it first");
            return Err(CoralError::Refused {
                label: verb,
                detail,
            });
        }
        let (target, from) = if backwards {
            (&entry.before, &entry.after)
        } else {
            (&entry.after, &entry.before)
        };
        let (from, target) = self
            .step_from_here(runner, from, target, &entry.label, verb)
            .await?;
        let restore = if backwards { entry.restore } else { entry.redo };
        // Only a commit keeps the changes when it is undone; a soft reset keeps them both ways.
        let follow = !backwards && entry.restore == Restore::KeepChanges;
        let failed = match self
            .restore_refs_following(runner, &target, &from, restore, follow, verb)
            .await
        {
            Ok(()) => None,
            Err(e) if self.taken_anyway(runner, &from, &target).await => Some(e),
            Err(e) => return Err(e),
        };
        journal.undone = if backwards {
            journal.undone + 1
        } else {
            journal.undone.saturating_sub(1)
        };
        journal.save(self)?;
        if let Some(e) = failed {
            return Err(e);
        }
        let verb = if backwards { "undid" } else { "redid" };
        Ok(format!("{verb} {}", entry.label))
    }

    // A step that failed after HEAD went where it puts it, as the reset after a checkout can
    // on a lock, has been taken, and the refs stay as it left them. Unrecorded, every undo
    // after it said HEAD had moved since, and redo had nothing to put back.
    async fn taken_anyway(
        &self,
        runner: &GitRunner,
        from: &RefSnapshot,
        target: &RefSnapshot,
    ) -> bool {
        !self.head_is(runner, from).await && self.head_is(runner, target).await
    }
}

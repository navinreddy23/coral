use coral_core::ops::MergeMode;
use coral_core::process::GitRunner;
use coral_core::proposal::CheckedOut;
use coral_core::remote::{PullMode, PushOpts};
use coral_core::repo::{Head, RepoLocation};

use crate::commands::IpcError;

/// One thing the user asked the repository to do.
///
/// A tagged union rather than a command each: every one of these follows the same
/// snapshot-run-journal path, and splitting them across commands would mean repeating it.
// `rename_all` renames the variants; the fields inside them need `rename_all_fields`, and
// without it `setUpstream` arrived as a field serde had never heard of. Push was the only
// action with a field of more than one word, so it was the only one that could not be run:
// "missing field `set_upstream`", from a window that had sent one.
#[derive(Debug, serde::Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Action {
    Fetch {
        remote: Option<String>,
        /// The window's own timer rather than the user. Not journaled: a fetch nobody asked
        /// for would otherwise fill the undo list and clear redo every few minutes.
        #[serde(default)]
        background: bool,
    },
    /// Fetch more of a shallow clone's history.
    Deepen {
        remote: Option<String>,
        how: coral_core::remote::Deepen,
    },
    Pull {
        remote: Option<String>,
        mode: PullKind,
        /// Stash uncommitted work around the pull and put it back after.
        #[serde(default)]
        autostash: bool,
        /// The branch the pull is for, refused with another checked out when it runs.
        #[serde(default)]
        into: Option<String>,
    },
    Push {
        remote: Option<String>,
        set_upstream: bool,
        /// One ref to push instead of the current branch, such as `refs/tags/v1.0`.
        #[serde(default)]
        refspec: Option<String>,
        /// Send every tag as well. Tags travel only when they are asked for.
        #[serde(default)]
        tags: bool,
        /// Overwrite a tag on the remote, provided nothing has moved it since it was read
        /// there. A branch is forced by [`Action::ForcePush`] only.
        #[serde(default)]
        force_with_lease: bool,
        /// Remove the named ref from the remote instead of updating it.
        #[serde(default)]
        delete: bool,
    },
    Checkout {
        rev: String,
    },
    BranchCreate {
        name: String,
        at: Option<String>,
        checkout: bool,
    },
    /// Deletes several branches as one step, so one undo brings them all back. `merged` ones
    /// are refused if the current branch lacks any of their commits; `unmerged` ones are not.
    BranchDeleteMany {
        merged: Vec<String>,
        unmerged: Vec<String>,
    },
    BranchDelete {
        name: String,
        force: bool,
    },
    BranchRename {
        from: String,
        to: String,
    },
    Merge {
        rev: String,
        /// `FfOnly` refuses anything but a fast-forward, which is what "fast-forward to this"
        /// means and what makes it different from a merge.
        #[serde(default)]
        mode: MergeMode,
        /// The branch the merge is for, refused with another checked out when it runs.
        #[serde(default)]
        into: Option<String>,
    },
    Rebase {
        onto: String,
        /// Only the commits after this one are replayed: `git rebase --onto <onto> <from>`.
        #[serde(default)]
        from: Option<String>,
        /// The branch the rebase is for, refused with another checked out when it runs.
        #[serde(default)]
        into: Option<String>,
    },
    CherryPick {
        revs: Vec<String>,
        /// Whether to record the result. False leaves it staged, for someone who wants to
        /// change it, split it, or fold it into something else first.
        commit: bool,
        /// Which parent's line to treat as the mainline, counting from one.
        ///
        /// A merge has two sides, so replaying or undoing one means keeping one of them. git
        /// requires this for a merge and refuses it for anything else.
        #[serde(default)]
        mainline: Option<u32>,
    },
    Revert {
        revs: Vec<String>,
        /// Which parent's line to keep, counting from one. See [`Action::CherryPick`].
        #[serde(default)]
        mainline: Option<u32>,
    },
    /// Replace a branch on a remote with what it was here when the plan was read, provided
    /// the remote still holds what it did then.
    ForcePush {
        lease: coral_core::lease::Lease,
    },
    StashPush {
        message: Option<String>,
        /// These files only. Everything, untracked files included, when absent.
        #[serde(default)]
        paths: Option<Vec<String>>,
        /// What is staged only, leaving the rest in the working tree.
        #[serde(default)]
        staged: bool,
    },
    StashApply {
        index: usize,
        pop: bool,
    },
    /// Make a branch where the stash was taken and apply it there.
    StashBranch {
        name: String,
        index: usize,
    },
    StashDrop {
        index: usize,
    },
    TagCreate {
        name: String,
        at: Option<String>,
        message: Option<String>,
    },
    TagDelete {
        name: String,
    },
    /// Move a tag that already exists to another commit.
    TagMove {
        name: String,
        at: String,
    },
    /// Move a branch that is not checked out up to `at`, if nothing would be lost.
    BranchFastForward {
        name: String,
        at: String,
    },
    /// Move the current branch, and optionally the index and worktree, to a commit.
    Reset {
        rev: String,
        mode: ResetKind,
    },
    /// Drop, reword or reorder one commit, replaying everything above it.
    Rewrite {
        rev: String,
        how: RewriteKind,
        /// The replacement message, for a reword.
        message: Option<String>,
    },
    /// Check a commit out into a working tree of its own.
    WorktreeAdd {
        /// Where the new working tree goes.
        path: String,
        rev: String,
        /// Create this branch there rather than detaching.
        branch: Option<String>,
    },
    /// Remove a linked working tree, leaving the repository and its commits alone.
    WorktreeRemove {
        /// The working tree's own path, as `git worktree list` reports it.
        path: String,
        /// Remove it even though it has changes in it that are recorded nowhere else.
        force: bool,
    },
    /// Add a submodule, cloned and staged, with any submodules inside it cloned too.
    SubmoduleAdd {
        url: String,
        /// Where it goes. Derived from the URL, as git derives it, when absent.
        path: Option<String>,
        branch: Option<String>,
        /// A private key of its own. Absent means the key the superproject itself uses.
        key: Option<String>,
    },
    /// Clone and check out submodules' working copies, or move them to their branch tips.
    SubmoduleInit {
        /// The submodules' paths within the repository. Every one of them when empty.
        paths: Vec<String>,
        recursive: bool,
        /// Move it to the tip of its configured branch rather than to the recorded commit.
        remote: bool,
    },
    /// Change where a submodule is cloned from.
    SubmoduleSetUrl {
        path: String,
        url: String,
    },
    /// Give one submodule an ssh key of its own, or clear that so it takes the repository's.
    SubmoduleSetSshKey {
        path: String,
        /// The private key's path. Absent means the key the superproject itself uses.
        key: Option<String>,
    },
    /// Remove a submodule: its working copy, its configuration, and its clone.
    SubmoduleRemove {
        path: String,
        force: bool,
    },
    /// Write a commit, or a range of them, out as patch files.
    Patch {
        /// The commit to export, or the newer end of a range.
        rev: String,
        /// The older end, exclusive. `None` exports `rev` on its own.
        from: Option<String>,
        /// Directory to write into.
        directory: String,
    },
    /// Apply patch files to the current branch.
    ApplyPatch {
        files: Vec<String>,
        /// Record a commit per patch, keeping its author. False leaves the changes uncommitted.
        commit: bool,
    },
    /// Record a bisect verdict on `rev`, or on the commit checked out, starting a bisection
    /// if none is running.
    BisectMark {
        verdict: coral_core::bisect::Verdict,
        rev: Option<String>,
    },
    /// End the bisection and go back to where it started.
    BisectReset,
    /// Fetch a pull or merge request from the repository's host and check it out as a
    /// branch of its own.
    CheckoutProposal {
        number: u64,
    },
    Undo,
    Redo,
}

#[derive(Clone, Copy, Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ResetKind {
    Soft,
    Mixed,
    Hard,
}

impl From<ResetKind> for coral_core::ops::ResetMode {
    fn from(k: ResetKind) -> Self {
        match k {
            ResetKind::Soft => Self::Soft,
            ResetKind::Mixed => Self::Mixed,
            ResetKind::Hard => Self::Hard,
        }
    }
}

#[derive(Clone, Copy, Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RewriteKind {
    Drop,
    Reword,
    MoveNewer,
    MoveOlder,
}

#[derive(Clone, Copy, Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PullKind {
    FfOnly,
    Merge,
    Rebase,
}

impl From<PullKind> for PullMode {
    fn from(k: PullKind) -> Self {
        match k {
            PullKind::FfOnly => Self::FfOnly,
            PullKind::Merge => Self::Merge,
            PullKind::Rebase => Self::Rebase,
        }
    }
}

/// What an action did, phrased for the status line.
// Hand-typed in `ui/src/ipc/commands.ts`, like the other shapes this crate defines: ts-rs
// generates from coral-core, which is where the types both front ends share live.
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionOutcome {
    pub what: String,
    /// The operation stopped with conflicts and the worktree needs attention.
    pub conflicted: bool,
    /// The operation is still in progress, conflicted or not. A patch that did not apply at
    /// all stops with no file conflicted, and was reported as complete.
    pub stopped: bool,
    /// git's own words about what happened, when there are any.
    ///
    /// Carried because "Already up to date." is a different answer from a pull that brought
    /// commits, and without it both arrive as the same success.
    pub message: String,
}

/// What running one action produced, before it is phrased for the window.
struct Done {
    conflicted: bool,
    stopped: bool,
    message: String,
}

impl Done {
    fn quiet() -> Self {
        Self {
            conflicted: false,
            stopped: false,
            message: String::new(),
        }
    }

    fn from(outcome: &coral_core::ops::OpOutcome) -> Self {
        Self {
            conflicted: !outcome.conflicts.is_empty(),
            stopped: !outcome.completed,
            message: outcome.message.clone(),
        }
    }
}

fn submodule_update_label(paths: &[String], remote: bool) -> String {
    let which = match paths {
        [] => "the submodules".to_owned(),
        [one] => one.clone(),
        many => format!("{} submodules", many.len()),
    };
    match (remote, paths.len()) {
        (false, _) => format!("update {which}"),
        (true, 1) => format!("update {which} to its branch tip"),
        (true, _) => format!("update {which} to their branch tips"),
    }
}

/// A ref as people say it: `refs/tags/v1.0` is "v1.0" to everyone but git.
fn bare_ref(name: &str) -> &str {
    name.strip_prefix("refs/tags/")
        .or_else(|| name.strip_prefix("refs/heads/"))
        .unwrap_or(name)
}

/// A revision as a label should read it: an object id shortened, a name left whole.
///
/// Every one of these was formatted with `{rev:.8}`, which is right for the forty characters
/// of an object id and cuts `origin/dummy-branch` down to `origin/d`. What follows the id is
/// kept, because `<oid>~1` is a place people recognise and `~1` alone is not.
fn named(rev: &str) -> std::borrow::Cow<'_, str> {
    // The window sends a ref by its full name, which git cannot read as another; the journal
    // says it as the window shows it.
    let rev = ["refs/heads/", "refs/remotes/", "refs/tags/"]
        .iter()
        .find_map(|prefix| rev.strip_prefix(prefix))
        .unwrap_or(rev);
    let id = rev
        .split(|c: char| !c.is_ascii_hexdigit())
        .next()
        .unwrap_or(rev);
    if id.len() >= 40 {
        format!("{}{}", &id[..8], &rev[id.len()..]).into()
    } else {
        rev.into()
    }
}

/// A list of revisions, each shortened the way [`named`] shortens one.
fn shortened(revs: &[String]) -> String {
    revs.iter()
        .map(|r| named(r).into_owned())
        .collect::<Vec<_>>()
        .join(" ")
}

impl Action {
    /// [`Self::label`] for a push, which has the most ways to be one.
    fn push_label(&self) -> String {
        match self {
            // Before the arm below it, which matches any push naming a ref and would
            // otherwise swallow this one and journal a deletion as a push.
            Self::Push {
                delete: true,
                refspec: Some(refspec),
                ..
            } => format!("delete {} from the remote", bare_ref(refspec)),
            // The window names a branch at both ends, `refs/heads/x:refs/heads/x`; the
            // label names what was sent.
            Self::Push {
                refspec: Some(refspec),
                ..
            } => format!(
                "push {}",
                bare_ref(
                    refspec
                        .split_once(':')
                        .map_or(refspec.as_str(), |(sent, _)| sent)
                )
            ),
            Self::Push { tags: true, .. } => "push every tag".to_owned(),
            Self::Push {
                force_with_lease: true,
                ..
            } => "force push".to_owned(),
            Self::ForcePush { lease } => format!("force push {}", lease.branch),
            _ => "push".to_owned(),
        }
    }

    fn fetch_label(&self) -> String {
        match self {
            Self::Fetch {
                background: true, ..
            } => "fetch in the background",
            Self::Deepen {
                how: coral_core::remote::Deepen::All,
                ..
            } => "fetch all history",
            Self::Deepen { .. } => "fetch more history",
            _ => "fetch",
        }
        .to_owned()
    }

    /// What the journal should call this, and the label a failure is reported under.
    fn label(&self) -> String {
        match self {
            Self::Fetch { .. } | Self::Deepen { .. } => self.fetch_label(),
            Self::Pull { .. } => "pull".to_owned(),
            Self::Push { .. } | Self::ForcePush { .. } => self.push_label(),
            Self::Checkout { rev } => format!("checkout {}", named(rev)),
            Self::BranchCreate { name, .. } => format!("create branch {name}"),
            Self::BranchDelete { name, .. } => format!("delete branch {name}"),
            Self::BranchDeleteMany { merged, unmerged } => {
                format!("delete {} branches", merged.len() + unmerged.len())
            }
            Self::BranchRename { from, to } => format!("rename {from} to {to}"),
            Self::Merge { rev, mode, .. } => match mode {
                MergeMode::FfOnly => format!("fast-forward to {}", named(rev)),
                _ => format!("merge {}", named(rev)),
            },
            Self::Rebase {
                onto, from: None, ..
            } => format!("rebase onto {}", named(onto)),
            Self::Rebase {
                onto,
                from: Some(from),
                ..
            } => format!(
                "move the commits after {} onto {}",
                named(from),
                named(onto)
            ),
            Self::CherryPick { revs, commit, .. } => {
                let what = shortened(revs);
                if *commit {
                    format!("cherry-pick {what}")
                } else {
                    format!("cherry-pick {what} without committing")
                }
            }
            Self::Revert { revs, .. } => format!("revert {}", shortened(revs)),
            Self::StashPush { staged: true, .. } => "stash the staged changes".to_owned(),
            Self::StashPush {
                paths: Some(paths), ..
            } => match paths.as_slice() {
                [one] => format!("stash {one}"),
                many => format!("stash {} files", many.len()),
            },
            Self::StashPush { .. } => "stash".to_owned(),
            Self::StashApply { pop: true, .. } => "stash pop".to_owned(),
            Self::StashApply { .. } => "stash apply".to_owned(),
            Self::StashDrop { .. } => "stash drop".to_owned(),
            Self::StashBranch { name, .. } => format!("branch {name} from a stash"),
            Self::TagCreate { name, .. } => format!("tag {name}"),
            Self::TagDelete { name } => format!("delete tag {name}"),
            Self::TagMove { name, at } => {
                format!("fast-forward tag {name} to {}", named(at))
            }
            Self::BranchFastForward { name, at } => {
                format!("fast-forward {name} to {}", named(at))
            }
            Self::Reset { rev, .. } => format!("reset to {}", named(rev)),
            Self::Rewrite { rev, how, .. } => match how {
                RewriteKind::Drop => format!("drop {}", named(rev)),
                RewriteKind::Reword => format!("reword {}", named(rev)),
                RewriteKind::MoveNewer => format!("move {} up", named(rev)),
                RewriteKind::MoveOlder => format!("move {} down", named(rev)),
            },
            Self::WorktreeAdd { path, .. } => format!("worktree at {path}"),
            Self::WorktreeRemove { path, .. } => format!("remove the worktree at {path}"),
            Self::SubmoduleAdd { path: Some(p), .. } => format!("add the submodule {p}"),
            Self::SubmoduleAdd { url, .. } => format!("add the submodule {url}"),
            Self::SubmoduleInit { paths, remote, .. } => submodule_update_label(paths, *remote),
            Self::SubmoduleSetUrl { path, .. } => format!("re-point {path}"),
            Self::SubmoduleSetSshKey { path, key: Some(_) } => format!("pin a key for {path}"),
            Self::SubmoduleSetSshKey { path, .. } => {
                format!("put {path} back on this repository's key")
            }
            Self::SubmoduleRemove { path, .. } => format!("remove {path}"),
            Self::Patch { rev, from, .. } => match from {
                Some(from) => format!("patches for {}..{}", named(from), named(rev)),
                None => format!("patch for {}", named(rev)),
            },
            Self::ApplyPatch { files, .. } => match files.len() {
                1 => "apply a patch".to_owned(),
                n => format!("apply {n} patches"),
            },
            Self::BisectMark { verdict, rev } => {
                let what = rev
                    .as_deref()
                    .map_or_else(|| "this commit".to_owned(), |r| named(r).into_owned());
                match verdict {
                    coral_core::bisect::Verdict::Bad => format!("mark {what} bad"),
                    coral_core::bisect::Verdict::Good => format!("mark {what} good"),
                    coral_core::bisect::Verdict::Skip => format!("skip {what}"),
                }
            }
            Self::BisectReset => "end the bisect".to_owned(),
            Self::CheckoutProposal { number } => format!("check out request {number}"),
            Self::Undo => "undo".to_owned(),
            Self::Redo => "redo".to_owned(),
        }
    }

    /// False for the bisect steps, whose state is git's own log rather than refs alone:
    /// undoing one by putting the refs back would leave `BISECT_LOG` saying otherwise, and the
    /// way back from a bisection is ending it. False for a background fetch too, which nobody
    /// asked for and so nobody would think to undo. False for a push: what it changed is on
    /// the remote, and putting back the remote-tracking ref said "undid push" while the remote
    /// kept every commit.
    const fn journaled(&self) -> bool {
        !matches!(
            self,
            Self::BisectMark { .. }
                | Self::BisectReset
                | Self::Push { .. }
                | Self::ForcePush { .. }
                | Self::Fetch {
                    background: true,
                    ..
                }
        )
    }

    /// True for the two that move through the journal rather than adding to it.
    const fn steps_journal(&self) -> bool {
        matches!(self, Self::Undo | Self::Redo)
    }

    /// True for the actions bounded by somebody else's server rather than by this machine.
    ///
    /// Only these are worth reporting and worth being able to stop: everything else finishes
    /// before a bar could be drawn, and a cancel button on a checkout would be furniture.
    const fn reaches_network(&self) -> bool {
        matches!(
            self,
            Self::Fetch { .. }
                | Self::Deepen { .. }
                | Self::Pull { .. }
                | Self::Push { .. }
                | Self::ForcePush { .. }
                | Self::CheckoutProposal { .. }
        )
    }
}

/// What undo and redo would do next, so the two buttons can say.
///
/// Nothing else in the window knows: the journal is a file beside the repository and the
/// toolbar offered both buttons whatever was in it, so pressing one on a fresh repository
/// answered "cannot redo: nothing to redo" from a control that had looked available.
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JournalView {
    /// What undo would reverse, named as it was recorded. None when there is nothing.
    pub undo: Option<String>,
    /// What redo would replay. None when nothing has been undone.
    pub redo: Option<String>,
}

/// Reads the journal's two ends.
///
/// # Errors
/// Propagates git failures from finding the repository.
#[tauri::command]
pub async fn repo_journal(path: String) -> Result<JournalView, crate::commands::IpcError> {
    let runner = coral_core::process::GitRunner::discover().await?;
    let loc =
        coral_core::repo::RepoLocation::discover(&runner, std::path::Path::new(&path)).await?;
    let journal = coral_core::undo::Journal::load(&loc);
    Ok(JournalView {
        undo: journal.undoable().map(|e| e.label.clone()),
        redo: journal.redoable().map(|e| e.label.clone()),
    })
}

/// Runs one action against a repository.
///
/// Every mutation is bracketed by a ref snapshot so undo works without each operation having
/// to describe what it changed. Undo and redo skip that, since they *are* the journal moving.
///
/// # Errors
/// Propagates git failures, including a merge or rebase that stopped on conflicts.
#[tauri::command]
pub async fn repo_action(
    app: tauri::AppHandle,
    path: String,
    action: Action,
) -> Result<ActionOutcome, IpcError> {
    // Only what reaches the network is watched. A checkout finishes before a progress bar
    // could be drawn, and reporting one would be noise with a cancel button on it.
    if !action.reaches_network() {
        return run_action(&path, action).await;
    }
    let label = action.label();
    let quiet = matches!(
        action,
        Action::Fetch {
            background: true,
            ..
        }
    );
    // Borrowed by the key and the label as well as by the work, so the block takes references
    // rather than the strings themselves.
    let (at, named) = (path.as_str(), label.as_str());

    // Opened out here and closed out here, rather than inside the watched work. Cancelling
    // drops that work where it stands, so an entry owned by it would be left saying the
    // operation started and never saying what became of it — in the log somebody opens to
    // find out exactly that.
    let entry = crate::activity::started(at, named);
    // Out here with the entry, for the same reason: what each connection did is read after
    // the work, cancelled or not.
    let trail = crate::trail::start();
    let held = trail.as_ref();
    let outcome = crate::transfer::watched(&app, at, named, quiet, |report| async move {
        act(at, action, named, &|p| report.progress(p), held).await
    })
    .await;
    let watch = if quiet {
        crate::trail::Watch::Changes
    } else {
        crate::trail::Watch::Everything
    };
    crate::trail::record(at, held, watch).await;

    match outcome {
        Ok(done) => {
            if done.conflicted {
                entry.stopped();
            } else {
                entry.finished();
            }
            Ok(done)
        }
        Err(e) if e.is_cancelled() => {
            entry.cancelled();
            Err(e)
        }
        Err(e) => {
            entry.failed(&e.message);
            Err(e.during(named))
        }
    }
}

/// Runs one action, with nothing reported and nothing to stop it.
///
/// The whole of [`repo_action`] bar the window: a Tauri command needs an app handle and an
/// action does not, so this is the seam the tests drive rather than standing a window up to
/// check what a revert labels itself.
///
/// # Errors
/// Propagates git failures, including an operation that stopped on conflicts.
pub async fn run_action(path: &str, action: Action) -> Result<ActionOutcome, IpcError> {
    let label = action.label();
    logged(path, action, &label, &|_| {}).await
}

/// Runs an action and records what happened to it.
///
/// Both entry points come through here, so the activity log says the same thing whether the
/// window or a test asked for the work.
async fn logged(
    path: &str,
    action: Action,
    label: &str,
    report: &(dyn Fn(&coral_core::remote::Progress) + Sync),
) -> Result<ActionOutcome, IpcError> {
    // Recorded before anything can fail, so a repository that cannot even be discovered still
    // leaves the attempt in the log.
    let entry = crate::activity::started(path, label);
    let watch = if action.reaches_network() {
        crate::trail::Watch::Everything
    } else {
        crate::trail::Watch::Connections
    };
    let trail = crate::trail::start();
    let done = act(path, action, label, report, trail.as_ref()).await;
    crate::trail::record(path, trail.as_ref(), watch).await;
    match done {
        Ok(outcome) => {
            // `conflicted` is set by a merge or rebase that stopped, and by a push whose refs
            // the remote refused. Both used to be logged as "finished", so the record of a
            // rejected force push read exactly like the record of one that went through.
            if outcome.conflicted {
                entry.stopped();
            } else {
                entry.finished();
            }
            Ok(outcome)
        }
        Err(e) => {
            entry.failed(&e.message);
            Err(e.during(label))
        }
    }
}

async fn act(
    path: &str,
    action: Action,
    label: &str,
    report: &(dyn Fn(&coral_core::remote::Progress) + Sync),
    trail: Option<&coral_core::relay::SshTrail>,
) -> Result<ActionOutcome, IpcError> {
    let runner = GitRunner::discover().await?;
    let runner = match trail {
        Some(trail) => runner.with_ssh_trail(trail),
        None => runner,
    };
    let loc = RepoLocation::discover(&runner, std::path::Path::new(path)).await?;

    if action.steps_journal() {
        let what = loc
            .undo_step(&runner, matches!(action, Action::Undo))
            .await?;
        return Ok(ActionOutcome {
            what,
            conflicted: false,
            stopped: false,
            message: String::new(),
        });
    }

    if !action.journaled() {
        let done = run(&loc, &runner, action, report).await?;
        return Ok(ActionOutcome {
            what: label.to_owned(),
            conflicted: done.conflicted,
            stopped: done.stopped,
            message: done.message,
        });
    }

    let reset = match &action {
        Action::Reset { mode, .. } => Some((*mode).into()),
        _ => None,
    };
    let before = loc.snapshot_refs(&runner).await?;
    let done = run(&loc, &runner, action, report).await;
    // Journaled whether or not it finished. An action that fails partway can still have moved
    // refs — the third of four branches refusing to go leaves the first two deleted — and an
    // entry only success wrote left those with no way back. One that moved nothing records
    // nothing, as `journal_change` skips an empty change.
    let journaled = async {
        let after = loc.snapshot_refs(&runner).await?;
        match reset {
            Some(mode) => loc.journal_reset(label, before, after, mode),
            None => loc.journal_change(label, before, after, coral_core::undo::Restore::Worktree),
        }
    }
    .await;
    let done = match (done, journaled) {
        (Ok(done), Ok(())) => done,
        (Ok(_), Err(e)) => return Err(e.into()),
        (Err(e), journaled) => {
            if let Err(j) = journaled {
                tracing::warn!(error = %j, "could not journal what a failed action had moved");
            }
            return Err(e.into());
        }
    };

    Ok(ActionOutcome {
        what: label.to_owned(),
        conflicted: done.conflicted,
        stopped: done.stopped,
        message: done.message,
    })
}

/// What a verdict led to, for the toast that reports it.
fn bisect_news(state: Option<&coral_core::bisect::Bisection>) -> String {
    let Some(state) = state else {
        return String::new();
    };
    if let Some(found) = &state.found {
        return format!("{} is the first {} commit", short(found), state.terms.bad);
    }
    if state.only_skipped_left {
        return "Only skipped commits are left, so git cannot narrow it further".to_owned();
    }
    match (state.testing.as_deref(), state.steps) {
        // git counts the steps after this one, so at none this is the last to test.
        (Some(testing), Some(0)) => format!("Testing {}, the last one", short(testing)),
        (Some(testing), Some(steps)) => format!(
            "Testing {}, about {steps} more {} after this",
            short(testing),
            if steps == 1 { "step" } else { "steps" }
        ),
        _ if state.good.is_empty() => format!("Now mark a commit that was {}", state.terms.good),
        _ => format!("Now mark a commit that was {}", state.terms.bad),
    }
}

fn short(oid: &str) -> &str {
    oid.get(..8).unwrap_or(oid)
}

// Read from git's per-ref answers, which are the only place "Everything up-to-date" and a
// rejection are told apart.
fn pushed(results: &[coral_core::remote::PushResult]) -> Done {
    Done {
        conflicted: results.iter().any(|r| r.flag.is_failure()),
        stopped: false,
        message: results
            .iter()
            .map(|r| format!("{} -> {} {}", r.local, r.remote, r.summary))
            .collect::<Vec<_>>()
            .join("\n"),
    }
}

// Performs the action, reporting whether it stopped and what git said.
//
// Split by what the action is about rather than by size: the three groups below touch the
// network, the refs, and the working tree respectively, and nothing crosses between them.
async fn run(
    loc: &RepoLocation,
    runner: &GitRunner,
    action: Action,
    report: &(dyn Fn(&coral_core::remote::Progress) + Sync),
) -> Result<Done, coral_core::CoralError> {
    match action {
        Action::Fetch { .. }
        | Action::Deepen { .. }
        | Action::Pull { .. }
        | Action::Push { .. }
        | Action::ForcePush { .. }
        | Action::CheckoutProposal { .. } => run_remote(loc, runner, action, report).await,
        Action::Checkout { .. }
        | Action::BranchCreate { .. }
        | Action::BranchDelete { .. }
        | Action::BranchDeleteMany { .. }
        | Action::BranchRename { .. }
        | Action::Merge { .. }
        | Action::Rebase { .. }
        | Action::CherryPick { .. }
        | Action::Revert { .. }
        | Action::Reset { .. }
        | Action::Rewrite { .. }
        | Action::TagCreate { .. }
        | Action::TagDelete { .. }
        | Action::TagMove { .. }
        | Action::BranchFastForward { .. }
        | Action::ApplyPatch { .. } => run_refs(loc, runner, action).await,
        _ => run_tree(loc, runner, action).await,
    }
}

// A pull goes into whatever is checked out when it runs, read from git then: the window's own
// reading follows a checkout in the terminal only once a status has been read, a second or
// more on a large tree, and a pull answering a refused push of one branch rebased another.
async fn checked_out(
    loc: &RepoLocation,
    runner: &GitRunner,
    branch: &str,
    label: &'static str,
) -> Result<(), coral_core::CoralError> {
    let detail = match loc.head(runner).await? {
        Head::Branch { name } if name == branch => return Ok(()),
        // Deleted while checked out: HEAD still names it, with no commit behind the name.
        Head::Unborn { name } if name == branch => {
            format!("{branch} has no commit now; it was deleted while checked out")
        }
        Head::Branch { name } | Head::Unborn { name } => {
            format!("{name} is checked out now, not {branch}; check {branch} out first")
        }
        Head::Detached { .. } => {
            format!("a detached HEAD is checked out now, not {branch}; check {branch} out first")
        }
    };
    Err(coral_core::CoralError::Refused { label, detail })
}

// The window checks out what it lists by name, and git reads two names as somewhere else
// whatever stands under them (git-checkout(1)): a branch named `@` "checked out" left HEAD on
// its branch, and the reset to `origin/@` that follows a checkout moved that branch instead.
fn read_as_another(rev: &str) -> Result<(), coral_core::CoralError> {
    let reads_as = match rev {
        "@" => "HEAD",
        "-" => "the branch checked out before",
        _ => return Ok(()),
    };
    Err(coral_core::CoralError::Refused {
        label: "check out",
        detail: format!("git reads {rev} as {reads_as}, not as a branch of that name"),
    })
}

/// The actions that reach the network.
async fn run_remote(
    loc: &RepoLocation,
    runner: &GitRunner,
    action: Action,
    report: &(dyn Fn(&coral_core::remote::Progress) + Sync),
) -> Result<Done, coral_core::CoralError> {
    match action {
        Action::Fetch { remote, .. } => {
            // Prune: a fetch that leaves deleted remote branches in the sidebar is a fetch
            // that makes the sidebar wrong, which is the thing it was run to correct.
            loc.fetch(runner, remote.as_deref(), true, |p| report(&p))
                .await?;
            Ok(Done::quiet())
        }
        Action::Deepen { remote, how } => {
            loc.deepen(runner, remote.as_deref(), how, |p| report(&p))
                .await?;
            Ok(Done::quiet())
        }
        Action::Pull {
            remote,
            mode,
            autostash,
            into,
        } => {
            if let Some(branch) = into {
                checked_out(loc, runner, &branch, "pull").await?;
            }
            let out = loc
                .pull(runner, remote.as_deref(), mode.into(), autostash, |p| {
                    report(p);
                })
                .await?;
            Ok(Done::from(&out))
        }
        Action::Push {
            remote,
            set_upstream,
            refspec,
            tags,
            force_with_lease,
            delete,
        } => {
            let opts = PushOpts {
                remote,
                set_upstream,
                refspec,
                tags,
                force_with_lease,
                delete,
            };
            Ok(pushed(&loc.push(runner, &opts, |p| report(&p)).await?))
        }
        Action::ForcePush { lease } => Ok(pushed(
            &loc.force_push(runner, &lease, |p| report(&p)).await?,
        )),
        Action::CheckoutProposal { number } => {
            let (remote, proposal) = crate::hosting::proposal(loc, runner, number).await?;
            let did = loc
                .checkout_proposal(runner, &remote, &proposal, |p| report(&p))
                .await?;
            let branch = proposal.branch();
            let quoted = proposal.quoted();
            Ok(Done {
                conflicted: false,
                stopped: false,
                message: match did {
                    CheckedOut::Created => format!("{quoted} is checked out as {branch}"),
                    CheckedOut::Updated => format!("{branch} is brought up to {quoted}"),
                    CheckedOut::Unchanged => format!("{branch} already has all of {quoted}"),
                },
            })
        }
        _ => unreachable!("routed by `run`"),
    }
}

/// Everything that moves a ref, including the three that rewrite history.
async fn run_refs(
    loc: &RepoLocation,
    runner: &GitRunner,
    action: Action,
) -> Result<Done, coral_core::CoralError> {
    match action {
        Action::Checkout { rev } => {
            read_as_another(&rev)?;
            loc.checkout(runner, &rev).await?;
        }
        Action::BranchCreate { name, at, checkout } => {
            loc.branch_create(runner, &name, at.as_deref(), checkout)
                .await?;
        }
        Action::BranchDelete { name, force } => loc.branch_delete(runner, &name, force).await?,
        Action::BranchDeleteMany { merged, unmerged } => {
            for name in &merged {
                loc.branch_delete_merged(runner, name).await?;
            }
            for name in &unmerged {
                loc.branch_delete(runner, name, true).await?;
            }
        }
        Action::BranchRename { from, to } => loc.branch_rename(runner, &from, &to).await?,
        Action::Merge { rev, mode, into } => {
            if let Some(branch) = into {
                checked_out(loc, runner, &branch, "merge").await?;
            }
            let out = loc.merge(runner, &rev, mode, None).await?;
            return Ok(Done::from(&out));
        }
        Action::Rebase { onto, from, into } => {
            if let Some(branch) = into {
                checked_out(loc, runner, &branch, "rebase").await?;
            }
            // No --update-refs: it also moved a branch on the same commit, which is usually the
            // copy kept to compare against. Stacks move here when `rebase.updateRefs` asks.
            let out = match from {
                None => loc.rebase(runner, &onto, false).await?,
                Some(from) => loc.rebase_onto(runner, &onto, &from, false).await?,
            };
            return Ok(Done::from(&out));
        }
        Action::CherryPick {
            revs,
            commit,
            mainline,
        } => {
            let refs: Vec<&str> = revs.iter().map(String::as_str).collect();
            let out = loc.cherry_pick(runner, &refs, commit, mainline).await?;
            return Ok(Done::from(&out));
        }
        Action::Revert { revs, mainline } => {
            let refs: Vec<&str> = revs.iter().map(String::as_str).collect();
            let out = loc.revert(runner, &refs, mainline).await?;
            return Ok(Done::from(&out));
        }
        Action::Reset { rev, mode } => loc.reset(runner, &rev, mode.into()).await?,
        Action::ApplyPatch { files, commit } => {
            let landing = if commit {
                coral_core::patch::PatchLanding::Commit
            } else {
                coral_core::patch::PatchLanding::WorkingTree
            };
            let paths: Vec<std::path::PathBuf> =
                files.iter().map(std::path::PathBuf::from).collect();
            let out = loc.apply_patches(runner, &paths, landing).await?;
            return Ok(Done::from(&out));
        }
        Action::Rewrite { rev, how, message } => {
            let rewrite = match how {
                RewriteKind::Drop => coral_core::sequence::Rewrite::Drop,
                RewriteKind::Reword => {
                    coral_core::sequence::Rewrite::Reword(message.unwrap_or_default())
                }
                RewriteKind::MoveNewer => coral_core::sequence::Rewrite::MoveNewer,
                RewriteKind::MoveOlder => coral_core::sequence::Rewrite::MoveOlder,
            };
            let out = loc
                .rewrite_commit(runner, &rev, &rewrite, &coral_binary()?)
                .await?;
            return Ok(Done::from(&out));
        }
        Action::TagCreate { name, at, message } => {
            loc.tag_create(runner, &name, at.as_deref(), message.as_deref())
                .await?;
        }
        Action::TagDelete { name } => loc.tag_delete(runner, &name).await?,
        Action::TagMove { name, at } => loc.tag_move(runner, &name, &at).await?,
        Action::BranchFastForward { name, at } => {
            loc.branch_fast_forward(runner, &name, &at).await?;
        }
        _ => unreachable!("routed by `run`"),
    }
    Ok(Done::quiet())
}

/// The stash, the submodules, a linked worktree, and a patch file.
async fn run_tree(
    loc: &RepoLocation,
    runner: &GitRunner,
    action: Action,
) -> Result<Done, coral_core::CoralError> {
    match action {
        Action::BisectMark { verdict, rev } => {
            let state = loc.bisect_mark(runner, verdict, rev.as_deref()).await?;
            return Ok(Done {
                conflicted: false,
                stopped: false,
                message: bisect_news(state.as_ref()),
            });
        }
        Action::BisectReset => loc.bisect_reset(runner).await?,
        Action::StashPush {
            message,
            paths,
            staged,
        } => {
            // Untracked files are included: a stash that leaves them behind is a stash that
            // does not let the branch be switched, which is what it was asked for.
            let scope = match (paths, staged) {
                (_, true) => coral_core::ops::StashScope::Staged,
                (Some(paths), false) => coral_core::ops::StashScope::Paths(paths),
                (None, false) => coral_core::ops::StashScope::Everything {
                    include_untracked: true,
                },
            };
            loc.stash_push(runner, message.as_deref(), &scope).await?;
        }
        Action::StashApply { index, pop } => {
            return Ok(Done::from(&loc.stash_apply(runner, index, pop).await?));
        }
        Action::StashDrop { index } => loc.stash_drop(runner, index).await?,
        Action::StashBranch { name, index } => {
            return Ok(Done::from(&loc.stash_branch(runner, &name, index).await?));
        }
        Action::WorktreeAdd { path, rev, branch } => {
            loc.worktree_add(runner, std::path::Path::new(&path), &rev, branch.as_deref())
                .await?;
        }
        Action::WorktreeRemove { path, force } => {
            loc.worktree_remove(runner, std::path::Path::new(&path), force)
                .await?;
        }
        Action::SubmoduleAdd {
            url,
            path,
            branch,
            key,
        } => {
            let added = loc
                .submodule_add(
                    runner,
                    &url,
                    path.as_deref(),
                    branch.as_deref(),
                    key.as_deref(),
                )
                .await?;
            // Staged rather than committed, as git leaves it: the commit that records it is the
            // user's to write, and the toast is where they learn there is one to write.
            return Ok(Done {
                conflicted: false,
                stopped: false,
                message: format!("Commit .gitmodules and {} to record it.", added.path),
            });
        }
        Action::SubmoduleInit {
            paths,
            recursive,
            remote,
        } => {
            loc.submodule_init(runner, &paths, recursive, remote)
                .await?;
        }
        Action::SubmoduleSetUrl { path, url } => {
            loc.submodule_set_url(runner, &path, &url).await?;
        }
        Action::SubmoduleSetSshKey { path, key } => {
            loc.set_submodule_ssh(runner, &path, key.as_deref()).await?;
        }
        Action::SubmoduleRemove { path, force } => {
            loc.submodule_remove(runner, &path, force).await?;
        }
        Action::Patch {
            rev,
            from,
            directory,
        } => {
            let into = std::path::Path::new(&directory);
            match from {
                Some(from) => loc.format_patch_range(runner, &from, &rev, into).await?,
                None => loc.format_patch(runner, &rev, into).await?,
            };
        }
        Action::Undo | Action::Redo => unreachable!("stepped above"),
        _ => unreachable!("routed by `run`"),
    }
    Ok(Done::quiet())
}

/// The todo list an interactive rebase onto `onto` would start from.
///
/// # Errors
/// Propagates git failures, including an unknown revision.
#[tauri::command]
pub async fn rebase_todo(
    path: String,
    onto: String,
    autosquash: bool,
) -> Result<coral_core::sequence::Todo, IpcError> {
    let runner = GitRunner::discover().await?;
    let loc = RepoLocation::discover(&runner, std::path::Path::new(&path)).await?;
    let mut todo = loc.rebase_todo(&runner, &onto).await?;
    if autosquash {
        todo.autosquash();
    }
    Ok(todo)
}

/// Runs an interactive rebase against a todo the user has decided.
///
/// # Errors
/// Propagates git failures. A rebase that stops on a conflict is an outcome, not an error.
#[tauri::command]
pub async fn rebase_start(
    path: String,
    onto: String,
    todo: coral_core::sequence::Todo,
) -> Result<ActionOutcome, IpcError> {
    let runner = GitRunner::discover().await?;
    let loc = RepoLocation::discover(&runner, std::path::Path::new(&path)).await?;
    let binary = coral_binary()?;

    let before = loc.snapshot_refs(&runner).await?;
    // Named the way the menu names it. The journal keeps this text for the life of the entry,
    // so an undo months later read "undid rebase onto <forty characters>~1".
    let what = format!("rebase onto {}", named(&onto));
    // Logged like every other mutation. It was the one rewrite of history that left no trace
    // in the record of the session: squashing three commits into one showed nothing at all
    // between the commit before it and whatever was done next.
    let logged = crate::activity::started(&path, &what);
    let outcome = match loc.rebase_interactive(&runner, &onto, &todo, &binary).await {
        Ok(outcome) => outcome,
        Err(e) => {
            logged.failed(&e.to_string());
            return Err(e.into());
        }
    };
    if outcome.conflicts.is_empty() {
        logged.finished();
    } else {
        logged.stopped();
    }
    let after = loc.snapshot_refs(&runner).await?;
    loc.journal_change(&what, before, after, coral_core::undo::Restore::Worktree)?;

    Ok(ActionOutcome {
        what,
        conflicted: !outcome.conflicts.is_empty(),
        stopped: !outcome.completed,
        message: outcome.message,
    })
}

/// Where this application is, so git can be pointed back at it as its sequence editor.
///
/// The same self-invocation the credential helper uses: a packaged application cannot assume
/// the CLI is installed, let alone on the PATH.
fn coral_binary() -> Result<std::path::PathBuf, coral_core::CoralError> {
    std::env::current_exe()
        .map(still_installed)
        .map_err(|e| coral_core::CoralError::Protocol {
            label: "rebase",
            detail: format!("could not locate the running binary: {e}"),
        })
}

/// The path a binary was started from, once a package upgrade has replaced the file.
///
/// Linux reads the running executable from `/proc/self/exe`, which names a replaced file
/// `<path> (deleted)`; git cannot run that, and the new binary at the old path answers the
/// sequence editor's call the same way.
fn still_installed(path: std::path::PathBuf) -> std::path::PathBuf {
    match path.to_str().and_then(|p| p.strip_suffix(" (deleted)")) {
        Some(live) => std::path::PathBuf::from(live),
        None => path,
    }
}

#[cfg(test)]
mod tests {
    use super::{Action, ResetKind, bisect_news, named, still_installed};
    use coral_core::bisect::Bisection;
    use std::path::Path;

    #[test]
    fn a_binary_upgraded_in_place_is_run_from_its_own_path() {
        // Linux names a running executable whose file was replaced "<path> (deleted)", and
        // handing git that as the sequence editor failed every rebase until a restart.
        assert_eq!(
            still_installed(Path::new("/usr/bin/coral-app (deleted)").to_path_buf()),
            Path::new("/usr/bin/coral-app")
        );
        assert_eq!(
            still_installed(Path::new("/opt/Coral/coral-app").to_path_buf()),
            Path::new("/opt/Coral/coral-app")
        );
    }

    fn testing(steps: u32) -> Bisection {
        Bisection {
            bad: Some("b".repeat(40)),
            good: vec!["a".repeat(40)],
            testing: Some("c".repeat(40)),
            steps: Some(steps),
            suspects: Some(4),
            ..Bisection::default()
        }
    }

    #[test]
    fn a_verdict_says_where_the_bisect_has_got_to() {
        assert_eq!(
            bisect_news(Some(&testing(2))),
            "Testing cccccccc, about 2 more steps after this"
        );
        assert_eq!(
            bisect_news(Some(&testing(1))),
            "Testing cccccccc, about 1 more step after this"
        );
        // git counts the steps after this one; none after it is the last, not "0 more".
        assert_eq!(
            bisect_news(Some(&testing(0))),
            "Testing cccccccc, the last one"
        );
        let found = Bisection {
            found: Some("d".repeat(40)),
            ..testing(0)
        };
        assert_eq!(
            bisect_news(Some(&found)),
            "dddddddd is the first bad commit"
        );
        let waiting = Bisection {
            good: Vec::new(),
            testing: None,
            ..testing(0)
        };
        assert_eq!(
            bisect_news(Some(&waiting)),
            "Now mark a commit that was good"
        );
        assert_eq!(bisect_news(None), "");
    }

    #[test]
    fn an_object_id_is_shortened_and_a_ref_name_is_not() {
        assert_eq!(named(&"a".repeat(40)), "aaaaaaaa");
        assert_eq!(named("origin/dummy-branch"), "origin/dummy-branch");
        // Long enough to be an id by length, but not hexadecimal.
        assert_eq!(
            named("origin/a-very-long-branch-name-goes-here-x"),
            "origin/a-very-long-branch-name-goes-here-x"
        );
        // What follows the id is kept: an interactive rebase names the parent this way, and
        // the journal read "rebase onto d38081e90dcfd1183977998a03aed3fe8e324949~1".
        assert_eq!(named(&format!("{}~1", "b".repeat(40))), "bbbbbbbb~1");
        assert_eq!(named(&format!("{}^2", "c".repeat(40))), "cccccccc^2");
        assert_eq!(named("refs/heads/v1"), "v1");
        assert_eq!(named("refs/remotes/origin/foo"), "origin/foo");
        assert_eq!(named("refs/tags/v1"), "v1");
    }

    /// The journal is read to find out what happened, and "push" and "force push" are not the
    /// same thing to anybody looking for the one that replaced a branch on a remote.
    #[test]
    fn a_forced_push_is_journalled_as_one() {
        let forced = Action::Push {
            remote: None,
            set_upstream: true,
            refspec: None,
            tags: false,
            force_with_lease: true,
            delete: false,
        };
        assert_eq!(forced.label(), "force push");

        let plain = Action::Push {
            remote: None,
            set_upstream: true,
            refspec: None,
            tags: false,
            force_with_lease: false,
            delete: false,
        };
        assert_eq!(plain.label(), "push");
    }

    /// The journal is what somebody reads to find out what removed a branch from a remote.
    /// "push probe" is not that, and the arm that says so has to come before the one that
    /// matches any push naming a ref.
    #[test]
    fn deleting_a_branch_from_a_remote_is_journalled_as_a_deletion() {
        let removed = Action::Push {
            remote: Some("github".to_owned()),
            set_upstream: false,
            refspec: Some("probe/one".to_owned()),
            tags: false,
            force_with_lease: false,
            delete: true,
        };
        assert_eq!(removed.label(), "delete probe/one from the remote");
    }

    #[test]
    fn pushing_a_tag_is_labelled_with_the_tag() {
        let action = Action::Push {
            remote: Some("origin".to_owned()),
            set_upstream: false,
            refspec: Some("refs/tags/v1.0".to_owned()),
            tags: false,
            force_with_lease: false,
            delete: false,
        };
        assert_eq!(action.label(), "push v1.0");

        let both_ends = Action::Push {
            remote: Some("origin".to_owned()),
            set_upstream: true,
            refspec: Some("refs/heads/fix/login:refs/heads/fix/login".to_owned()),
            tags: false,
            force_with_lease: false,
            delete: false,
        };
        assert_eq!(both_ends.label(), "push fix/login");

        let all = Action::Push {
            remote: None,
            set_upstream: false,
            refspec: None,
            tags: true,
            force_with_lease: false,
            delete: false,
        };
        assert_eq!(all.label(), "push every tag");
    }

    #[test]
    fn a_reset_to_a_branch_is_labelled_with_the_branch() {
        let action = Action::Reset {
            rev: "origin/dummy-branch".to_owned(),
            mode: ResetKind::Hard,
        };
        assert_eq!(action.label(), "reset to origin/dummy-branch");
    }
}

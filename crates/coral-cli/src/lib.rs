pub mod commands;
pub mod output;
mod typed_path;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use coral_core::index::Direction as D;

#[derive(Parser, Debug)]
#[command(
    name = "coral",
    version,
    about = "A fast Git client engine, driven from the terminal"
)]
pub struct Cli {
    /// Repository to operate on. Defaults to the current directory.
    #[arg(long, global = true, value_name = "PATH")]
    pub repo: Option<PathBuf>,

    /// Emit the JSON envelope instead of human-readable output.
    #[arg(long, global = true)]
    pub json: bool,

    /// Trust this key for this host if ssh asks about it: `HOST=FINGERPRINT`, as an
    /// `unknown_host_key` error names them. Repeat for more than one.
    #[arg(long, global = true, value_name = "HOST=FINGERPRINT", value_parser = trusted_host_key)]
    pub trust_host_key: Vec<(String, coral_core::hostkey::Fingerprint)>,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand, Debug)]
pub enum Command {
    /// Validate a repository and report git version, HEAD, operation state and commit-graph.
    Open,
    /// Create an empty repository.
    Init {
        /// Where it goes. Created if it is not there.
        path: PathBuf,
        /// The name of the first branch. Left to git's own default when absent.
        #[arg(long, value_name = "NAME")]
        branch: Option<String>,
        /// Set Large File Storage up in it.
        #[arg(long)]
        lfs: bool,
    },
    /// Clone a repository.
    Clone {
        url: String,
        /// The directory to clone *into*; the repository appears under it. Defaults to `--repo`.
        #[arg(long, value_name = "DIR")]
        into: Option<PathBuf>,
        /// What to call the directory. Uses the name in the URL, as git does, when absent.
        #[arg(long, value_name = "NAME")]
        name: Option<String>,
        /// The private ssh key to authenticate with, recorded in the repository afterwards.
        #[arg(long, value_name = "PATH")]
        ssh_key: Option<String>,
        /// Fetch only this many commits of history, and only the branch being cloned.
        #[arg(long, value_name = "N")]
        depth: Option<u32>,
        /// Leave file contents on the server until something reads one. History stays whole.
        #[arg(long)]
        blobless: bool,
        /// Check out only the files at the top; pick folders afterwards with `coral sparse`.
        #[arg(long)]
        sparse: bool,
        /// Do not draw progress on stderr.
        #[arg(long)]
        quiet: bool,
    },
    /// Report the working tree state.
    Status,
    /// Record a commit from the staged changes.
    Commit {
        /// Required, except with --fixup, whose message git writes.
        #[arg(short, long, default_value = "", required_unless_present_any = ["fixup", "squash"])]
        message: String,
        /// Replace the previous commit rather than adding one.
        #[arg(long)]
        amend: bool,
        /// Append a Signed-off-by trailer.
        #[arg(long)]
        signoff: bool,
        /// Override the author, as "Name <email>".
        #[arg(long)]
        author: Option<String>,
        /// Commit even with nothing staged.
        #[arg(long)]
        allow_empty: bool,
        /// Record it as a fixup of this commit, to be folded in by the next autosquash.
        #[arg(long, value_name = "REV", conflicts_with_all = ["amend", "squash"])]
        fixup: Option<String>,
        /// Record it as a squash into this commit; --message becomes the extra text.
        #[arg(long, value_name = "REV", conflicts_with = "amend")]
        squash: Option<String>,
        /// Someone else who wrote it, as "Name <email>". Give it once for each.
        #[arg(long = "co-author", value_name = "WHO")]
        co_authors: Vec<String>,
    },
    /// List who wrote the repository's recent commits, most active first.
    Authors,
    /// List the local branches a revision already has every commit of.
    Merged {
        /// The branch they are merged into.
        #[arg(default_value = "HEAD")]
        into: String,
    },
    /// Stop a branch following an upstream.
    UnsetUpstream { branch: String },
    /// Merge a revision into the current branch.
    Merge {
        rev: String,
        #[arg(long, value_enum, default_value_t = commands::write::Mode::Auto)]
        mode: commands::write::Mode,
        #[arg(short, long)]
        message: Option<String>,
    },
    /// Replay the current branch onto another.
    Rebase {
        onto: String,
        /// Replay only the commits after this one, leaving it and what is below it behind
        /// (`git rebase --onto ONTO FROM`).
        #[arg(long, value_name = "REV")]
        from: Option<String>,
        /// Move branches that point into the replayed range.
        #[arg(long)]
        update_refs: bool,
    },
    /// Apply commits onto the current branch.
    CherryPick {
        #[arg(required = true)]
        revs: Vec<String>,
        /// Which parent of a merge to measure the change against, counting from one. A merge
        /// needs one; git refuses a number the commit has no parent for.
        #[arg(long)]
        mainline: Option<u32>,
    },
    /// Record commits that undo others.
    Revert {
        #[arg(required = true)]
        revs: Vec<String>,
        /// Which parent of a merge to keep, counting from one. A merge needs one; git refuses
        /// a number the commit has no parent for.
        #[arg(long)]
        mainline: Option<u32>,
    },
    /// Move the current branch, and optionally the index and worktree.
    Reset {
        rev: String,
        #[arg(long, value_enum, default_value_t = commands::write::Reset::Mixed)]
        mode: commands::write::Reset,
    },
    /// Switch to a revision.
    Checkout { rev: String },
    /// Continue, abort or skip the operation in progress.
    Op {
        #[arg(value_enum)]
        action: commands::write::Action,
    },
    /// Create a branch.
    BranchCreate {
        name: String,
        /// Start the branch here instead of at HEAD.
        #[arg(long)]
        at: Option<String>,
        /// Check it out after creating it.
        #[arg(long)]
        checkout: bool,
    },
    /// Delete a branch.
    BranchDelete {
        name: String,
        /// Delete even when the branch is not merged.
        #[arg(long)]
        force: bool,
    },
    /// Rename a branch.
    BranchRename { from: String, to: String },
    /// Create a tag. With a message it is annotated.
    TagCreate {
        name: String,
        #[arg(long)]
        at: Option<String>,
        #[arg(short, long)]
        message: Option<String>,
    },
    /// Delete a tag.
    TagDelete { name: String },
    /// Push, apply, pop or drop a stash entry.
    Stash {
        #[arg(value_enum)]
        action: commands::write::StashAction,
        /// Which entry to act on.
        #[arg(long, default_value_t = 0)]
        index: usize,
        #[arg(short, long)]
        message: Option<String>,
        /// Include untracked files when pushing.
        #[arg(long)]
        include_untracked: bool,
        /// The branch to make, for `branch`.
        #[arg(long, required_if_eq("action", "branch"))]
        name: Option<String>,
    },
    /// List configured remotes.
    Remotes,
    /// Add, remove, rename, re-point or prune a remote.
    Remote {
        /// One of: add, remove, rename, set-url, prune.
        action: String,
        name: String,
        /// The URL for add and set-url, or the new name for rename.
        value: Option<String>,
    },
    /// Try an ssh key against a remote, or every remote, without saving it: which keys ssh
    /// offered, which one signed in, and whether that account can read the repository.
    SshTest {
        remote: Option<String>,
        /// The private key to try. Without it, or `--agent`, what is configured here.
        #[arg(long, value_name = "PATH", conflicts_with = "agent")]
        key: Option<String>,
        /// Whatever the ssh agent and `~/.ssh/config` offer.
        #[arg(long)]
        agent: bool,
    },
    /// Fetch from a remote, or from all of them.
    Fetch {
        remote: Option<String>,
        /// Drop tracking branches whose remote counterparts are gone.
        #[arg(long, conflicts_with_all = ["deepen", "unshallow"])]
        prune: bool,
        /// In a shallow clone, fetch this many more commits behind where history stops.
        #[arg(long, value_name = "COMMITS", conflicts_with = "unshallow")]
        deepen: Option<u32>,
        /// In a shallow clone, fetch the rest of the history.
        #[arg(long)]
        unshallow: bool,
    },
    /// Push to a remote.
    Push {
        remote: Option<String>,
        refspec: Option<String>,
        #[arg(long)]
        set_upstream: bool,
        /// Overwrite the remote branch, but only while it holds what was last fetched from it,
        /// and only where git's push of the branch goes to its own name. There is no bare
        /// --force, and a `+` refspec given here is refused: they silently destroy work pushed
        /// by someone else. A `+` in remote.<name>.push is the repository's own standing
        /// instruction, which git follows on every push, this one's or not.
        #[arg(long)]
        force_with_lease: bool,
        #[arg(long)]
        tags: bool,
        /// Delete the remote branch rather than updating it.
        #[arg(long)]
        delete: bool,
    },
    /// Fetch and integrate.
    Pull {
        remote: Option<String>,
        #[arg(long, value_enum, default_value_t = commands::remote::Mode::FfOnly)]
        mode: commands::remote::Mode,
    },
    /// Answer a `git credential` request. Git runs this; people do not.
    CredentialHelper {
        /// One of: get, store, erase.
        action: String,
        /// The nonce the running application shares with the git children it spawns.
        #[arg(long)]
        session: Option<String>,
    },
    /// List the files still needing a decision.
    Conflicts,
    /// Show one file's conflict blocks, rebuilt from the index stages.
    ConflictShow { file: String },
    /// Resolve one conflicted file.
    ConflictResolve {
        file: String,
        #[arg(long, value_enum)]
        how: commands::conflicts::How,
    },
    /// Reverse the most recent operation.
    Undo,
    /// Replay the most recently undone operation.
    Redo,
    /// Show the undo stack.
    Journal,
    /// Stage changes.
    Stage {
        /// Paths to stage whole.
        #[arg(value_name = "PATH")]
        paths: Vec<String>,
        /// Stage one hunk of a file instead. Use with --file.
        #[arg(long, requires = "file")]
        hunk: Option<usize>,
        /// The file a --hunk or --lines selection applies to.
        // Alone it selected nothing, and the whole tree was staged in place of one hunk.
        #[arg(long, requires = "hunk")]
        file: Option<String>,
        /// Stage only these line indices within --hunk.
        #[arg(long, requires = "hunk", value_delimiter = ',')]
        lines: Option<Vec<usize>>,
        /// Stage --hunk as this file's text reads instead of as the worktree has it: the
        /// hunk's new side, context and added lines, rewritten. `-` reads standard input.
        #[arg(long, value_name = "PATH", requires = "hunk", conflicts_with = "lines")]
        edited: Option<std::path::PathBuf>,
    },
    /// Unstage changes, leaving the worktree alone.
    Unstage {
        #[arg(value_name = "PATH")]
        paths: Vec<String>,
        #[arg(long, requires = "file")]
        hunk: Option<usize>,
        #[arg(long, requires = "hunk")]
        file: Option<String>,
        #[arg(long, requires = "hunk", value_delimiter = ',')]
        lines: Option<Vec<usize>>,
    },
    /// Write files into the working tree as a commit or a stash has them, staging nothing.
    Take {
        /// The commit to take them from.
        #[arg(required_unless_present = "stash", conflicts_with = "stash")]
        rev: Option<String>,
        /// A stash entry to take them from instead.
        #[arg(long)]
        stash: Option<usize>,
        #[arg(long = "path", value_name = "PATH", required = true)]
        paths: Vec<String>,
    },
    /// Throw away worktree changes. This cannot be undone from the index.
    Discard {
        #[arg(value_name = "PATH", required_unless_present = "file")]
        paths: Vec<String>,
        /// Throw away one hunk of a file instead. Use with --file.
        #[arg(long, requires = "file")]
        hunk: Option<usize>,
        /// The file a --hunk or --lines selection applies to.
        #[arg(long, requires = "hunk")]
        file: Option<String>,
        /// Throw away only these line indices within --hunk.
        #[arg(long, requires = "hunk", value_delimiter = ',')]
        lines: Option<Vec<usize>>,
    },
    /// Show changes to the worktree, or to the index with --staged.
    Diff {
        /// Diff the index against HEAD rather than the worktree against the index.
        #[arg(long, conflicts_with = "since")]
        staged: bool,
        /// Diff the worktree against this commit: everything since it, staged or not.
        #[arg(long, value_name = "REV")]
        since: Option<String>,
        /// Limit to these paths.
        #[arg(value_name = "PATH")]
        paths: Vec<String>,
    },
    /// List the files that differ between two revisions.
    Compare {
        from: String,
        to: String,
        /// Only what `to` gained since the two parted, rather than everything between the tips.
        #[arg(long)]
        merge_base: bool,
    },
    /// Read commit history.
    Log {
        /// Start from this revision.
        #[arg(long, default_value = "HEAD")]
        rev: String,
        /// Limit to commits touching this path.
        #[arg(long)]
        path: Option<String>,
        /// Follow the path across renames. Requires --path.
        #[arg(long, requires = "path")]
        follow: bool,
        #[arg(long)]
        author: Option<String>,
        /// Match the commit message.
        #[arg(long)]
        grep: Option<String>,
        /// Match added or removed content.
        #[arg(long)]
        search: Option<String>,
        /// Only commits that changed these lines of --path, as `FROM,TO` at --rev. Follows the
        /// lines across renames, so --follow is not needed.
        #[arg(long, value_name = "FROM,TO", requires = "path", conflicts_with_all = ["follow", "author", "grep", "search"])]
        lines: Option<String>,
        #[arg(long, default_value_t = 50)]
        limit: u64,
    },
    /// Find commits the way the window's find box does: message, author, path and object id,
    /// narrowed by `code:text` (added or removed it), `code:/regex/`, `after:` and `before:`.
    Find {
        query: String,
        #[arg(long, default_value_t = 50)]
        limit: u64,
    },
    /// Search the files of one revision for a pattern.
    Grep {
        pattern: String,
        /// Revision whose files to search.
        #[arg(long, default_value = "HEAD")]
        rev: String,
        /// Read the pattern as an extended regular expression rather than as text.
        #[arg(long, short = 'E')]
        regex: bool,
        #[arg(long, short = 'i')]
        ignore_case: bool,
        /// Pathspecs to look under.
        #[arg(last = true)]
        paths: Vec<String>,
    },
    /// Attribute each line of a file to the commit that last changed it.
    Blame {
        /// Revision to blame at.
        #[arg(long, default_value = "HEAD")]
        rev: String,
        /// File to blame.
        file: String,
        /// Name the commits `.git-blame-ignore-revs` lists too, rather than looking past them.
        #[arg(long)]
        every_commit: bool,
    },
    /// List refs.
    Refs {
        #[arg(long, value_enum, default_value_t = commands::refs::Kind::All)]
        kind: commands::refs::Kind,
    },
    /// List submodules.
    Submodules,
    /// Add a submodule, cloned and staged, with any submodules inside it cloned too.
    SubmoduleAdd {
        url: String,
        /// Where it goes in this repository. Derived from the URL, as git does, when absent.
        path: Option<String>,
        /// The branch to check out and to record for updates to its tip.
        #[arg(long)]
        branch: Option<String>,
        /// A private key to reach it with, rather than this repository's.
        #[arg(long)]
        ssh_key: Option<String>,
    },
    /// Clone submodules' working copies, and the submodules inside them.
    SubmoduleInit {
        /// The submodules' paths. Every submodule when none is given.
        paths: Vec<String>,
        /// Move to the tip of each one's configured branch instead, without going deeper.
        #[arg(long)]
        remote: bool,
    },
    /// Show the diff and merge tools git has configured here.
    Tools,
    /// Open one file's change in git's configured diff tool. Returns once it has started.
    Difftool {
        file: String,
        /// The staged change rather than the unstaged one.
        #[arg(long, conflicts_with = "rev")]
        staged: bool,
        /// What this commit did to the file.
        #[arg(long)]
        rev: Option<String>,
    },
    /// Open a conflicted file in git's configured merge tool.
    Mergetool { file: String },
    /// Show how often the window fetches this repository on its own, or change it.
    AutoFetch {
        /// Fetch every this many minutes, between 1 and 1440.
        #[arg(long, value_name = "MINUTES", conflicts_with_all = ["off", "default"])]
        every: Option<u16>,
        /// Never fetch this repository automatically.
        #[arg(long, conflicts_with = "default")]
        off: bool,
        /// Use the window's own interval again.
        #[arg(long)]
        default: bool,
    },
    /// Show whether git reuses recorded conflict resolutions here, or turn it on or off.
    Rerere {
        #[arg(long, conflicts_with = "off")]
        on: bool,
        #[arg(long)]
        off: bool,
    },
    /// Show which folders a sparse working tree holds, or change them.
    Sparse {
        /// Check out only these folders, and the files at the top. None leaves just those.
        #[arg(long, num_args = 0.., value_name = "FOLDER", conflicts_with = "off")]
        set: Option<Vec<String>>,
        /// Check out everything again.
        #[arg(long)]
        off: bool,
    },
    /// List the folders directly inside one, as the sparse picker does.
    Folders {
        under: Option<String>,
        #[arg(long, default_value = "HEAD")]
        rev: String,
    },
    /// Show the caches git keeps to answer a status quickly, or switch them here.
    StatusCache {
        /// The untracked cache: `on` or `off`.
        #[arg(long, value_parser = ["on", "off"])]
        untracked: Option<String>,
        /// git's own filesystem monitor: `on` or `off`. Refused by a git built without one.
        #[arg(long, value_parser = ["on", "off"])]
        fsmonitor: Option<String>,
    },
    /// Report commit signing at every level for this repository.
    Signing,
    /// List the keys that could sign.
    SigningKeys,
    /// Override commit signing for this repository.
    SigningSet {
        /// The key to sign with.
        #[arg(long)]
        key: Option<String>,
        /// One of: openpgp, x509, ssh.
        #[arg(long, value_parser = ["openpgp", "x509", "ssh"])]
        format: Option<String>,
        /// Whether commits are signed here.
        #[arg(long)]
        sign_commits: Option<bool>,
        /// Drop every override so the app-level settings apply again.
        #[arg(long)]
        inherit: bool,
    },
    /// List the repository's working trees.
    Worktrees,
    /// Check a revision out into a new working tree.
    WorktreeAdd {
        /// Where the new working tree goes.
        path: PathBuf,
        /// What to check out there. Defaults to HEAD.
        #[arg(long, default_value = "HEAD")]
        rev: String,
        /// Create this branch there rather than detaching.
        #[arg(long)]
        branch: Option<String>,
    },
    /// Remove a working tree.
    WorktreeRemove {
        path: PathBuf,
        /// Remove it even with uncommitted changes.
        #[arg(long)]
        force: bool,
    },
    /// Write a commit out as a patch file.
    Patch {
        /// The commit to export. Defaults to HEAD.
        #[arg(long, default_value = "HEAD")]
        rev: String,
        /// Export everything after this commit up to --rev, rather than --rev alone.
        #[arg(long)]
        from: Option<String>,
        /// Directory to write into.
        #[arg(long, default_value = ".")]
        out: PathBuf,
    },
    /// Apply patch files to the current branch.
    ApplyPatch {
        /// A patch file. Repeat for a series; they are applied in the order given.
        #[arg(long = "file", required = true, value_name = "PATH")]
        files: Vec<PathBuf>,
        /// Leave the changes in the worktree instead of recording a commit for each patch.
        #[arg(long)]
        no_commit: bool,
    },
    /// Drop, reword or reorder one commit, replaying everything above it.
    Rewrite {
        /// The commit to change.
        rev: String,
        #[arg(long, value_enum)]
        kind: commands::rewrite::Kind,
        /// The replacement message, for --kind reword.
        #[arg(short, long)]
        message: Option<String>,
    },
    /// Show the todo list an interactive rebase onto a revision would start from.
    RebaseTodo {
        /// The commit to rebase onto.
        onto: String,
    },
    /// Replace a rebase todo file with a prepared one. Git invokes this, not a person.
    #[command(hide = true)]
    RebaseEditor {
        /// The prepared list to install.
        #[arg(long)]
        todo: String,
        /// The file git wants edited.
        file: String,
    },
    /// Report the hosting provider behind the repository's remote.
    Host,
    /// Store an API token for the repository's host, read from stdin. Every profile in the
    /// app can use it, until one signs in with a token of its own.
    HostLogin,
    /// Forget the stored API token for the repository's host. A profile that signed in for
    /// itself in the app keeps its own.
    HostLogout,
    /// List the repository's pull or merge requests.
    PullRequests,
    /// Draft a commit message for what is staged, with Claude, on the API key the app keeps.
    /// Prints the draft; nothing is committed.
    DraftMessage {
        /// The model to ask, instead of the default.
        #[arg(long)]
        model: Option<String>,
    },
    /// Show one issue on the repository's host (a work item on Azure DevOps), and the branch
    /// it would be worked on in.
    Issue { number: u64 },
    /// Say what kind of host a self-hosted server is, for one whose name does not: a Gitea or
    /// Forgejo instance can be called anything. `none` forgets it.
    HostKind {
        /// The server's name, as it appears in remote URLs: `git.example.com`.
        hostname: String,
        #[arg(value_parser = ["gitea", "github", "gitlab", "bitbucket", "azure", "none"])]
        kind: String,
    },
    /// Walk the commit graph and report rows with their lanes.
    Graph {
        /// Stop after this many commits. Without a commit-graph this does not make the walk
        /// cheap: either order counts the whole graph before the first row, so a small limit
        /// costs about as much as no limit. Use --first-paint for a fast screen.
        #[arg(long)]
        limit: Option<u64>,
        /// First row to print; the walk still covers everything before it.
        #[arg(long, default_value_t = 0)]
        from: u32,
        /// The rows the window paints first: the final order with a commit-graph, the fast
        /// commit-time order without one.
        #[arg(long)]
        first_paint: bool,
        /// Each branch's commits in one run, as `git log --topo-order`, rather than newest
        /// first across every branch, as `git log --date-order`.
        #[arg(long)]
        topo_order: bool,
        /// Walk only this ref, by full name. The window calls this soloing a branch.
        #[arg(long)]
        solo: Option<String>,
        /// Leave this ref out of the walk, by full name. Repeatable. Its commits still appear
        /// when a ref that is walked reaches them, which is what git itself would say.
        #[arg(long = "hide")]
        hidden: Vec<String>,
    },
    /// Report the git binary coral will drive.
    Version,
    /// Check a commit message's spelling as the commit box does, or add words to the list it
    /// accepts. The message is the argument, the file given to -F, or stdin.
    Spell {
        message: Option<String>,
        /// Read the message from a file, `-` for stdin, with git's comment lines and anything
        /// below the scissors line left out: a commit-msg hook can pass its file as it is.
        #[arg(short = 'F', long, value_name = "FILE", conflicts_with = "message")]
        file: Option<PathBuf>,
        /// en-US or en-GB.
        #[arg(long, default_value = "en-US")]
        dialect: coral_core::spelling::Dialect,
        /// The list of known words to read and add to, instead of the window's.
        #[arg(long, value_name = "FILE")]
        words: Option<PathBuf>,
        /// Add these words to the list instead of checking a message.
        #[arg(long, value_name = "WORD", num_args = 1.., conflicts_with_all = ["message", "file"])]
        add: Vec<String>,
    },
}

fn trusted_host_key(value: &str) -> Result<(String, coral_core::hostkey::Fingerprint), String> {
    let (host, fingerprint) = value
        .split_once('=')
        .filter(|(host, _)| !host.is_empty())
        .ok_or("expected HOST=FINGERPRINT")?;
    let fingerprint = coral_core::hostkey::Fingerprint::parse(fingerprint)
        .ok_or("the fingerprint is not one ssh prints, such as SHA256:…")?;
    Ok((host.to_owned(), fingerprint))
}

/// Runs one CLI invocation and returns the envelope plus the exit code.
///
/// Returning rather than printing is what lets the snapshot tests run in-process instead of
/// spawning a binary per case.
///
/// # Errors
/// Never returns `Err`; failures are encoded in the returned envelope. The `Result` is the
/// clap parse outcome only.
pub async fn run(argv: Vec<OsString>) -> output::Rendered {
    let cli = match Cli::try_parse_from(argv) {
        Ok(c) => c,
        // clap hands the help and the version back as errors, and they were reported as a
        // usage mistake: exit 2 and `"ok": false` for `coral --version`.
        Err(e)
            if matches!(
                e.kind(),
                clap::error::ErrorKind::DisplayHelp | clap::error::ErrorKind::DisplayVersion
            ) =>
        {
            let text = e.to_string();
            return output::Rendered {
                json: serde_json::json!({
                    "schema": output::SCHEMA,
                    "ok": true,
                    "data": { "text": text },
                }),
                text: text.trim_end().to_owned(),
                code: ExitCode::SUCCESS,
            };
        }
        Err(e) => {
            let value = serde_json::json!({
                "schema": output::SCHEMA,
                "ok": false,
                "error": { "code": "usage", "message": e.to_string() }
            });
            return output::Rendered {
                json: value,
                text: e.to_string(),
                code: ExitCode::from(output::exit::USAGE),
            };
        }
    };

    // Makes git ask this binary for credentials rather than a terminal it cannot prompt on.
    // Not done when serving as the helper itself: that invocation spawns no git and needs no
    // configuration, and generating a nonce there would only slow it down.
    if !matches!(
        cli.command,
        Command::CredentialHelper { .. } | Command::RebaseEditor { .. }
    ) && let (Ok(binary), Some(session)) = (
        std::env::current_exe(),
        coral_core::credential::new_session(),
    ) {
        coral_core::credential::configure(binary, session);
    }
    if let (Ok(binary), Some(session)) = (
        std::env::current_exe(),
        coral_core::credential::new_session(),
    ) {
        coral_core::hostkey::configure(binary, session);
    }
    if let Ok(binary) = std::env::current_exe() {
        coral_core::relay::configure(binary);
    }
    for (host, fingerprint) in &cli.trust_host_key {
        coral_core::hostkey::trust(host, fingerprint.clone());
    }

    // The sequence editor answers git, not a person. It writes nothing at all: git reads the
    // todo file back, so anything on stdout is noise and a JSON envelope would be read as a
    // rebase instruction.
    if let Command::RebaseEditor { todo, file } = &cli.command {
        return match std::fs::copy(todo, file) {
            Ok(_) => output::Rendered {
                json: serde_json::Value::Null,
                text: String::new(),
                code: ExitCode::SUCCESS,
            },
            Err(e) => output::Rendered {
                json: serde_json::Value::Null,
                text: format!("coral rebase-editor: {e}"),
                code: ExitCode::from(1),
            },
        };
    }

    // The credential helper answers git, not a person: its output is the protocol itself, so
    // it must not be wrapped in the JSON envelope.
    if let Command::CredentialHelper { action, session } = &cli.command {
        return match commands::credential::serve(action, session.as_deref()) {
            Ok(response) => output::Rendered {
                json: serde_json::Value::Null,
                text: response,
                code: ExitCode::SUCCESS,
            },
            // A helper that fails aborts the whole git operation, so even an error answers
            // empty; the message goes to stderr for a human reading the logs.
            Err(e) => {
                eprintln!("coral credential-helper: {e}");
                output::Rendered {
                    json: serde_json::Value::Null,
                    text: String::new(),
                    code: ExitCode::SUCCESS,
                }
            }
        };
    }

    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let repo = cli.repo.unwrap_or(cwd);
    dispatch(cli.command, &repo).await
}

/// Routes a parsed command. Split from `run` only to keep each half readable.
async fn dispatch(command: Command, repo: &std::path::Path) -> output::Rendered {
    match command {
        Command::Open => output::render(&commands::open::run(repo).await),
        // Neither of these operates on an existing repository, so `--repo` is only where a
        // relative destination is resolved from: a `.git` named there is the repository holding
        // it, and the new one went inside `.git`. Whole, as git runs a clone in the folder it
        // clones into: handed the folder relative to the one before, it cloned a second time
        // further down.
        Command::Init { path, branch, lfs } => {
            let at = typed_path::on_disk(repo, &path);
            output::render(&commands::create::init(&at, branch, lfs).await)
        }
        Command::Clone {
            url,
            into,
            name,
            ssh_key,
            depth,
            blobless,
            sparse,
            quiet,
        } => {
            let what = coral_core::create::Cloned {
                url: typed_path::clone_source(repo, &url),
                parent: typed_path::on_disk(repo, into.as_deref().unwrap_or(Path::new("."))),
                // Named after the source as typed, as git names it: after the folder `.` is, it
                // was cloned inside itself where git refuses.
                // Only an empty one is none: git makes a folder named by spaces as asked.
                name: name
                    .filter(|n| !n.is_empty())
                    .or_else(|| Some(typed_path::clone_name(repo, &url))),
                ssh_key: ssh_key
                    .filter(|k| !k.trim().is_empty())
                    .map(|k| typed_path::key_file(repo, &k)),
                depth,
                blobless,
                sparse,
            };
            output::render(&commands::create::clone(&what, quiet).await)
        }
        Command::Status => output::render(&commands::status::run(repo).await),
        command @ (Command::Diff { .. } | Command::Compare { .. }) => {
            dispatch_diff(command, repo).await
        }
        command @ Command::Log { .. } => dispatch_log(command, repo).await,
        Command::Find { query, limit } => {
            output::render(&commands::find::run(repo, &query, limit).await)
        }
        command @ Command::Blame { .. } => dispatch_blame(command, repo).await,
        command @ Command::Grep { .. } => dispatch_grep(command, repo).await,
        Command::Refs { kind } => output::render(&commands::refs::run(repo, kind).await),
        Command::Submodules => output::render(&commands::submodule::run(repo).await),
        Command::Worktrees => output::render(&commands::worktree::list(repo).await),
        Command::Authors => output::render(&commands::log::authors(repo).await),
        Command::Merged { into } => output::render(&commands::refs::merged(repo, &into).await),
        command @ (Command::Rerere { .. }
        | Command::AutoFetch { .. }
        | Command::Tools
        | Command::Difftool { .. }
        | Command::Mergetool { .. }
        | Command::Sparse { .. }
        | Command::Folders { .. }
        | Command::StatusCache { .. }) => dispatch_config(command, repo).await,
        Command::Signing => output::render(&commands::signing::show(repo).await),
        Command::SigningKeys => output::render(&commands::signing::keys(repo).await),
        Command::SigningSet {
            key,
            format,
            sign_commits,
            inherit,
        } => {
            output::render(&commands::signing::set(repo, key, format, sign_commits, inherit).await)
        }
        Command::RebaseTodo { onto } => output::render(&commands::rebase::todo(repo, &onto).await),
        Command::Host => output::render(&commands::hosting::detect(repo).await),
        Command::HostLogin => {
            // Read from stdin rather than an argument: a token on a command line is in the
            // shell history and in every `ps` listing until the process exits.
            let mut token = String::new();
            if let Err(e) = std::io::Read::read_to_string(&mut std::io::stdin(), &mut token) {
                return output::render::<commands::hosting::Done>(&Err(
                    coral_core::CoralError::Protocol {
                        label: "stdin",
                        detail: e.to_string(),
                    },
                ));
            }
            let secret = secrecy::SecretString::from(token.trim().to_owned());
            output::render(&commands::hosting::login(repo, secret).await)
        }
        Command::HostLogout => output::render(&commands::hosting::logout(repo).await),
        Command::PullRequests => output::render(&commands::hosting::list(repo).await),
        Command::DraftMessage { model } => {
            output::render(&commands::write::draft_message(repo, model).await)
        }
        Command::Issue { number } => output::render(&commands::hosting::issue(repo, number).await),
        Command::HostKind { hostname, kind } => {
            output::render(&commands::hosting::declare(&hostname, &kind))
        }
        command @ Command::Graph { .. } => dispatch_graph(command, repo).await,
        Command::Version => output::render(&commands::version::run().await),
        command @ Command::Spell { .. } => dispatch_spell(command, repo),
        other => dispatch_write(other, repo).await,
    }
}

/// The graph, in the order asked for.
async fn dispatch_graph(command: Command, repo: &std::path::Path) -> output::Rendered {
    let Command::Graph {
        limit,
        from,
        first_paint,
        topo_order,
        solo,
        hidden,
    } = command
    else {
        unreachable!("routed by `dispatch`")
    };
    let order = if topo_order {
        coral_core::graph::Order::Topological
    } else {
        coral_core::graph::Order::Date
    };
    output::render(&commands::graph::run(repo, limit, from, order, first_paint, solo, hidden).await)
}

/// The spelling check, which needs no repository.
fn dispatch_spell(command: Command, repo: &std::path::Path) -> output::Rendered {
    use commands::spell::{self, Source};
    let Command::Spell {
        message,
        file,
        dialect,
        words,
        add,
    } = command
    else {
        unreachable!("routed by `dispatch`")
    };
    // Files named are read from the folder named, as every other path is; `-` stays standard
    // input.
    let words = words.map(|w| typed_path::on_disk(repo, &w));
    let list = words.or_else(coral_core::wordlist::file);
    if !add.is_empty() {
        return output::render(&spell::add(&add, list.as_deref()));
    }
    let source = match (message, file) {
        (Some(text), _) => Source::Text(text),
        (None, Some(path)) if path.as_os_str() == "-" => Source::File(path),
        (None, Some(path)) => Source::File(typed_path::on_disk(repo, &path)),
        (None, None) => Source::Stdin,
    };
    output::render(&spell::check(source, dialect, list.as_deref()))
}

/// Remote-facing commands, split out so each dispatcher stays readable.
/// The repository's own git switches: rerere, the status caches, the sparse checkout.
async fn dispatch_config(command: Command, repo: &std::path::Path) -> output::Rendered {
    match command {
        Command::Tools => output::render(&commands::tool::show(repo).await),
        Command::Difftool { file, staged, rev } => {
            output::render(&commands::tool::difftool(repo, &file, staged, rev).await)
        }
        Command::Mergetool { file } => {
            output::render(&commands::tool::mergetool(repo, &file).await)
        }
        Command::AutoFetch {
            every,
            off,
            default,
        } => {
            use commands::remote::AutoFetchChange;
            use coral_core::autofetch::AutoFetch;
            let change = match (every, off, default) {
                (Some(minutes), _, _) => AutoFetchChange::Set(Some(AutoFetch::Every { minutes })),
                (None, true, _) => AutoFetchChange::Set(Some(AutoFetch::Off)),
                (None, false, true) => AutoFetchChange::Set(None),
                (None, false, false) => AutoFetchChange::Show,
            };
            output::render(&commands::remote::auto_fetch(repo, change).await)
        }
        Command::Rerere { on, off } => {
            let set = if on {
                Some(true)
            } else if off {
                Some(false)
            } else {
                None
            };
            output::render(&commands::conflicts::rerere(repo, set).await)
        }
        Command::Sparse { set, off } => {
            output::render(&commands::status::sparse(repo, set, off).await)
        }
        Command::Folders { under, rev } => {
            output::render(&commands::status::folders(repo, &rev, under.as_deref()).await)
        }
        Command::StatusCache {
            untracked,
            fsmonitor,
        } => output::render(
            &commands::status::caches(
                repo,
                untracked.map(|v| v == "on"),
                fsmonitor.map(|v| v == "on"),
            )
            .await,
        ),
        _ => unreachable!("routed by `dispatch`"),
    }
}

/// What differs: the working tree, the index, or two revisions.
async fn dispatch_diff(command: Command, repo: &std::path::Path) -> output::Rendered {
    match command {
        Command::Diff {
            staged,
            since,
            paths,
        } => output::render(&commands::diff::run(repo, staged, since.as_deref(), &paths).await),
        Command::Compare {
            from,
            to,
            merge_base,
        } => output::render(&commands::diff::compare(repo, &from, &to, merge_base).await),
        _ => unreachable!("routed by `dispatch`"),
    }
}

async fn dispatch_log(command: Command, repo: &std::path::Path) -> output::Rendered {
    let Command::Log {
        rev,
        path,
        follow,
        author,
        grep,
        search,
        lines,
        limit,
    } = command
    else {
        unreachable!("routed by `dispatch`")
    };
    if let Some(lines) = lines {
        let file = path.unwrap_or_default();
        return output::render(&commands::log::lines(repo, &rev, &file, &lines, limit).await);
    }
    let q = coral_core::history::LogQuery {
        rev: Some(rev),
        path,
        follow,
        author,
        grep,
        pickaxe: search,
        limit: Some(limit),
    };
    output::render(&commands::log::run(repo, &q).await)
}

async fn dispatch_blame(command: Command, repo: &std::path::Path) -> output::Rendered {
    let Command::Blame {
        rev,
        file,
        every_commit,
    } = command
    else {
        unreachable!("routed by `dispatch`")
    };
    let listed = if every_commit {
        coral_core::blame::ListedCommits::Blame
    } else {
        coral_core::blame::ListedCommits::Skip
    };
    output::render(&commands::blame::run(repo, &rev, &file, listed).await)
}

async fn dispatch_grep(command: Command, repo: &std::path::Path) -> output::Rendered {
    let Command::Grep {
        pattern,
        rev,
        regex,
        ignore_case,
        paths,
    } = command
    else {
        unreachable!("routed by `dispatch`")
    };
    let query = coral_core::grep::GrepQuery {
        pattern,
        how: if regex {
            coral_core::grep::GrepPattern::Regex
        } else {
            coral_core::grep::GrepPattern::Fixed
        },
        ignore_case,
        paths,
    };
    output::render(&commands::grep::run(repo, &rev, &query).await)
}

async fn dispatch_remote(command: Command, repo: &std::path::Path) -> output::Rendered {
    match command {
        Command::Remotes => output::render(&commands::remote::list(repo).await),
        Command::Remote {
            action,
            name,
            value,
        } => {
            output::render(&commands::remote::manage(repo, &action, &name, value.as_deref()).await)
        }
        Command::Fetch {
            remote,
            prune,
            deepen,
            unshallow,
        } => {
            use coral_core::remote::Deepen;
            let how = match (deepen, unshallow) {
                (Some(commits), _) => Some(Deepen::By { commits }),
                (None, true) => Some(Deepen::All),
                (None, false) => None,
            };
            match how {
                Some(how) => output::render(&commands::remote::deepen(repo, remote, how).await),
                None => output::render(&commands::remote::fetch(repo, remote, prune).await),
            }
        }
        Command::Push {
            remote,
            refspec,
            set_upstream,
            force_with_lease,
            tags,
            delete,
        } => {
            let opts = coral_core::remote::PushOpts {
                remote,
                refspec,
                set_upstream,
                force_with_lease,
                tags,
                delete,
            };
            output::render(&commands::remote::push(repo, opts).await)
        }
        Command::Pull { remote, mode } => {
            output::render_op(&commands::remote::pull(repo, remote, mode).await)
        }
        Command::SshTest { remote, key, agent } => {
            use coral_core::ssh::KeyToTry;
            let key = match (key, agent) {
                (Some(path), _) => KeyToTry::Key {
                    path: typed_path::key_file(repo, &path),
                },
                (None, true) => KeyToTry::Agent,
                (None, false) => KeyToTry::AsConfigured,
            };
            output::render(&commands::remote::ssh_test(repo, remote, key).await)
        }
        // Every other variant is handled before reaching here.
        _ => unreachable!("non-remote command routed to the remote dispatcher"),
    }
}

async fn dispatch_write(command: Command, repo: &std::path::Path) -> output::Rendered {
    match command {
        Command::Commit {
            message,
            amend,
            signoff,
            author,
            allow_empty,
            fixup,
            squash,
            co_authors,
        } => {
            let fold = match (fixup, squash) {
                (Some(target), _) => Some(coral_core::ops::FoldInto {
                    how: coral_core::ops::Fold::Fixup,
                    target,
                }),
                (None, Some(target)) => Some(coral_core::ops::FoldInto {
                    how: coral_core::ops::Fold::Squash,
                    target,
                }),
                (None, None) => None,
            };
            let opts = coral_core::ops::CommitOpts {
                message,
                amend,
                signoff,
                author,
                allow_empty,
                fold,
                co_authors,
            };
            output::render(&commands::write::commit(repo, opts).await)
        }
        Command::Merge { rev, mode, message } => {
            output::render_op(&commands::write::merge(repo, rev, mode, message).await)
        }
        Command::Rebase {
            onto,
            from,
            update_refs,
        } => output::render_op(&commands::write::rebase(repo, onto, from, update_refs).await),
        Command::CherryPick { revs, mainline } => {
            output::render_op(&commands::write::cherry_pick(repo, revs, mainline).await)
        }
        Command::Revert { revs, mainline } => {
            output::render_op(&commands::write::revert(repo, revs, mainline).await)
        }
        Command::Reset { rev, mode } => {
            output::render(&commands::write::reset(repo, rev, mode).await)
        }
        Command::Checkout { rev } => output::render(&commands::write::checkout(repo, rev).await),
        Command::Op { action } => output::render_op(&commands::write::op(repo, action).await),
        Command::BranchCreate { name, at, checkout } => {
            output::render(&commands::write::branch_create(repo, name, at, checkout).await)
        }
        Command::BranchDelete { name, force } => {
            output::render(&commands::write::branch_delete(repo, name, force).await)
        }
        Command::BranchRename { from, to } => {
            output::render(&commands::write::branch_rename(repo, from, to).await)
        }
        Command::TagCreate { name, at, message } => {
            output::render(&commands::write::tag_create(repo, name, at, message).await)
        }
        Command::UnsetUpstream { branch } => {
            output::render(&commands::write::unset_upstream(repo, &branch).await)
        }
        Command::TagDelete { name } => {
            output::render(&commands::write::tag_delete(repo, name).await)
        }
        Command::Stash {
            action,
            index,
            message,
            include_untracked,
            name,
        } => output::render(
            &commands::write::stash(repo, action, index, message, include_untracked, name).await,
        ),
        Command::Conflicts => output::render(&commands::conflicts::list(repo).await),
        Command::ConflictShow { file } => {
            output::render(&commands::conflicts::show(repo, &file).await)
        }
        Command::ConflictResolve { file, how } => {
            output::render(&commands::conflicts::resolve(repo, &file, how).await)
        }
        // Everything that touches the working tree, a linked one, or a file on disk.
        other => dispatch_tree(other, repo).await,
    }
}

/// The second half of the write dispatcher.
///
/// Split for the line count, and along the seam the commands already have: what moves refs
/// is above, what touches the working tree or a file on disk is here.
async fn dispatch_tree(command: Command, repo: &std::path::Path) -> output::Rendered {
    match command {
        Command::WorktreeAdd { path, rev, branch } => {
            let path = typed_path::on_disk(repo, &path);
            output::render(&commands::worktree::add(repo, &path, &rev, branch).await)
        }
        Command::WorktreeRemove { path, force } => {
            let path = typed_path::on_disk(repo, &path);
            output::render(&commands::worktree::remove(repo, &path, force).await)
        }
        Command::SubmoduleAdd {
            url,
            path,
            branch,
            ssh_key,
        } => {
            let new = commands::submodule::NewSubmodule {
                url,
                path,
                branch,
                ssh_key: ssh_key.map(|k| typed_path::key_file(repo, &k)),
            };
            output::render(&commands::submodule::add(repo, &new).await)
        }
        Command::SubmoduleInit { paths, remote } => {
            output::render(&commands::submodule::init(repo, &paths, remote).await)
        }
        Command::Patch { rev, from, out } => {
            let out = typed_path::on_disk(repo, &out);
            output::render(&commands::patch::write(repo, &rev, from.as_deref(), &out).await)
        }
        Command::ApplyPatch { files, no_commit } => {
            let files: Vec<PathBuf> = files.iter().map(|f| typed_path::on_disk(repo, f)).collect();
            output::render_op(&commands::patch::apply(repo, &files, !no_commit).await)
        }
        Command::Rewrite { rev, kind, message } => {
            output::render_op(&commands::rewrite::run(repo, &rev, kind, message).await)
        }
        Command::Undo => output::render(&commands::write::undo(repo).await),
        Command::Redo => output::render(&commands::write::redo(repo).await),
        Command::Journal => output::render(&commands::write::journal(repo).await),
        Command::Stage {
            hunk: Some(hunk),
            file: Some(file),
            edited: Some(edited),
            ..
        } => output::render(&commands::stage::edited(repo, &file, hunk, &edited).await),
        Command::Stage {
            paths,
            hunk,
            file,
            lines,
            ..
        } => output::render(&stage_or_unstage(repo, paths, hunk, file, lines, D::Stage).await),
        Command::Unstage {
            paths,
            hunk,
            file,
            lines,
        } => output::render(&stage_or_unstage(repo, paths, hunk, file, lines, D::Unstage).await),
        Command::Take { rev, stash, paths } => {
            output::render(&commands::stage::take(repo, rev.as_deref(), stash, &paths).await)
        }
        Command::Discard {
            paths,
            hunk,
            file,
            lines,
        } => output::render(&discard(repo, paths, hunk, file, lines).await),
        Command::Remotes
        | Command::Remote { .. }
        | Command::SshTest { .. }
        | Command::Fetch { .. }
        | Command::Push { .. }
        | Command::Pull { .. } => dispatch_remote(command, repo).await,
        // Every read variant is handled by `dispatch` before reaching here.
        _ => unreachable!("read command routed to the write dispatcher"),
    }
}

/// Routes a stage or unstage to the whole-path or partial form.
/// Throws away whole paths, or one hunk of a file.
///
/// A whole path is restored from the index rather than by reversing a patch, which is what
/// `discard` has always meant here. A selection has no such shortcut and goes through the same
/// patch machinery staging does, in reverse.
async fn discard(
    repo: &std::path::Path,
    paths: Vec<String>,
    hunk: Option<usize>,
    file: Option<String>,
    lines: Option<Vec<usize>>,
) -> Result<commands::stage::Staged, coral_core::CoralError> {
    match (hunk, file) {
        (Some(h), Some(f)) => commands::stage::partial(repo, &f, h, lines, D::Discard).await,
        _ => commands::stage::discard(repo, &paths).await,
    }
}

async fn stage_or_unstage(
    repo: &std::path::Path,
    paths: Vec<String>,
    hunk: Option<usize>,
    file: Option<String>,
    lines: Option<Vec<usize>>,
    direction: D,
) -> Result<commands::stage::Staged, coral_core::CoralError> {
    match (hunk, file) {
        (Some(h), Some(f)) => commands::stage::partial(repo, &f, h, lines, direction).await,
        _ => commands::stage::whole(repo, &paths, direction).await,
    }
}

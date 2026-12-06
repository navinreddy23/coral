import type { Verdict } from './types';
import { invoke } from './invoke';
import { open as openDialog } from '@tauri-apps/plugin-dialog';
import { openUrl } from '@tauri-apps/plugin-opener';
import type { GroupColour, Session, TabIcon } from '../state/tabs.svelte';
import type {
  Ancestry,
  ForcePlan,
  Lease,
  AutoFetch,
  Blame,
  ListedCommits,
  Person,
  Deepen,
  KeyToTry,
  Blocks,
  ChangedFile,
  Commit,
  CommitDetail,
  LfsLock,
  Verification,
  Todo,
  ConflictedFile,
  ExternalTools,
  FileDiff,
  FoldInto,
  GitRef,
  Operation,
  OpOutcome,
  SigningConfig,
  SigningFormat,
  SigningKey,
  SigningOverrides,
  SigningScopes,
  Sparse,
  SshConfig,
  SshKey,
  SshOverrides,
  SshScopes,
  SshTest,
  Status,
  StatusCaches,
  Submodule,
  SubmoduleRevision,
  SubmoduleSsh,
  Remote,
  RepoInfo,
  Worktree,
} from './types';

/**
 * The only module that calls `invoke`. Types come from `types.ts`, which Rust generates via
 * ts-rs; the wrappers are hand-written because the binary graph path cannot be described by
 * any generator.
 */
export async function open(path: string): Promise<RepoInfo> {
  return invoke<RepoInfo>('open_repo', { path });
}

/** Which repository to open on launch. Replaced by the tab session later in M5. */
export async function initialRepo(): Promise<string> {
  return invoke<string>('initial_repo');
}

/**
 * Asks for a repository directory.
 *
 * A native picker rather than a text box: a path typed by hand is the one input nobody gets
 * right, and the dialog also confirms the directory exists before we try to open it.
 */
export async function pickRepository(): Promise<string | null> {
  const chosen = await openDialog({
    directory: true,
    multiple: false,
    title: 'Open a repository',
  });
  return typeof chosen === 'string' ? chosen : null;
}

/** A ref together with the graph row it labels, or null when that commit is not in the walk. */
export interface PlacedRef extends GitRef {
  row: number | null;
}

/**
 * Asks for a program to run, such as a particular gpg build.
 *
 * A picker rather than a typed path for the same reason as the repository one: a path typed by
 * hand is the input nobody gets right, and the dialog confirms the file exists.
 */
export async function pickProgram(): Promise<string | null> {
  return pickFile('Choose the signing program');
}

/** Asks for a git binary, for someone whose git is somewhere Coral would not look. */
export async function pickGitProgram(): Promise<string | null> {
  return pickFile('Choose a git executable');
}

async function pickFile(title: string): Promise<string | null> {
  const chosen = await openDialog({ directory: false, multiple: false, title });
  return typeof chosen === 'string' ? chosen : null;
}

/** Every ref, each already resolved to the graph row it labels. */
export function repoRefs(path: string): Promise<PlacedRef[]> {
  return invoke<PlacedRef[]>('repo_refs', { path });
}

/**
 * Where a revision stands relative to the current branch.
 *
 * Asked when a menu opens rather than carried on every ref: it costs an ancestry walk, and
 * only the menu needs the answer.
 */
export function revAncestry(path: string, rev: string): Promise<Ancestry> {
  return invoke<Ancestry>('rev_ancestry', { path, rev });
}

/**
 * A forced push of `branch` to `remote`, or of the branch checked out where a push of it goes,
 * read once: the force is then sent as it was read. Null when there is no such push to make.
 */
export function forcePlan(
  path: string,
  remote: string | null,
  branch: string | null,
): Promise<ForcePlan | null> {
  return invoke<ForcePlan | null>('force_plan', { path, remote, branch });
}

/** Whether the branch has a merge its upstream lacks, which a rebase pull would flatten. */
export function unpushedMerges(path: string): Promise<boolean> {
  return invoke<boolean>('unpushed_merges', { path });
}

/**
 * Which refs a repository's graph is walked from.
 *
 * Both by full ref name, because that is what survives: `origin/main` and a local `main` are
 * one pill in the graph and two different tips.
 */
export interface RepoScope {
  /** The one ref being soloed, or null when the graph is showing everything it is given. */
  solo: string | null;
  /** Refs left out of the walk. Kept while soloing, so leaving solo restores them. */
  hidden: string[];
}

/** What this repository is showing, with any ref it no longer has already taken out. */
export function graphScope(path: string): Promise<RepoScope> {
  return invoke<RepoScope>('graph_scope', { path });
}

/**
 * Sets what this repository shows, answering with what was actually stored.
 *
 * The answer is the pruned scope rather than nothing, so the window cannot come away believing
 * it soloed a branch that has since been deleted and then name it in the banner.
 */
export function setGraphScope(path: string, scope: RepoScope): Promise<RepoScope> {
  return invoke<RepoScope>('set_graph_scope', { path, scope });
}

/**
 * The row a commit sits on, or `null` when it is outside the graph that is loaded.
 *
 * For a commit no ref names: a detached HEAD has a row worth showing and no label to find it
 * by, and the row lookup belongs where the sorted index already is.
 */
export function graphRowOf(path: string, oid: string): Promise<number | null> {
  return invoke<number | null>('graph_row_of', { path, oid });
}

/** Every file the repository holds at one commit, for the panel's "all files" view. */
export function commitTree(path: string, rev: string): Promise<string[]> {
  return invoke<string[]>('commit_tree', { path, rev });
}

/** The repository's submodules. Empty for a repository that declares none. */
export function repoSubmodules(path: string): Promise<Submodule[]> {
  return invoke<Submodule[]>('repo_submodules', { path });
}

/**
 * The repository's working trees, its own first.
 *
 * Always at least one. A repository with only its own tree has nothing to manage, which is
 * what the panel reads this to decide.
 */
export function repoWorktrees(path: string): Promise<Worktree[]> {
  return invoke<Worktree[]>('repo_worktrees', { path });
}

/**
 * The commit a submodule is pinned at, described.
 *
 * Read from inside the submodule, because that is the only place the message lives: the
 * superproject records an object id and nothing else. Null when it has no working copy.
 */
export function submoduleRevision(
  path: string,
  submodule: string,
): Promise<SubmoduleRevision | null> {
  return invoke<SubmoduleRevision | null>('submodule_revision', { path, submodule });
}

/**
 * Which ssh key reaches a submodule's host, and which one it falls back to.
 *
 * A submodule reads none of the superproject's configuration, so the key is handed to it
 * rather than inherited; `key` is null until one is chosen for this submodule alone.
 */
export function submoduleSsh(path: string, submodule: string): Promise<SubmoduleSsh> {
  return invoke<SubmoduleSsh>('submodule_ssh', { path, submodule });
}

/**
 * How to ask for the patch: how much of the file, whether whitespace counts, and whether the
 * size guard still applies.
 *
 * Mirrors `graph::ReadOptions` in Rust. One argument rather than three, because every command
 * that reads a patch carries all of them and a row of bare booleans says nothing about which
 * is which.
 */
export type ReadOptions = {
  wholeFile: boolean;
  ignoreWhitespace: boolean;
  /** False once the reader has been shown the size guard and asked for the contents anyway. */
  guardLarge: boolean;
};

/**
 * Hunks for one file in one commit, or null when the commit did not touch it.
 *
 * One file at a time: a large merge touches thousands, and their patches together are far
 * more than the panel can show or the webview should hold.
 */
export function fileDiff(
  path: string,
  rev: string,
  file: string,
  /** The name it had before, when the commit renamed it. Null otherwise. */
  oldFile: string | null,
  options: ReadOptions,
): Promise<FileDiff | null> {
  return invoke<FileDiff | null>('file_diff', { path, rev, file, oldFile, options });
}

/**
 * Who last changed each line of a file, and in which commit.
 *
 * `oldFile` is the name it had before a rename. Blame takes one path and one revision, and at
 * a revision from before the rename the current name is not in the tree: stepping back through
 * a file's history and asking who wrote a line answered "no such path" without it.
 */
export function fileBlame(
  path: string,
  rev: string,
  file: string,
  oldFile: string | null = null,
  listed: ListedCommits = 'skip',
): Promise<Blame> {
  return invoke<Blame>('file_blame', { path, rev, file, oldFile, listed });
}

/** What to do with part of a file's changes. */
export type Part = 'stage' | 'unstage' | 'discard';

/**
 * Stages, unstages or discards one hunk of a file, or only some of its lines.
 *
 * `lines` indexes the hunk's own lines; empty means the whole hunk.
 */
export function applyPart(
  path: string,
  file: string,
  part: Part,
  hunk: number,
  lines: number[],
  options: ReadOptions,
): Promise<Status> {
  return invoke<Status>('apply_part', { path, file, part, hunk, lines, options });
}

/** Stages one hunk as `text` rewrites its new side, rather than as the working tree has it. */
export function stageEdited(
  path: string,
  file: string,
  hunk: number,
  text: string,
  options: ReadOptions,
): Promise<Status> {
  return invoke<Status>('stage_edited', { path, file, hunk, text, options });
}

/** Deletes files outright: gone from the working tree, and staged as removed if tracked. */
export function deletePaths(
  path: string,
  tracked: string[],
  untracked: string[],
): Promise<Status> {
  return invoke<Status>('delete_paths', { path, tracked, untracked });
}

/** The files that differ between two commits, oldest first. */
export function compareCommits(path: string, from: string, to: string): Promise<ChangedFile[]> {
  return invoke<ChangedFile[]>('compare_commits', { path, from, to });
}

/** One file's diff between two commits. */
export function compareFileDiff(
  path: string,
  from: string,
  to: string,
  file: string,
  /** The name it had at `from`, when it was renamed between the two. Null otherwise. */
  oldFile: string | null,
  options: ReadOptions,
): Promise<FileDiff | null> {
  return invoke<FileDiff | null>('compare_file_diff', { path, from, to, file, oldFile, options });
}

/** The tracked files that differ between a commit and the working tree, staged or not. */
export function changedSince(path: string, rev: string): Promise<ChangedFile[]> {
  return invoke<ChangedFile[]>('changed_since', { path, rev });
}

/** One file's diff between a commit and the working tree. */
export function sinceFileDiff(
  path: string,
  rev: string,
  file: string,
  /** The name it had at `rev`, when it was renamed since. Null otherwise. */
  oldFile: string | null,
  options: ReadOptions,
): Promise<FileDiff | null> {
  return invoke<FileDiff | null>('since_file_diff', { path, rev, file, oldFile, options });
}

/** Where two revisions parted, or null for histories that never met. */
export function mergeBase(path: string, a: string, b: string): Promise<string | null> {
  return invoke<string | null>('merge_base', { path, a, b });
}

/** One file's contents at one revision, for the blame view to put its chunks beside. */
export function fileText(
  path: string,
  rev: string,
  file: string,
  /** The name it had before a rename, for a revision from before it. */
  oldFile: string | null = null,
): Promise<string> {
  return invoke<string>('file_text', { path, rev, file, oldFile });
}

/** The commits that touched one file, newest first, following it across renames. */
export function fileHistory(
  path: string,
  rev: string,
  file: string,
  limit: number,
): Promise<Commit[]> {
  return invoke<Commit[]>('file_history', { path, rev, file, limit });
}

/** The commits that changed lines `from` to `to` of a file as it stands at `rev`. */
export function lineHistory(
  path: string,
  rev: string,
  file: string,
  from: number,
  to: number,
  limit: number,
): Promise<Commit[]> {
  return invoke<Commit[]>('line_history', { path, rev, file, from, to, limit });
}

/**
 * One file's diff in the working tree, staged or not.
 *
 * A different question from `fileDiff`: that asks what a commit changed, this what has changed
 * since. A file can be in both answers with different hunks, which is why the staging panel has
 * two lists.
 */
export function worktreeDiff(
  path: string,
  staged: boolean,
  file: string,
  options: ReadOptions,
): Promise<FileDiff | null> {
  return invoke<FileDiff | null>('worktree_diff', { path, staged, file, options });
}

/**
 * Something to ask the repository to do.
 *
 * Mirrors `actions::Action` in Rust, which is a tagged union because every one of these
 * follows the same snapshot-run-journal path in the engine.
 */
export type Action =
  /** `background` is the window's own timer: never journaled, so undo is left alone. */
  | { kind: 'fetch'; remote: string | null; background?: boolean }
  /** More of a shallow clone's history; moves no ref, so the window rewalks for it. */
  | { kind: 'deepen'; remote: string | null; how: Deepen }
  | {
      kind: 'pull';
      remote: string | null;
      mode: 'ffOnly' | 'merge' | 'rebase';
      /** Stash uncommitted work around the pull and put it back after. */
      autostash?: boolean;
      /** The branch the pull is for: refused with another checked out when it runs. */
      into?: string;
    }
  | {
      kind: 'push';
      remote: string | null;
      setUpstream: boolean;
      /** One ref instead of the current branch, such as `refs/tags/v1.0`. */
      refspec: string | null;
      /** Send every tag as well. Tags travel only when they are asked for. */
      tags: boolean;
      /**
       * Overwrite a tag on the remote, provided nothing has moved it since it was read there.
       * A branch is forced only by `forcePush`, on a lease that was read and shown.
       */
      forceWithLease: boolean;
      /** Remove the named ref from the remote instead of updating it. */
      delete: boolean;
    }
  /** Replace a branch on a remote with what it was when the plan was read, if nothing moved. */
  | { kind: 'forcePush'; lease: Lease }
  | { kind: 'checkout'; rev: string }
  | { kind: 'branchCreate'; name: string; at: string | null; checkout: boolean }
  | { kind: 'branchDelete'; name: string; force: boolean }
  /** Several branches as one undoable step: `merged` with `-d`, `unmerged` with `-D`. */
  | { kind: 'branchDeleteMany'; merged: string[]; unmerged: string[] }
  | { kind: 'branchRename'; from: string; to: string }
  | { kind: 'merge'; rev: string; mode: 'auto' | 'noFf' | 'ffOnly' | 'squash'; into?: string }
  | { kind: 'rebase'; onto: string; from?: string | null; into?: string }
  | { kind: 'cherryPick'; revs: string[]; commit: boolean; mainline?: number }
  | { kind: 'revert'; revs: string[]; mainline?: number }
  | {
      kind: 'stashPush';
      message: string | null;
      /** These files only; everything, new files included, when absent. */
      paths?: string[] | null;
      /** What is staged only. */
      staged?: boolean;
    }
  | { kind: 'stashApply'; index: number; pop: boolean }
  | { kind: 'stashDrop'; index: number }
  /** A branch where the stash was taken, with the stash applied on it and then dropped. */
  | { kind: 'stashBranch'; name: string; index: number }
  | { kind: 'tagCreate'; name: string; at: string | null; message: string | null }
  | { kind: 'tagDelete'; name: string }
  | { kind: 'tagMove'; name: string; at: string }
  | { kind: 'branchFastForward'; name: string; at: string }
  | { kind: 'reset'; rev: string; mode: 'soft' | 'mixed' | 'hard' }
  | { kind: 'rewrite'; rev: string; how: RewriteKind; message: string | null }
  | { kind: 'worktreeAdd'; path: string; rev: string; branch: string | null }
  | { kind: 'worktreeRemove'; path: string; force: boolean }
  | {
      kind: 'submoduleAdd';
      url: string;
      path: string | null;
      branch: string | null;
      key: string | null;
    }
  /** Every submodule when `paths` is empty. */
  | { kind: 'submoduleInit'; paths: string[]; recursive: boolean; remote: boolean }
  | { kind: 'submoduleSetUrl'; path: string; url: string }
  | { kind: 'submoduleSetSshKey'; path: string; key: string | null }
  | { kind: 'submoduleRemove'; path: string; force: boolean }
  | { kind: 'patch'; rev: string; from: string | null; directory: string }
  | { kind: 'applyPatch'; files: string[]; commit: boolean }
  | { kind: 'bisectMark'; verdict: Verdict; rev: string | null }
  | { kind: 'bisectReset' }
  /** Fetch a pull or merge request from the host and check it out as `pr/N` or `mr/N`. */
  | { kind: 'checkoutProposal'; number: number }
  | { kind: 'undo' }
  | { kind: 'redo' };

/** The history edits the commit menu offers, each an interactive rebase underneath. */
export type RewriteKind = 'drop' | 'reword' | 'moveNewer' | 'moveOlder';

export interface ActionOutcome {
  what: string;
  /** The operation stopped on conflicts and the worktree needs attention. */
  conflicted: boolean;
  /** The operation is still in progress, conflicted or not: a patch that did not apply stops with none. */
  stopped: boolean;
  /** git's own words, when there are any. "Already up to date" is the one worth showing. */
  message: string;
}

export function runAction(path: string, action: Action): Promise<ActionOutcome> {
  return invoke<ActionOutcome>('repo_action', { path, action });
}

/** The operation in progress, and what its two sides are called. */
export function repoOperation(path: string): Promise<Operation> {
  return invoke<Operation>('repo_operation', { path });
}

/** Files still needing a decision. */
export function repoConflicts(path: string): Promise<ConflictedFile[]> {
  return invoke<ConflictedFile[]>('repo_conflicts', { path });
}

/** One conflicted file broken into agreeing and disagreeing regions. */
export function conflictBlocks(path: string, file: string): Promise<Blocks> {
  return invoke<Blocks>('conflict_blocks', { path, file });
}

/** How the user chose to settle one file. */
export type Choice =
  | { kind: 'ours' }
  | { kind: 'theirs' }
  | { kind: 'delete' }
  | { kind: 'content'; text: string }
  /** The file as it stands: for a conflict rerere resolved, the recorded answer. */
  | { kind: 'kept' };

/** The per-repository switches that are git configuration: `repoconfig.rs`. */
export interface RepoConfig {
  rerere: boolean;
  caches: StatusCaches;
  sparse: Sparse;
  /** Where `ABC-123` in a message links to, with `{key}` in it. */
  tracker: string | null;
  /** How often this repository is fetched, when it is not the window's own interval. */
  autoFetch: AutoFetch | null;
  /** Commits made here are signed off unless the box is cleared: `coral.signOff`. */
  signsOff: boolean;
}

export function repoConfig(path: string): Promise<RepoConfig> {
  return invoke<RepoConfig>('repo_config', { path });
}

export function repoSetRerere(path: string, on: boolean): Promise<RepoConfig> {
  return invoke<RepoConfig>('repo_set_rerere', { path, on });
}

export function repoSetUntrackedCache(path: string, on: boolean): Promise<RepoConfig> {
  return invoke<RepoConfig>('repo_set_untracked_cache', { path, on });
}

export function repoSetFsmonitor(path: string, on: boolean): Promise<RepoConfig> {
  return invoke<RepoConfig>('repo_set_fsmonitor', { path, on });
}

/** Checks out these folders and the top-level files, and nothing else. */
export function repoSetSparse(path: string, folders: string[]): Promise<RepoConfig> {
  return invoke<RepoConfig>('repo_set_sparse', { path, folders });
}

export function repoDisableSparse(path: string): Promise<RepoConfig> {
  return invoke<RepoConfig>('repo_disable_sparse', { path });
}

/** The folders directly inside `under` at HEAD, or at the top when it is null. */
export function repoFolders(path: string, under: string | null): Promise<string[]> {
  return invoke<string[]>('repo_folders', { path, under });
}

export function resolveConflict(path: string, file: string, choice: Choice): Promise<void> {
  return invoke<void>('resolve_conflict', { path, file, choice });
}

/** Continues, aborts, or skips the operation in progress. */
export function operationStep(
  path: string,
  step: 'continue' | 'abort' | 'skip',
  message: string | null = null,
): Promise<OpOutcome> {
  return invoke<OpOutcome>('operation_step', { path, step, message });
}

/** The provider behind a remote, as identified from its URL or declared for it. */
export interface Host {
  kind: 'github' | 'gitlab' | 'gitea' | 'bitbucket' | 'azure';
  origin: string;
  owner: string;
  repo: string;
}

/** Which stored token a host is reached with. */
export type TokenSource = 'none' | 'profile' | 'shared';

export interface HostView {
  host: Host | null;
  /** Why no host was identified. Not an error: plain git still works without one. */
  detail: string | null;
  /**
   * `profile` is this profile's own token, which no other profile can see. `shared` is the
   * one every profile falls back to, and the only one the command line writes.
   */
  token: TokenSource;
  /** The server the remote names when its kind could not be told, for the window to ask. */
  unplaced?: string | null;
}

/** Says what kind of host a server is, for one its name does not give away. */
export function hostingDeclare(
  path: string,
  hostname: string,
  kind: Host['kind'] | null,
): Promise<HostView> {
  return invoke<HostView>('hosting_declare', { path, hostname, kind });
}

export type PrState = 'open' | 'draft' | 'merged' | 'closed';

/** A pull request on GitHub, or a merge request on GitLab. */
export interface PullRequest {
  number: number;
  title: string;
  state: PrState;
  author: string;
  sourceBranch: string;
  targetBranch: string;
  webUrl: string;
  updatedAt: string;
  /** The commit at the tip of the source branch, which checks run on. Empty if unknown. */
  headSha: string;
}

/** Where a commit's checks stand, worst first. */
export type CheckState = 'failing' | 'running' | 'passing' | 'none';

/** What a proposal's checks came to. */
export interface Checks {
  state: CheckState;
  /** The whole of it in a few words, such as "3 of 4 checks passed". */
  summary: string;
  /** Where to see them: the first failure, or else the first still running. */
  url: string | null;
}

export function hostingChecks(path: string, number: number, sha: string): Promise<Checks> {
  return invoke<Checks>('hosting_checks', { path, number, sha });
}

/** What a review concluded, when it concluded anything. */
export type ReviewVerdict = 'approved' | 'changesRequested';

/** One thing somebody said on a proposal. Mirrors `coral_hosting::review::Remark`. */
export interface Remark {
  author: string;
  /** Markdown, as written. Empty for a bare approval. */
  body: string;
  /** ISO 8601, as the provider gave it. */
  at: string;
  verdict: ReviewVerdict | null;
  /** The file and line of the diff it is about, for a comment left on one. */
  path: string | null;
  line: number | null;
}

/** What to say back. Mirrors `coral_hosting::review::Reply`. */
export type Reply =
  | { kind: 'comment'; body: string }
  | { kind: 'approve'; body: string }
  | { kind: 'requestChanges'; body: string };

/** Everything said on a proposal, oldest first. */
export function hostingReview(path: string, number: number): Promise<Remark[]> {
  return invoke<Remark[]>('hosting_review', { path, number });
}

/** Comments on a proposal, approves it, or asks for changes. */
export function hostingReply(path: string, number: number, reply: Reply): Promise<void> {
  return invoke<void>('hosting_reply', { path, number, reply });
}

export function hostingStatus(path: string): Promise<HostView> {
  return invoke<HostView>('hosting_status', { path });
}

export function hostingLogin(path: string, tokenValue: string): Promise<HostView> {
  return invoke<HostView>('hosting_login', { path, tokenValue });
}

export function hostingLogout(path: string): Promise<HostView> {
  return invoke<HostView>('hosting_logout', { path });
}

/** Opens a pull or merge request on the host, and answers with the one it made. */
export function hostingCreate(
  path: string,
  title: string,
  body: string,
  source: string,
  target: string,
  draft: boolean,
): Promise<PullRequest> {
  return invoke<PullRequest>('hosting_create', { path, title, body, source, target, draft });
}

export function hostingPullRequests(path: string): Promise<PullRequest[]> {
  return invoke<PullRequest[]>('hosting_pull_requests', { path });
}

/**
 * Opens a link in the user's browser.
 *
 * The webview must not navigate there itself: a pull request page would replace the whole
 * window, and there is no way back from it.
 */
export function openInBrowser(url: string): Promise<void> {
  return openUrl(url);
}

/** The todo list an interactive rebase onto `onto` would start from, oldest first. */
export function rebaseTodo(path: string, onto: string, autosquash = false): Promise<Todo> {
  return invoke<Todo>('rebase_todo', { path, onto, autosquash });
}

/** Runs an interactive rebase against a todo the user has decided. */
export function rebaseStart(path: string, onto: string, todo: Todo): Promise<ActionOutcome> {
  return invoke<ActionOutcome>('rebase_start', { path, onto, todo });
}

/* The tab session. Every one of these answers with the whole session, so the caller replaces
   what it holds rather than trying to apply a change to it. */
export const session = {
  get: (): Promise<Session> => invoke<Session>('session_get'),
  open: (path: string): Promise<Session> => invoke<Session>('tab_open', { path }),
  close: (id: number): Promise<Session> => invoke<Session>('tab_close', { id }),
  activate: (id: number): Promise<Session> => invoke<Session>('tab_activate', { id }),
  group: (name: string, ids: number[]): Promise<Session> =>
    invoke<Session>('tab_group', { name, ids }),
  ungroup: (id: number): Promise<Session> => invoke<Session>('tab_ungroup', { id }),
  /** Moves a tab into a group, out of one, or in front of another. */
  move: (id: number, group: number | null, before: number | null): Promise<Session> =>
    invoke<Session>('tab_move', { id, group, before }),
  collapse: (id: number, collapsed: boolean): Promise<Session> =>
    invoke<Session>('group_collapse', { id, collapsed }),
  /** Shows a submodule inside the tab that declares it, rather than in a tab of its own. */
  enterSubmodule: (id: number, path: string): Promise<Session> =>
    invoke<Session>('tab_enter_submodule', { id, path }),
  leaveSubmodule: (id: number): Promise<Session> =>
    invoke<Session>('tab_leave_submodule', { id }),
  /** Sets the picture on a tab; null puts it back to the window's default. */
  icon: (id: number, icon: TabIcon | null): Promise<Session> =>
    invoke<Session>('tab_icon', { id, icon }),
  rename: (id: number, name: string): Promise<Session> =>
    invoke<Session>('group_rename', { id, name }),
  recolour: (id: number, colour: GroupColour): Promise<Session> =>
    invoke<Session>('group_recolour', { id, colour }),
  /** Dissolves a group, leaving its tabs open. */
  dissolve: (id: number): Promise<Session> => invoke<Session>('group_dissolve', { id }),
  closeGroup: (id: number): Promise<Session> => invoke<Session>('group_close', { id }),
};

/* Remotes. Editing one changes configuration rather than a ref, so none of it goes through the
   undo journal, and every edit answers with the whole list. */
export type RemoteEdit =
  | { kind: 'add'; name: string; url: string }
  | { kind: 'remove'; name: string }
  | { kind: 'rename'; name: string; to: string }
  | { kind: 'setUrl'; name: string; url: string }
  | { kind: 'prune'; name: string };

export function remoteList(path: string): Promise<Remote[]> {
  return invoke<Remote[]>('remote_list', { path });
}

/** Whether a remote has a tag, asked of the remote: nothing local records which tags it has. */
export function remoteHasTag(path: string, remote: string, tag: string): Promise<boolean> {
  return invoke<boolean>('remote_has_tag', { path, remote, tag });
}

/** The repository's commit message template without its comment lines, or null. */
export function commitTemplate(path: string): Promise<string | null> {
  return invoke<string | null>('commit_template', { path });
}

/** Stops tracking a file and ignores it, leaving it on disk. */
export function stopTracking(path: string, file: string): Promise<void> {
  return invoke<void>('stop_tracking', { path, file });
}

/** Adds a line to the repository's `.gitignore`: one file exactly, or a pattern as written. */
export function ignore(
  path: string,
  what: { kind: 'file'; file: string } | { kind: 'pattern'; pattern: string },
): Promise<void> {
  return invoke<void>('ignore', { path, what });
}

/** Makes a local branch track a remote's branch, which pull and push then use. */
export function branchSetUpstream(path: string, branch: string, upstream: string): Promise<void> {
  return invoke<void>('branch_set_upstream', { path, branch, upstream });
}

/** Stops a branch following anything. */
export function branchUnsetUpstream(path: string, branch: string): Promise<void> {
  return invoke<void>('branch_unset_upstream', { path, branch });
}

/** The local branches `into` has every commit of, bar itself and the one checked out. */
export function branchesMerged(path: string, into: string): Promise<string[]> {
  return invoke<string[]>('branches_merged', { path, into });
}

export function remoteEdit(path: string, edit: RemoteEdit): Promise<Remote[]> {
  return invoke<Remote[]>('remote_edit', { path, edit });
}

/**
 * Where a commit is served on the web, or null when the remote is not a host we recognise.
 *
 * Null rather than an error: an internal git server has no web address to offer, and that is
 * not worth a dialog.
 */
export function commitUrl(
  path: string,
  oid: string,
  remote: string | null,
): Promise<string | null> {
  return invoke<string | null>('commit_url', { path, oid, remote });
}

/**
 * Asks for a directory, starting in `startIn` where the caller has one to offer.
 *
 * Without it the picker opens wherever the process started — the terminal Coral was launched
 * from, or the home directory — and every one of these questions is about the repository that
 * is open. Writing a patch out of it meant navigating back to it first, every time.
 */
export async function pickDirectory(title: string, startIn?: string): Promise<string | null> {
  const chosen = await openDialog({
    directory: true,
    multiple: false,
    title,
    ...(startIn === undefined ? {} : { defaultPath: startIn }),
  });
  return typeof chosen === 'string' ? chosen : null;
}

/**
 * Patch files to apply, in the order the dialog returns them.
 *
 * A series is several files that must land oldest first, and git names them `0001-`, `0002-`
 * and so on for exactly that reason, so the list is sorted rather than taken as it comes: a
 * file dialog's order is its own business and a series applied out of order fails on the
 * second patch.
 */
export async function pickPatchFiles(title: string, startIn?: string): Promise<string[]> {
  const chosen = await openDialog({
    multiple: true,
    title,
    filters: [{ name: 'Patches', extensions: ['patch', 'diff', 'eml', 'mbox', 'txt'] }],
    ...(startIn === undefined ? {} : { defaultPath: startIn }),
  });
  const files = Array.isArray(chosen) ? chosen : typeof chosen === 'string' ? [chosen] : [];
  return [...files].sort((a, b) => a.localeCompare(b, undefined, { numeric: true }));
}

/** The worktree, and the two things that change it. */
export function repoStatus(path: string): Promise<Status> {
  return invoke<Status>('repo_status', { path });
}

export function stagePaths(path: string, paths: string[], stage: boolean): Promise<Status> {
  return invoke<Status>('stage_paths', { path, paths, stage });
}

/**
 * Throws away working-tree changes.
 *
 * Two lists, because the two are not the same act: `restore` goes back to what HEAD holds and
 * could be recovered from the object database if it ever came to it, while `remove` is deleted
 * from disk and has never existed anywhere else. The caller decides which path goes in which,
 * so that nothing is deleted the user was not asked about by name.
 */
export function discardPaths(
  path: string,
  restore: string[],
  remove: string[],
): Promise<Status> {
  return invoke<Status>('discard_paths', { path, restore, remove });
}

/** Where taken files come from: a commit, or a stash entry. */
export type TakeFrom = { kind: 'commit'; rev: string } | { kind: 'stash'; index: number };

/** Writes files into the working tree as `from` has them, staging nothing. */
export function takePaths(path: string, from: TakeFrom, files: string[]): Promise<Status> {
  return invoke<Status>('take_paths', { path, from, files });
}

/** Records what is staged; with `fold`, as a fixup or squash of an earlier commit. */
export function commitStaged(
  path: string,
  message: string,
  amend: boolean,
  fold: FoldInto | null = null,
  signoff = false,
  /** Others who wrote it, each as `Name <email>`, recorded as `Co-authored-by` trailers. */
  coAuthors: string[] = [],
): Promise<Status> {
  return invoke<Status>('commit_staged', { path, message, amend, fold, signoff, coAuthors });
}

/** Who wrote the repository's recent commits, most active first, as `.mailmap` names them. */
export function recentAuthors(path: string): Promise<Person[]> {
  return invoke<Person[]>('recent_authors', { path });
}

/**
 * How a revision's files are listed.
 *
 * Mirrors `commit::Listing` in Rust. A stash made with `-u` keeps its untracked files in a
 * third parent that a diff against the first never reaches, and only `git stash show` reads
 * all three. It takes any merge for a stash and answers nonsense for one, so the window says
 * which it is rather than letting the engine guess.
 */
export type Listing = 'commit' | 'stash';

/**
 * What undo and redo would do next.
 *
 * Mirrors `actions::JournalView` in Rust. The journal is a file beside the repository, so the
 * window has no other way to know whether either button has anything to act on.
 */
export type JournalView = { undo: string | null; redo: string | null };

/** The two ends of the undo journal, for the buttons that offer them. */
export function repoJournal(path: string): Promise<JournalView> {
  return invoke<JournalView>('repo_journal', { path });
}

/** Everything the detail panel shows for one commit. */
export function commitDetail(
  path: string,
  rev: string,
  listing: Listing = 'commit',
): Promise<CommitDetail> {
  return invoke<CommitDetail>('commit_detail', { path, rev, listing });
}

/** Puts files matching `pattern` in Git LFS from now on. */
export function lfsTrack(path: string, pattern: string): Promise<void> {
  return invoke<void>('lfs_track', { path, pattern });
}

/** Which of these files LFS already keeps. */
export function lfsKept(path: string, files: string[]): Promise<string[]> {
  return invoke<string[]>('lfs_kept', { path, files });
}

/** The locks on the LFS server, or null for a repository that keeps nothing in LFS. */
export function lfsLocks(path: string): Promise<LfsLock[] | null> {
  return invoke<LfsLock[] | null>('lfs_locks', { path });
}

/** Locks a file on the LFS server. */
export function lfsLock(path: string, file: string): Promise<void> {
  return invoke<void>('lfs_lock', { path, file });
}

/** Releases a lock on the LFS server; `force` releases somebody else's. */
export function lfsUnlock(path: string, file: string, force: boolean): Promise<void> {
  return invoke<void>('lfs_unlock', { path, file, force });
}

/** The note on a commit, or null. */
export function commitNote(path: string, rev: string): Promise<string | null> {
  return invoke<string | null>('commit_note', { path, rev });
}

/** Sets the note on a commit; empty text removes it. */
export function setNote(path: string, rev: string, text: string): Promise<void> {
  return invoke<void>('set_note', { path, rev, text });
}

/** What git makes of a commit's signature. Asked for apart from the detail, which it can outlast. */
export function commitVerification(path: string, rev: string): Promise<Verification> {
  return invoke<Verification>('commit_verification', { path, rev });
}

/* Commit signing. A key belongs to a repository, not to a person: the app-level settings are
   the default and a repository overrides them, which is how git's own config is layered. */
export function signingRead(path: string): Promise<SigningScopes> {
  return invoke<SigningScopes>('signing_read', { path });
}

/** `read` is what the form was filled from, so only what it changed is written; null writes all. */
export function signingSetApp(
  path: string,
  config: SigningConfig,
  read: SigningConfig | null,
): Promise<SigningScopes> {
  return invoke<SigningScopes>('signing_set_app', { path, config, read });
}

/** `shown` is the format the form showed, which a program it leaves unnamed is for. */
export function signingSetRepo(
  path: string,
  overrides: SigningOverrides,
  read: SigningOverrides | null,
  shown: SigningFormat,
): Promise<SigningScopes> {
  return invoke<SigningScopes>('signing_set_repo', { path, overrides, read, shown });
}

export function signingKeys(format: SigningFormat, program: string): Promise<SigningKey[]> {
  return invoke<SigningKey[]>('signing_keys', { format, program });
}

export function signingGenerate(
  path: string,
  program: string,
  passphrase: string,
): Promise<SigningKey> {
  return invoke<SigningKey>('signing_generate', { path, program, passphrase });
}

/* How git reaches an ssh server, layered the same way signing is: an app-level default that
   every repository inherits, and a per-repository override. */
export function sshRead(path: string): Promise<SshScopes> {
  return invoke<SshScopes>('ssh_read', { path });
}

export function sshReadApp(): Promise<SshConfig> {
  return invoke<SshConfig>('ssh_read_app');
}

/** `read` is what the form was filled from, so only what it changed is written; null writes all. */
export function sshSetApp(path: string, config: SshConfig, read: SshConfig | null): Promise<SshScopes> {
  return invoke<SshScopes>('ssh_set_app', { path, config, read });
}

export function sshSetRepo(
  path: string,
  overrides: SshOverrides,
  read: SshOverrides | null,
): Promise<SshScopes> {
  return invoke<SshScopes>('ssh_set_repo', { path, overrides, read });
}

export function sshKeys(): Promise<SshKey[]> {
  return invoke<SshKey[]>('ssh_keys');
}

export function sshGenerate(
  name: string,
  comment: string,
  passphrase: string,
): Promise<SshKey> {
  return invoke<SshKey>('ssh_generate', { name, comment, passphrase });
}

/** Describes a file chosen as a private key, or refuses it with the reason. */
export function sshKeyAt(path: string): Promise<SshKey> {
  return invoke<SshKey>('ssh_key_at', { path });
}

/** Lets ssh accept this key for this host the next time it asks, for as long as the app runs. */
export function sshTrustHostKey(host: string, fingerprint: string): Promise<void> {
  return invoke<void>('ssh_trust_host_key', { host, fingerprint });
}

/** Tries a key against a repository's remotes, or the one named, without saving it. */
export function sshTest(path: string, remote: string | null, key: KeyToTry): Promise<SshTest[]> {
  return invoke<SshTest[]>('ssh_test', { path, remote, key });
}

/** The folder ssh keys are kept in, which is where the key picker opens. */
export function sshDirectory(): Promise<string> {
  return invoke<string>('ssh_directory');
}

/**
 * Asks for a private key file, anywhere on disk.
 *
 * No extension filter: private keys usually have none, and on Windows they are kept wherever
 * their owner put them, which is the reason this picker exists.
 */
export async function pickSshKey(startIn?: string): Promise<string | null> {
  const chosen = await openDialog({
    directory: false,
    multiple: false,
    title: 'Choose a private key',
    ...(startIn === undefined ? {} : { defaultPath: startIn }),
  });
  return typeof chosen === 'string' ? chosen : null;
}

/** A public key's own text, which is what a host asks to be pasted in. */
export function sshPublicKey(path: string): Promise<string> {
  return invoke<string>('ssh_public_key', { path });
}

/** What this build of Coral is: the version, the commit behind it, and whether it is a debug build. */
export interface AppVersion {
  number: string;
  commit: string | null;
  debug: boolean;
}

/** How many patch files a range would write, asked before anything is written. */
export function patchRangeSize(path: string, from: string, to: string): Promise<number> {
  return invoke<number>('patch_range_size', { path, from, to });
}

export function appVersion(): Promise<AppVersion> {
  return invoke<AppVersion>('app_version');
}


/** What `tools.json` holds: the editor's command line, empty for the desktop's own choice. */
export interface ToolSettings {
  editor: string;
  actions: CustomAction[];
}

/** A command line of the user's own; see `tool.rs`. */
export interface CustomAction {
  id: string;
  name: string;
  command: string;
  on: 'repository' | 'commit' | 'file';
}

/** What an action is being run on. */
export interface ActionContext {
  commit?: string | null;
  branch?: string | null;
  file?: string | null;
}

export interface ActionRun {
  success: boolean;
  /** The last of what it printed; the whole of it is in the activity log. */
  output: string;
}

export function toolsSetActions(actions: CustomAction[]): Promise<ToolSettings> {
  return invoke<ToolSettings>('tools_set_actions', { actions });
}

/** Runs a saved action by its id; the window never sends a command line to run. */
export function actionRun(path: string, id: string, context: ActionContext): Promise<ActionRun> {
  return invoke<ActionRun>('action_run', { path, id, context });
}

export interface ToolsView {
  settings: ToolSettings;
  /** What git has configured in the repository asked about. */
  external: ExternalTools;
}

export function toolsRead(path: string | null): Promise<ToolsView> {
  return invoke<ToolsView>('tools_read', { path });
}

export function toolsSetEditor(editor: string): Promise<ToolSettings> {
  return invoke<ToolSettings>('tools_set_editor', { editor });
}

export function openInEditor(path: string, file: string, line: number | null = null): Promise<void> {
  return invoke<void>('open_in_editor', { path, file, line });
}

/** Which change of a file the diff tool is shown. */
export type DiffOf = { kind: 'unstaged' } | { kind: 'staged' } | { kind: 'commit'; rev: string };

export function openDifftool(path: string, file: string, of: DiffOf): Promise<void> {
  return invoke<void>('open_difftool', { path, file, of });
}

export function openMergetool(path: string, file: string): Promise<void> {
  return invoke<void>('open_mergetool', { path, file });
}

/** An issue on the repository's host, or a work item on Azure DevOps. */
export interface Issue {
  number: number;
  title: string;
  state: 'open' | 'closed';
  webUrl: string;
}

export interface IssueView {
  issue: Issue;
  /** A branch to work on it in: its number and the first words of its title. */
  branch: string;
}

export function hostingIssue(path: string, number: number): Promise<IssueView> {
  return invoke<IssueView>('hosting_issue', { path, number });
}

export function repoSetTracker(path: string, url: string | null): Promise<RepoConfig> {
  return invoke<RepoConfig>('repo_set_tracker', { path, url });
}

export function repoSetAutoFetch(path: string, to: AutoFetch | null): Promise<RepoConfig> {
  return invoke<RepoConfig>('repo_set_auto_fetch', { path, to });
}

export function repoSetSignsOff(path: string, on: boolean): Promise<RepoConfig> {
  return invoke<RepoConfig>('repo_set_signs_off', { path, on });
}

/** One open repository's requests still waiting on somebody, for the Start page. */
export interface RepoRequests {
  path: string;
  host: Host | null;
  requests: PullRequest[];
  /** Why there are none to show, when that is not simply that there are none. */
  problem: string | null;
}

/** The open requests in every repository open in a tab, each asked of its own host. */
export function hostingEverywhere(): Promise<RepoRequests[]> {
  return invoke<RepoRequests[]>('hosting_everywhere');
}

/** Drafting commit messages with Claude: on or off, the model, and whether a key is kept. */
export interface AssistView {
  enabled: boolean;
  model: string;
  hasKey: boolean;
  defaultModel: string;
}

/** A drafted message, split as the commit box holds it. */
export interface Draft {
  summary: string;
  body: string;
  /** The model that wrote it, which a fallback can make different from the one asked. */
  model: string;
}

export function assistRead(): Promise<AssistView> {
  return invoke<AssistView>('assist_read');
}

export function assistSet(enabled: boolean, model: string): Promise<AssistView> {
  return invoke<AssistView>('assist_set', { enabled, model });
}

/** Keeps a key in the keyring, or forgets it with null. The key is never read back. */
export function assistSetKey(key: string | null): Promise<AssistView> {
  return invoke<AssistView>('assist_set_key', { key });
}

export function assistDraft(path: string): Promise<Draft> {
  return invoke<Draft>('assist_draft', { path });
}

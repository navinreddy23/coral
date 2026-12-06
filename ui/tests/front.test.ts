import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

/**
 * Every call to the engine waits here until the test answers it, so a test can change which
 * repository is in front while a read is still out — which is the moment the leak happened.
 */
type Call = { command: string; resolve: (value: unknown) => void };
const calls: Call[] = [];
const invoke = vi.fn(
  (command: string) => new Promise((resolve) => calls.push({ command, resolve })),
);
vi.mock('../src/ipc/invoke', () => ({
  invoke: (command: string) => invoke(command),
  isPreview: () => false,
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));

import { front } from '../src/state/front';
import { RefsState } from '../src/state/refs.svelte';
import { StashesState } from '../src/state/stashes.svelte';
import { WorktreesState } from '../src/state/worktrees.svelte';
import { WorktreeState } from '../src/state/worktree.svelte';
import { RemotesState } from '../src/state/remotes.svelte';
import { HostingState } from '../src/state/hosting.svelte';
import { BisectState } from '../src/state/bisect.svelte';
import { LfsState } from '../src/state/lfs.svelte';
import { RepoConfigState } from '../src/state/repoconfig.svelte';
import { ToolsState } from '../src/state/tools.svelte';
import { SigningState } from '../src/state/signing.svelte';
import { SshState } from '../src/state/ssh.svelte';
import { MergeState } from '../src/state/merge.svelte';
import { ScopeState } from '../src/state/scope.svelte';
import { ReflogState } from '../src/state/reflog.svelte';
import { GraphState } from '../src/state/graph.svelte';

/** What the repository being left answers with: something of its own, easy to recognise. */
const LEFT: Record<string, unknown> = {
  repo_refs: [{ name: 'refs/tags/work-v1', short: 'work-v1', kind: { kind: 'tag' }, row: 0 }],
  repo_submodules: [{ name: 'lib', path: 'lib' }],
  repo_stashes: [{ index: 0, message: 'work stash' }],
  repo_worktrees: [{ path: '/work', main: true }],
  repo_status: { files: [] },
  remote_list: [{ name: 'work-origin' }],
  hosting_status: { host: null, token: 'none' },
  repo_bisection: { terms: { bad: 'bad', good: 'good' }, verdicts: [], good: [], skipped: [], bad: null },
  lfs_locks: [{ path: 'big.bin' }],
  repo_config: { rerere: true },
  tools_read: { settings: { editor: '' }, external: { diff: 'meld', merge: 'meld' } },
  signing_read: { effective: null, global: null, local: null },
  ssh_read: { effective: { useAgent: true }, global: {}, local: { signsIn: { kind: 'inherit' } } },
  ssh_keys: [],
  repo_operation: { state: 'merging' },
  repo_conflicts: [{ path: 'a.txt' }],
  graph_scope: { solo: 'work-only', hidden: [] },
  repo_reflog: [{ oid: 'a'.repeat(40), message: 'work reflog' }],
};

/** Answers every call that is out, and every call those answers lead to. */
async function answerEverything(): Promise<void> {
  for (let round = 0; round < 10; round++) {
    await Promise.resolve();
    const out = calls.splice(0);
    for (const call of out) call.resolve(LEFT[call.command] ?? null);
    await new Promise((r) => setTimeout(r, 0));
  }
}

/** Each store, how it is asked about a repository, and what it shows once it has read one. */
const STORES = [
  {
    name: 'refs (the tags, branches and submodules in the sidebar)',
    make: () => new RefsState(),
    load: (s: RefsState, path: string) => s.load(path),
    shown: (s: RefsState) => [...s.all, ...s.submodules],
  },
  {
    name: 'stashes',
    make: () => new StashesState(),
    load: (s: StashesState, path: string) => s.load(path),
    shown: (s: StashesState) => s.list,
  },
  {
    name: 'working trees',
    make: () => new WorktreesState(),
    load: (s: WorktreesState, path: string) => s.load(path),
    shown: (s: WorktreesState) => s.all,
  },
  {
    name: 'the working copy',
    make: () => new WorktreeState(),
    load: (s: WorktreeState, path: string) => s.load(path),
    shown: (s: WorktreeState) => (s.status === null ? [] : [s.status]),
  },
  {
    name: 'remotes',
    make: () => new RemotesState(),
    load: (s: RemotesState, path: string) => s.load(path),
    shown: (s: RemotesState) => s.list,
  },
  {
    name: 'the host',
    make: () => new HostingState(),
    load: (s: HostingState, path: string) => s.load(path),
    shown: (s: HostingState) => (s.view === null ? [] : [s.view]),
  },
  {
    name: 'the bisect bar',
    make: () => new BisectState(),
    load: (s: BisectState, path: string) => s.load(path),
    shown: (s: BisectState) => (s.current === null ? [] : [s.current]),
  },
  {
    name: 'LFS locks',
    make: () => new LfsState(),
    load: (s: LfsState, path: string) => s.load(path),
    shown: (s: LfsState) => s.locks ?? [],
  },
  {
    name: 'the repository pane',
    make: () => new RepoConfigState(),
    load: (s: RepoConfigState, path: string) => s.load(path),
    shown: (s: RepoConfigState) => (s.config === null ? [] : [s.config]),
  },
  {
    name: 'external tools',
    make: () => new ToolsState(),
    load: (s: ToolsState, path: string) => s.load(path),
    shown: (s: ToolsState) => (s.view === null ? [] : [s.view]),
  },
  {
    name: 'signing settings',
    make: () => new SigningState(),
    load: (s: SigningState, path: string) => s.load(path),
    shown: (s: SigningState) => (s.scopes === null ? [] : [s.scopes]),
  },
  {
    name: 'ssh settings',
    make: () => new SshState(),
    load: (s: SshState, path: string) => s.load(path),
    shown: (s: SshState) => (s.scopes === null ? [] : [s.scopes]),
  },
  {
    name: 'the merge tool',
    make: () => new MergeState(),
    load: (s: MergeState, path: string) => s.load(path),
    shown: (s: MergeState) => (s.operation === null ? [] : [s.operation]),
  },
  {
    name: 'what the graph is narrowed to',
    make: () => new ScopeState(),
    load: (s: ScopeState, path: string) => s.load(path),
    shown: (s: ScopeState) => (s.solo === null ? [] : [s.solo]),
  },
  {
    name: 'the reflog',
    make: () => new ReflogState(),
    load: (s: ReflogState, path: string) => s.load(path),
    shown: (s: ReflogState) => s.entries,
  },
] as const;

beforeEach(() => {
  calls.length = 0;
  invoke.mockClear();
  front.reset();
});
afterEach(() => front.reset());

describe('the repository in front', () => {
  it('admits anything until a window governs it, as a store used on its own needs', () => {
    expect(front.admits('/work')).toBe(true);
  });

  it('admits only the repository in front once one is set', () => {
    front.set('/personal');
    expect(front.admits('/personal')).toBe(true);
    expect(front.admits('/work')).toBe(false);
    expect(front.admits('')).toBe(false);
  });

  it('admits the path the engine opened it as, beside the one the tab asked for', () => {
    front.set('/home/me/personal/');
    front.alias('/home/me/personal');
    expect(front.admits('/home/me/personal')).toBe(true);
    expect(front.admits('/home/me/personal/')).toBe(true);
  });

  it('admits nothing while a profile is being changed', () => {
    front.set('/work');
    front.set('');
    front.alias('/work');
    expect(front.admits('/work')).toBe(false);
  });
});

describe.each(STORES)('$name', (store) => {
  it('keeps nothing it read about a repository that was left while it was reading', async () => {
    // The profile switch: work was in front and still being read when personal took its place.
    // Before, the answer about work landed anyway, under personal's name.
    const s = store.make() as never;
    front.set('/work');
    const reading = store.load(s, '/work');
    front.set('/personal');
    await answerEverything();
    await reading;
    expect(store.shown(s)).toEqual([]);
  });

  it('asks nothing about a repository that is not in front', async () => {
    // The rest of a load that began before the switch asks every store about work again once
    // its walk ends. The last one asked used to win.
    const s = store.make() as never;
    front.set('/personal');
    const reading = store.load(s, '/work');
    await answerEverything();
    await reading;
    expect(invoke).not.toHaveBeenCalled();
    expect(store.shown(s)).toEqual([]);
  });

  it('still reads the repository in front', async () => {
    const s = store.make() as never;
    front.set('/work');
    const reading = store.load(s, '/work');
    await answerEverything();
    await reading;
    expect(store.shown(s)).not.toEqual([]);
  });
});

describe('the graph', () => {
  it('does not start walking a repository that is not in front', async () => {
    const graph = new GraphState();
    front.set('/personal');
    await graph.open('/work');
    expect(invoke).not.toHaveBeenCalled();
    expect(graph.frame).toBeNull();
    expect(graph.loading).toBe(false);
  });
});

describe('the settings panes, changed to another repository', () => {
  /** Read `/work`, then put `/personal` in front and start reading it, leaving that read out. */
  async function changedTo<S extends { load: (path: string) => Promise<void> }>(s: S) {
    front.set('/work');
    const first = s.load('/work');
    await answerEverything();
    await first;
    front.set('/personal');
    const second = s.load('/personal');
    invoke.mockClear();
    // Wrapped: an async function returning the read itself would wait for it.
    return { reading: second };
  }

  it('saves no ssh setting to a repository whose own settings are not read yet', async () => {
    // The form still showed work's choice, a hand-written command among them, and Save wrote
    // it into personal.
    const s = new SshState();
    const { reading } = await changedTo(s);
    expect(s.scopes).toBeNull();

    const saving = s.saveRepo({ signsIn: { kind: 'inherit' }, publicKey: null, credentialHelper: null });
    await Promise.resolve();

    expect(invoke.mock.calls.map(([c]) => c)).not.toContain('ssh_set_repo');
    await answerEverything();
    await Promise.all([saving, reading]);
    expect(s.scopes).not.toBeNull();
  });

  it('saves no signing setting to a repository whose own settings are not read yet', async () => {
    const s = new SigningState();
    const { reading } = await changedTo(s);
    expect(s.scopes).toBeNull();

    const saving = s.saveRepo({ format: null, program: null, key: null, signCommits: null, signTags: null }, 'openpgp');
    await Promise.resolve();

    expect(invoke.mock.calls.map(([c]) => c)).not.toContain('signing_set_repo');
    await answerEverything();
    await Promise.all([saving, reading]);
  });
});

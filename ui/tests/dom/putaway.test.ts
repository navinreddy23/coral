// @vitest-environment happy-dom
import { cleanup, render, waitFor } from '@testing-library/svelte';
import { fireEvent } from '@testing-library/dom';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushSync } from 'svelte';

/**
 * What the window does with an answer that arrives after its repository was put away, or after
 * something that only looked like putting it away: a step into a submodule, removing another
 * profile, a tab chosen while a server's kind was being kept.
 */
// Resolved from the working directory: under a DOM environment `import.meta.url` is an http
// URL, which node:fs will not open.
const frameBytes = readFileSync(resolve(process.cwd(), 'tests/fixtures/frame.bin'));

/** The object ids the fixture frame actually holds, so the metadata stub is about those rows. */
const frameOids = (() => {
  const copy = frameBytes.buffer.slice(
    frameBytes.byteOffset,
    frameBytes.byteOffset + frameBytes.byteLength,
  );
  const frame = decodeFrame(copy);
  return Array.from({ length: frame.rowCount }, (_, r) => oidOf(frame, r));
})();

const invoke = vi.hoisted(() => vi.fn());
vi.mock('@tauri-apps/api/core', () => ({ invoke }));
vi.mock('../../src/ipc/invoke', () => ({ invoke, isPreview: () => false }));
// The window subscribes to terminal output and to repository changes. Neither channel
// exists without the Tauri shell, and the real `listen` throws rather than returning.
// Handlers are kept so a test can deliver a repository change, which is the only way to
// exercise what the window does when refs move underneath it.
const listeners = vi.hoisted(() => new Map<string, (event: { payload: unknown }) => void>());
vi.mock('@tauri-apps/api/event', () => ({
  listen: async (name: string, handler: (event: { payload: unknown }) => void) => {
    listeners.set(name, handler);
    return () => listeners.delete(name);
  },
}));
vi.mock('@tauri-apps/plugin-dialog', () => ({ open: vi.fn() }));
import { open as openDialog } from '@tauri-apps/plugin-dialog';

import App from '../../src/app/App.svelte';

// Each test mounts its own window. Without this the previous one is still in the document, and
// a query for something every window has finds one per window.
afterEach(cleanup);
import { decodeFrame, oidOf } from '../../src/graph/frame';

/** The same rows the window decodes, to compare what it put on screen against. */
const frame = decodeFrame(
  frameBytes.buffer.slice(frameBytes.byteOffset, frameBytes.byteOffset + frameBytes.byteLength),
);

const REPO = '/repo';

function answers(over: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    initial_repo: REPO,
    open_repo: {
      path: REPO,
      gitDir: `${REPO}/.git`,
      gitVersion: '2.43.0',
      head: { kind: 'branch', name: 'master' },
      state: 'clean',
      commitGraph: true,
    },
    // The same pattern the engine sends, so the transport check passes rather than putting a
    // warning banner up in place of the graph.
    binary_self_test: Uint8Array.from({ length: 4096 }, (_, i) => i % 251).buffer,
    graph_frame: frameBytes.buffer.slice(
      frameBytes.byteOffset,
      frameBytes.byteOffset + frameBytes.byteLength,
    ),
    // Keyed by object id in the window, so a stub that invented ids would be answering about
    // commits that are not on those rows.
    row_metadata: frameOids.map((oid, i) => ({
      oid,
      author: 'Linus Torvalds',
      email: 'torvalds@linux-foundation.org',
      time: 1_756_000_000,
      summary: `commit number ${i}`,
      body: '',
    })),
    repo_refs: [],
    repo_stashes: [],
    graph_scope: { solo: null, hidden: [] },
    set_graph_scope: { solo: null, hidden: [] },
    graph_rewalk: null,
    set_graph_order: null,
    repo_submodules: [],
    patch_range_size: 3,
    compare_commits: [],
    commit_detail: null,
    repo_status: { entries: [], conflicted: [] },
    repo_operation: {
      state: 'clean',
      labels: { ours: 'ours', theirs: 'theirs', swapped: false },
      progress: null,
      headName: null,
      stoppedAt: null,
      interactive: false,
      resumable: true,
    },
    repo_conflicts: [],
    // A remote, as nearly every repository has, so fetch, pull and push are offered.
    remote_list: [
      {
        name: 'origin',
        fetchUrl: '/srv/origin.git',
        pushUrls: ['/srv/origin.git'],
        pushesWhereItFetches: true,
      },
    ],
    hosting_status: { host: null, detail: 'no remotes', token: 'none' },
    hosting_pull_requests: [],
    session_get: { tabs: [{ id: 1, path: REPO, group: null }], active: 1, groups: [] },
    tab_open: { tabs: [{ id: 1, path: REPO, group: null }], active: 1, groups: [] },
    tab_activate: { tabs: [{ id: 1, path: REPO, group: null }], active: 1, groups: [] },
    // The commit box checks what is typed in it; nothing here is misspelt unless a test says so.
    spelling_check: { summary: [], body: [] },
    spelling_suggest: [],
    spelling_learn: null,
    ...over,
  };
}

/** master following origin/master, as a clone's own branch does. */
function masterFollowsOrigin() {
  const ref = (name: string, short: string, kind: Record<string, string>, row: number) => ({
    name,
    short,
    kind,
    target: frameOids[row] ?? 'c'.repeat(40),
    peeled: null,
    upstream: null as string | null,
    ahead: 0,
    behind: 0,
    row,
  });
  return [
    { ...ref('refs/heads/master', 'master', { kind: 'local_branch' }, 0), upstream: 'origin/master' },
    ref('refs/remotes/origin/master', 'origin/master', { kind: 'remote_branch', remote: 'origin' }, 1),
  ];
}

/** What a force of master would stand on, which is also what says where its push went. */
const MASTER_PLAN = {
  lease: { remote: 'origin', branch: 'master', expect: 'a'.repeat(40), tip: 'b'.repeat(40), urls: ['/srv/origin.git'] },
  replaces: { kind: 'unproven' },
};

/** Enough of an ssh answer for the pane to render. */
function sshScopes() {
  const blank = { useAgent: true, privateKey: '', publicKey: '', command: null, credentialHelper: '' };
  const local = { signsIn: { kind: 'inherit' }, publicKey: null, credentialHelper: null };
  return { effective: blank, global: blank, local };
}

/** The same for signing. */
function signingScopes() {
  const blank = { format: 'openpgp', program: '', key: '', signCommits: false, signTags: false };
  return { effective: blank, global: blank, local: {} };
}

function wire(over: Record<string, unknown> = {}) {
  const table = answers(over);
  invoke.mockImplementation(async (cmd: string, args: Record<string, unknown>) => {
    if (!(cmd in table)) throw new Error(`unstubbed command ${cmd}`);
    // An answer that is an error is one the engine refuses to give, which is a case the window
    // has to survive as much as any other.
    const answer = table[cmd];
    if (answer instanceof Error) throw answer;
    // A function answers about what was asked, for a command whose reply has to differ per
    // revision: one commit_detail for every commit would make two rows indistinguishable.
    return typeof answer === 'function' ? answer(args) : answer;
  });
}

async function shell(over: Record<string, unknown> = {}) {
  wire(over);
  const view = render(App);
  await waitFor(() => {
    if (view.container.querySelectorAll('li.row').length === 0) throw new Error('no rows yet');
  });
  return view;
}

/** The gear opens a menu; Settings is its first item. */
async function openSettings(view: { getByLabelText: (label: string) => HTMLElement }) {
  await fireEvent.click(view.getByLabelText('Settings'));
  const item = await waitFor(() => {
    const found = [...document.querySelectorAll('.menu button.row')].find((b) =>
      b.textContent?.includes('Settings…'),
    );
    if (!found) throw new Error('no settings item yet');
    return found as HTMLElement;
  });
  await fireEvent.click(item);
}

const sentActions = () =>
  invoke.mock.calls
    .filter(([cmd]) => cmd === 'repo_action')
    .map(([, args]) => (args as { action: { kind: string } }).action);

const bref = (name: string, short: string, kind: Record<string, string>, row: number, upstream: string | null = null) => ({
  name,
  short,
  kind,
  target: frameOids[row] ?? 'd'.repeat(40),
  peeled: null,
  upstream,
  ahead: 0,
  behind: 0,
  row,
});

const OTHER = '/other';
const REJECTED = 'refs/heads/master -> refs/heads/master [rejected] (non-fast-forward)';

/** Two tabs, REPO and OTHER, with a session that closes, opens and steps into submodules. */
function twoTabs(over: Record<string, unknown> = {}) {
  let tabsNow: Array<{ id: number; path: string; group: null; submodule?: string | null }> = [
    { id: 1, path: REPO, group: null, submodule: null },
    { id: 2, path: OTHER, group: null, submodule: null },
  ];
  let active = 1;
  let next = 3;
  const session = () => ({ tabs: tabsNow.map((t) => ({ ...t })), active, groups: [] });
  const table = answers({
    start_page: { recent: [], cloneDefault: '/home/me' },
    recent_repos: [{ path: REPO, name: 'repo', opened: 1_756_000_000, missing: false }],
    ssh_keys: [],
    session_get: () => session(),
    tab_activate: (a: { id: number }) => {
      active = Number(a.id);
      return session();
    },
    tab_close: (a: { id: number }) => {
      tabsNow = tabsNow.filter((t) => t.id !== Number(a.id));
      active = tabsNow[0]?.id ?? 0;
      return session();
    },
    tab_open: (a: { path: string }) => {
      const there = tabsNow.find((t) => t.path === a.path);
      if (there) {
        there.submodule = null;
        active = there.id;
      } else {
        tabsNow = [...tabsNow, { id: next, path: a.path, group: null, submodule: null }];
        active = next;
        next += 1;
      }
      return session();
    },
    tab_enter_submodule: (a: { id: number; path: string }) => {
      const t = tabsNow.find((x) => x.id === Number(a.id));
      if (t) t.submodule = a.path;
      return session();
    },
    tab_leave_submodule: (a: { id: number }) => {
      const t = tabsNow.find((x) => x.id === Number(a.id));
      if (t) t.submodule = null;
      return session();
    },
    open_repo: (a: { path: string }) => ({ path: a.path, gitDir: `${a.path}/.git`, gitVersion: '2.43.0', head: { kind: 'branch', name: 'master' }, state: 'clean', commitGraph: true }),
    repo_refs: (a: { path: string }) =>
      a.path === REPO
        ? [bref('refs/heads/master', 'master', { kind: 'local_branch' }, 0, 'origin/master'), bref('refs/remotes/origin/master', 'origin/master', { kind: 'remote_branch', remote: 'origin' }, 1)]
        : [],
    repo_submodules: (a: { path: string }) =>
      a.path === REPO ? [{ name: 'lib', path: 'lib', url: '/srv/lib.git', pinned: '0'.repeat(40), initialised: true }] : [],
    force_plan: { lease: { remote: 'origin', branch: 'master', expect: 'a'.repeat(40), tip: 'b'.repeat(40), urls: ['/srv/origin.git'] }, replaces: { kind: 'unproven' } },
    unpushed_merges: false,
    ...over,
  });
  invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
    if (!(cmd in table)) throw new Error(`unstubbed command ${cmd}`);
    const answer = table[cmd];
    if (answer instanceof Error) throw answer;
    return typeof answer === 'function' ? (answer as (x: unknown) => unknown)(args) : answer;
  });
  return render(App);
}

async function rowsUp(container: HTMLElement) {
  await waitFor(() => {
    if (container.querySelectorAll('li.row').length === 0) throw new Error('no rows yet');
  });
}

const opensOf = (path: string) =>
  invoke.mock.calls.filter(([cmd, a]) => cmd === 'open_repo' && (a as { path: string }).path === path).length;

function heldPush() {
  let release: () => void = () => undefined;
  const held = new Promise<void>((resolve) => {
    release = resolve;
  });
  const repo_action = async (args: { action: { kind: string } }) => {
    if (args.action.kind !== 'push') return { what: args.action.kind, conflicted: false, stopped: false, message: '' };
    await held;
    return { what: 'push', conflicted: true, stopped: false, message: REJECTED };
  };
  return { release: () => release(), repo_action };
}

async function pushFromToolbar(container: HTMLElement) {
  await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'remote_list')).toBe(true));
  const push = [...container.querySelectorAll('.actions button')].find((b) => b.textContent?.trim() === 'Push') as HTMLButtonElement;
  await fireEvent.click(push);
  await waitFor(() => {
    if (!sentActions().some((a) => a.kind === 'push')) throw new Error('no push yet');
  });
}

function refusalQuestion(container: HTMLElement) {
  const dialog = [...container.querySelectorAll('[role="dialog"]')].find((d) => d.textContent?.includes('The remote refused it'));
  return dialog ? 'asked' : 'not asked';
}

describe('what puts a repository away, and what does not', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  it('a tab switch away and back still gets the refusal question', async () => {
    const push = heldPush();
    const { container } = twoTabs({ repo_action: push.repo_action });
    await rowsUp(container);
    await pushFromToolbar(container);
    const tabs = [...container.querySelectorAll('nav.bar .tab .pick')];
    await fireEvent.click(tabs[1] as HTMLElement);
    await waitFor(() => {
      if (opensOf(OTHER) < 1) throw new Error('other not open');
    });
    await rowsUp(container);
    await fireEvent.click([...container.querySelectorAll('nav.bar .tab .pick')][0] as HTMLElement);
    await waitFor(() => {
      if (opensOf(REPO) < 2) throw new Error('repo not back');
    });
    await rowsUp(container);
    await new Promise((r) => setTimeout(r, 50));
    push.release();
    await new Promise((r) => setTimeout(r, 300));
    expect(refusalQuestion(container)).toBe('asked');
  });

  it('a step into a submodule and back, in the same tab, still gets the refusal question', async () => {
    const push = heldPush();
    const { container } = twoTabs({ repo_action: push.repo_action });
    await rowsUp(container);
    await pushFromToolbar(container);
    const row = await waitFor(() => {
      const found = [...container.querySelectorAll('[data-section="submodules"] li .row')];
      if (found.length === 0) throw new Error('no submodules listed');
      return found[0] as HTMLElement;
    });
    await fireEvent.click(row.querySelector('.dots') as HTMLElement);
    const open = await waitFor(() => {
      const found = [...document.querySelectorAll('.menu .label')].find((e) => e.textContent?.trim() === 'Open this submodule');
      if (!found) throw new Error('no open item');
      return found as HTMLElement;
    });
    await fireEvent.click(open);
    await waitFor(() => {
      if (opensOf(`${REPO}/lib`) < 1) throw new Error('submodule not open');
    });
    await rowsUp(container);
    const back = await waitFor(() => {
      const found = container.querySelector<HTMLElement>('[aria-label="Back to repo"]');
      if (!found) throw new Error('no back: ' + [...container.querySelectorAll('[aria-label]')].map((e) => e.getAttribute('aria-label')).join('|'));
      return found;
    });
    await fireEvent.click(back);
    await waitFor(() => {
      if (opensOf(REPO) < 2) throw new Error('repo not back');
    });
    await rowsUp(container);
    await new Promise((r) => setTimeout(r, 50));
    push.release();
    await new Promise((r) => setTimeout(r, 300));
    expect(refusalQuestion(container)).toBe('asked');
  });
});

describe('the host account sheet after its server is placed', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  const GITEA = { host: { kind: 'gitea', origin: 'https://git.example.invalid', owner: 'ada', repo: 'notes' }, detail: null, token: 'none' };
  const GITHUB = { host: { kind: 'github', origin: 'https://github.com', owner: 'bob', repo: 'other' }, detail: null, token: 'none' };

  async function placeAndWait(container: HTMLElement) {
    const place = await waitFor(() => {
      const found = container.querySelector<HTMLButtonElement>('button[title="Say what git.example.invalid runs"]');
      if (!found) throw new Error('no server to place');
      return found;
    });
    await fireEvent.click(place);
    const what = await waitFor(() => {
      const found = [...container.querySelectorAll<HTMLButtonElement>('[role="dialog"] button')].find((b) => b.textContent?.trim() === 'Gitea or Forgejo');
      if (!found) throw new Error('no question');
      return found;
    });
    await fireEvent.click(what);
    await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'hosting_declare')).toBe(true));
  }

  function declaredLater() {
    let release: (v: unknown) => void = () => undefined;
    const held = new Promise((resolve) => {
      release = resolve;
    });
    return { release: (v: unknown) => release(v), hosting_declare: () => held };
  }

  it('opens no sign-in sheet over another tab chosen while the answer was kept, and sends no token to that tab\'s host', async () => {
    const declare = declaredLater();
    const { container } = twoTabs({
      hosting_status: (a: { path: string }) => (a.path === REPO ? { host: null, detail: null, token: 'none', unplaced: 'git.example.invalid' } : GITHUB),
      hosting_declare: declare.hosting_declare,
      hosting_login: (a: { path: string }) => (a.path === OTHER ? { ...GITHUB, token: 'own' } : { ...GITEA, token: 'own' }),
    });
    await rowsUp(container);
    await placeAndWait(container);
    await fireEvent.click([...container.querySelectorAll('nav.bar .tab .pick')][1] as HTMLElement);
    await waitFor(() => {
      if (opensOf(OTHER) < 1) throw new Error('other not open');
    });
    await rowsUp(container);
    await waitFor(() => expect(invoke.mock.calls.some(([cmd, a]) => cmd === 'hosting_status' && (a as { path: string }).path === OTHER)).toBe(true));
    await new Promise((r) => setTimeout(r, 50));
    declare.release(GITEA);
    await new Promise((r) => setTimeout(r, 200));
    const sheet = container.ownerDocument.querySelector<HTMLElement>('[aria-label$=" account"]');
    const shown = sheet ? { label: sheet.getAttribute('aria-label'), where: sheet.querySelector('.where')?.textContent } : null;
    const field = sheet?.querySelector<HTMLInputElement>('input[type="password"]');
    if (field) {
      await fireEvent.input(field, { target: { value: 'gitea-token-for-git.example.invalid' } });
      await fireEvent.click([...(sheet as HTMLElement).querySelectorAll('button')].find((b) => b.textContent?.trim() === 'Sign in') as HTMLElement);
      await new Promise((r) => setTimeout(r, 100));
    }
    const logins = invoke.mock.calls.filter(([cmd]) => cmd === 'hosting_login').map(([, a]) => a);
    expect({ front: container.querySelector('.crumb, .toolbar')?.textContent?.includes('other') ?? 'unknown', shown, logins }).toEqual({ front: true, shown: null, logins: [] });
  });

  it('opens no sign-in sheet once its tab closed beside another and the repository was reopened', async () => {
    const declare = declaredLater();
    const { container } = twoTabs({
      hosting_status: (a: { path: string }) => (a.path === REPO ? { host: null, detail: null, token: 'none', unplaced: 'git.example.invalid' } : { host: null, detail: 'no remotes', token: 'none' }),
      hosting_declare: declare.hosting_declare,
    });
    await rowsUp(container);
    await placeAndWait(container);
    const close = [...document.querySelectorAll<HTMLElement>('button')].find((b) => b.getAttribute('aria-label') === 'Close repo (Ctrl W)');
    await fireEvent.click(close as HTMLElement);
    await waitFor(() => {
      if (opensOf(OTHER) < 1) throw new Error('other not open');
    });
    await new Promise((r) => setTimeout(r, 50));
    await fireEvent.keyDown(window, { key: 't', ctrlKey: true });
    const line = await waitFor(() => {
      const found = [...container.querySelectorAll<HTMLButtonElement>('.start button.repo')].find((b) => b.title === REPO);
      if (!found) throw new Error('no recent entry');
      return found;
    });
    await fireEvent.click(line);
    await waitFor(() => {
      if (opensOf(REPO) < 2) throw new Error('not reopened');
    });
    await rowsUp(container);
    await new Promise((r) => setTimeout(r, 50));
    declare.release(GITEA);
    await new Promise((r) => setTimeout(r, 200));
    expect(container.ownerDocument.querySelector('[aria-label="Gitea account"]')).toBeNull();
  });
});

describe('a key test begun before a profile switch onto the same repository', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });
  const BLANK = {
    user: { name: null, email: null },
    ssh: { signsIn: { kind: 'inherit' }, publicKey: null, credentialHelper: null },
    signing: { format: null, program: null, key: null, signCommits: null, signTags: null },
  };
  const registry = (current: string) => ({
    current,
    profiles: [
      { id: 'personal', name: 'Personal', colour: 'lane1', settings: BLANK },
      { id: 'work', name: 'Work', colour: 'lane3', settings: BLANK },
    ],
  });
  const AGENT = { useAgent: true, privateKey: '', publicKey: '', command: null, credentialHelper: '' };
  const SCOPES = {
    effective: AGENT,
    global: AGENT,
    local: { signsIn: { kind: 'inherit' }, publicKey: null, credentialHelper: null },
    inherited: null,
    remotes: ['origin'],
  };

  async function pane(container: HTMLElement, name: string) {
    const button = await waitFor(() => {
      const found = [...container.ownerDocument.querySelectorAll<HTMLButtonElement>('.prefs nav button.pane, nav button.pane')].find((b) => b.textContent?.trim() === name);
      if (!found) throw new Error(`no ${name} pane`);
      return found;
    });
    await fireEvent.click(button);
  }

  it('asks nothing about a host, and trusts nothing, once the profile has changed', async () => {
    let profile = 'work';
    const missing = new Set<string>();
    let fail: (e: unknown) => void = () => undefined;
    const table = answers({
      profile_list: () => registry(profile),
      profile_switch: () => {
        profile = 'personal';
        return { registry: registry('personal'), session: { tabs: [{ id: 9, path: REPO, group: null }], groups: [], active: 9 }, recents: [] };
      },
      ssh_read: SCOPES,
      ssh_read_app: AGENT,
      ssh_keys: [],
      signing_read: signingScopes(),
      repo_config_read: null,
      experimental_git: { chosen: { kind: 'system' }, candidates: [], effective: '/usr/bin/git' },
      repo_identity: { effective: { name: 'Ada', email: 'ada@example.invalid' }, local: { name: null, email: null } },
      ssh_test: () =>
        new Promise((_, reject) => {
          fail = reject;
        }),
      ssh_trust_host_key: null,
    });
    invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
      if (!(cmd in table)) {
        missing.add(cmd);
        throw new Error(`unstubbed command ${cmd}`);
      }
      const answer = table[cmd];
      if (answer instanceof Error) throw answer;
      return typeof answer === 'function' ? (answer as (x: unknown) => unknown)(args) : answer;
    });
    const view = render(App);
    await rowsUp(view.container);
    await openSettings(view);
    await pane(view.container, 'SSH');
    const test = await waitFor(() => {
      const found = [...document.querySelectorAll<HTMLButtonElement>('button')].find((b) => b.textContent?.trim() === 'Test this key');
      if (!found || found.disabled) throw new Error('no test button');
      return found;
    });
    await fireEvent.click(test);
    await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'ssh_test')).toBe(true));
    await pane(view.container, 'Profiles');
    const switchTo = await waitFor(() => {
      const found = [...document.querySelectorAll<HTMLButtonElement>('button')].find((b) => b.textContent?.trim() === 'Switch to');
      if (!found) throw new Error('no switch; panes: ' + [...document.querySelectorAll('nav button.pane')].map((b) => b.textContent?.trim() + (b.classList.contains('on') ? '*' : '')).join(',') + ' page: ' + [...document.querySelectorAll('.prefs .page')].map((p) => (p.textContent ?? '').slice(0, 400)).join(' ### '));
      return found;
    });
    await fireEvent.click(switchTo);
    await waitFor(() => {
      if (!view.container.querySelector('.strip .chip')?.textContent?.includes('Personal')) throw new Error('still work');
    });
    await rowsUp(view.container);
    await waitFor(() => {
      if (invoke.mock.calls.filter(([cmd]) => cmd === 'ssh_read').length < 2) throw new Error('ssh pane not read again');
    });
    await new Promise((r) => setTimeout(r, 50));
    fail({
      code: 'unknown_host_key',
      message: 'Host key verification failed.',
      hostKey: { host: 'git.example.invalid', kind: 'ED25519', fingerprint: 'SHA256:abc' },
    });
    await new Promise((r) => setTimeout(r, 100));
    const asked = document.body.textContent?.includes('Trust git.example.invalid?') ?? false;
    const trust = [...document.querySelectorAll<HTMLButtonElement>('[role="dialog"] button')].find((b) => b.textContent?.trim() === 'Trust');
    if (trust) {
      await new Promise((r) => setTimeout(r, 600));
      await fireEvent.click(trust);
      await new Promise((r) => setTimeout(r, 100));
    }
    expect({
      profile,
      asked,
      trusted: invoke.mock.calls.filter(([cmd]) => cmd === 'ssh_trust_host_key').length,
      tests: invoke.mock.calls.filter(([cmd]) => cmd === 'ssh_test').length,
    }).toEqual({ profile: 'personal', asked: false, trusted: 0, tests: 1 });
  });
});

describe('removing a profile that is not the current one', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });
  const BLANK = {
    user: { name: null, email: null },
    ssh: { signsIn: { kind: 'inherit' }, publicKey: null, credentialHelper: null },
    signing: { format: null, program: null, key: null, signCommits: null, signTags: null },
  };
  const registry = (current: string, gone: string | null = null) => ({
    current,
    profiles: [
      { id: 'personal', name: 'Personal', colour: 'lane1', settings: BLANK },
      { id: 'work', name: 'Work', colour: 'lane3', settings: BLANK },
    ].filter((p) => p.id !== gone),
  });

  it('still asks about the push that was running in the repository that never left the front', async () => {
    let gone: string | null = null;
    const push = heldPush();
    const table = answers({
      profile_list: () => registry('work', gone),
      profile_delete: (a: { id: string }) => {
        gone = a.id;
        return { registry: registry('work', gone), session: { tabs: [{ id: 1, path: REPO, group: null }], groups: [], active: 1 }, recents: [] };
      },
      ssh_read: sshScopes(),
      ssh_read_app: { useAgent: true, privateKey: '', publicKey: '', command: null, credentialHelper: '' },
      ssh_keys: [],
      signing_read: signingScopes(),
      experimental_git: { chosen: { kind: 'system' }, candidates: [], effective: '/usr/bin/git' },
      repo_identity: { effective: { name: 'Ada', email: 'ada@example.invalid' }, local: { name: null, email: null } },
      repo_refs: [bref('refs/heads/master', 'master', { kind: 'local_branch' }, 0, 'origin/master'), bref('refs/remotes/origin/master', 'origin/master', { kind: 'remote_branch', remote: 'origin' }, 1)],
      force_plan: { lease: { remote: 'origin', branch: 'master', expect: 'a'.repeat(40), tip: 'b'.repeat(40), urls: ['/srv/origin.git'] }, replaces: { kind: 'unproven' } },
      unpushed_merges: false,
      repo_action: push.repo_action,
    });
    invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
      if (!(cmd in table)) throw new Error(`unstubbed command ${cmd}`);
      const answer = table[cmd];
      if (answer instanceof Error) throw answer;
      return typeof answer === 'function' ? (answer as (x: unknown) => unknown)(args) : answer;
    });
    const view = render(App);
    await rowsUp(view.container);
    await pushFromToolbar(view.container);
    await openSettings(view);
    await fireEvent.click(await waitFor(() => {
      const found = [...document.querySelectorAll<HTMLButtonElement>('nav button.pane')].find((b) => b.textContent?.trim() === 'Profiles');
      if (!found) throw new Error('no profiles pane');
      return found;
    }));
    const remove = await waitFor(() => {
      const row = [...document.querySelectorAll('.prefs li')].find((li) => li.textContent?.includes('Personal'));
      const found = row ? [...row.querySelectorAll<HTMLButtonElement>('button')].find((b) => b.textContent?.trim() === 'Remove') : undefined;
      if (!found) throw new Error('no remove');
      return found;
    });
    await fireEvent.click(remove);
    const yes = await waitFor(() => {
      const found = [...document.querySelectorAll<HTMLButtonElement>('[role="dialog"] button')].find((b) => b.textContent?.trim() === 'Yes');
      if (!found) throw new Error('no confirm');
      return found;
    });
    await fireEvent.click(yes);
    await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'profile_delete')).toBe(true));
    await new Promise((r) => setTimeout(r, 100));
    await rowsUp(view.container);
    await fireEvent.click([...document.querySelectorAll<HTMLButtonElement>('.prefs button.shut')][0] as HTMLElement);
    await new Promise((r) => setTimeout(r, 50));
    push.release();
    await new Promise((r) => setTimeout(r, 300));
    expect({ profile: view.container.querySelector('.strip .chip')?.textContent?.trim(), opens: opensOf(REPO), question: refusalQuestion(view.container) }).toEqual({ profile: 'Work', opens: 1, question: 'asked' });
  });
});

describe('a host-trust question for a pull, with a submodule or another tab in front', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  async function run(container: HTMLElement, away: 'tab' | 'submodule', fail: () => (e: unknown) => void) {
    await rowsUp(container);
    await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'remote_list')).toBe(true));
    await fireEvent.click(container.querySelector('[aria-label="Pull"]') as HTMLButtonElement);
    await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'repo_action')).toBe(true));
    if (away === 'tab') {
      await fireEvent.click([...container.querySelectorAll('nav.bar .tab .pick')][1] as HTMLElement);
      await waitFor(() => {
        if (opensOf(OTHER) < 1) throw new Error('other not open');
      });
    } else {
      const row = await waitFor(() => {
        const found = [...container.querySelectorAll('[data-section="submodules"] li .row')];
        if (found.length === 0) throw new Error('no submodules listed');
        return found[0] as HTMLElement;
      });
      await fireEvent.click(row.querySelector('.dots') as HTMLElement);
      await fireEvent.click(await waitFor(() => {
        const found = [...document.querySelectorAll('.menu .label')].find((e) => e.textContent?.trim() === 'Open this submodule');
        if (!found) throw new Error('no open item');
        return found as HTMLElement;
      }));
      await waitFor(() => {
        if (opensOf(`${REPO}/lib`) < 1) throw new Error('submodule not open');
      });
    }
    await rowsUp(container);
    await new Promise((r) => setTimeout(r, 50));
    fail()({
      code: 'unknown_host_key',
      message: 'Host key verification failed.',
      hostKey: { host: 'git.example.invalid', kind: 'ED25519', fingerprint: 'SHA256:abc' },
    });
    await new Promise((r) => setTimeout(r, 100));
    return document.body.textContent?.includes('Trust git.example.invalid?') ? 'asked' : 'not asked';
  }

  for (const away of ['tab', 'submodule'] as const) {
    it(`asks it with ${away === 'tab' ? 'another tab' : 'a submodule of the same tab'} in front`, async () => {
      let fail: (e: unknown) => void = () => undefined;
      const { container } = twoTabs({
        ssh_trust_host_key: null,
        repo_action: () =>
          new Promise((_, reject) => {
            fail = reject;
          }),
      });
      expect(await run(container, away, () => fail)).toBe('asked');
    });
  }
});


const BLANK_P = {
  user: { name: null, email: null },
  ssh: { signsIn: { kind: 'inherit' }, publicKey: null, credentialHelper: null },
  signing: { format: null, program: null, key: null, signCommits: null, signTags: null },
};
const registryOf = (current: string) => ({
  current,
  profiles: [
    { id: 'work', name: 'Work', colour: 'lane1', settings: BLANK_P },
    { id: 'personal', name: 'Personal', colour: 'lane3', settings: BLANK_P },
  ],
});

type T = { id: number; path: string; group: null; submodule: string | null };

/** Two profiles, each with its own session file and its own id counter, as the app keeps them. */
function twoProfiles(personalFirstId: number, over: Record<string, unknown> = {}) {
  const sessions: Record<string, { tabs: T[]; active: number; next: number }> = {
    work: { tabs: [{ id: 1, path: REPO, group: null, submodule: null }], active: 1, next: 2 },
    personal: {
      tabs: [{ id: personalFirstId, path: OTHER, group: null, submodule: null }],
      active: personalFirstId,
      next: personalFirstId + 1,
    },
  };
  let profile = 'work';
  const cur = () => sessions[profile] as { tabs: T[]; active: number; next: number };
  const session = () => ({ tabs: cur().tabs.map((t) => ({ ...t })), active: cur().active, groups: [] });
  const table = answers({
    profile_list: () => registryOf(profile),
    profile_switch: (a: { id: string }) => {
      profile = a.id;
      return { registry: registryOf(profile), session: session(), recents: [] };
    },
    start_page: { recent: [], cloneDefault: '/home/me' },
    recent_repos: [{ path: REPO, name: 'repo', opened: 1_756_000_000, missing: false }],
    ssh_keys: [],
    session_get: () => session(),
    tab_activate: (a: { id: number }) => {
      cur().active = Number(a.id);
      return session();
    },
    tab_close: (a: { id: number }) => {
      cur().tabs = cur().tabs.filter((t) => t.id !== Number(a.id));
      cur().active = cur().tabs[0]?.id ?? 0;
      return session();
    },
    tab_open: (a: { path: string }) => {
      const c = cur();
      const there = c.tabs.find((t) => t.path === a.path);
      if (there) {
        there.submodule = null;
        c.active = there.id;
      } else {
        c.tabs = [...c.tabs, { id: c.next, path: a.path, group: null, submodule: null }];
        c.active = c.next;
        c.next += 1;
      }
      return session();
    },
    open_repo: (a: { path: string }) => ({ path: a.path, gitDir: `${a.path}/.git`, gitVersion: '2.43.0', head: { kind: 'branch', name: 'master' }, state: 'clean', commitGraph: true }),
    repo_refs: (a: { path: string }) =>
      a.path === REPO
        ? [bref('refs/heads/master', 'master', { kind: 'local_branch' }, 0, 'origin/master'), bref('refs/remotes/origin/master', 'origin/master', { kind: 'remote_branch', remote: 'origin' }, 1)]
        : [],
    force_plan: { lease: { remote: 'origin', branch: 'master', expect: 'a'.repeat(40), tip: 'b'.repeat(40), urls: ['/srv/origin.git'] }, replaces: { kind: 'unproven' } },
    unpushed_merges: false,
    ...over,
  });
  invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
    if (!(cmd in table)) throw new Error(`unstubbed command ${cmd}`);
    const answer = table[cmd];
    if (answer instanceof Error) throw answer;
    return typeof answer === 'function' ? (answer as (x: unknown) => unknown)(args) : answer;
  });
  return { view: render(App), tabIds: () => cur().tabs.map((t) => `${t.id}:${t.path}`) };
}

async function reopenFromRecent(container: HTMLElement, path: string, before: number) {
  await fireEvent.keyDown(window, { key: 't', ctrlKey: true });
  const line = await waitFor(() => {
    const found = [...container.querySelectorAll<HTMLButtonElement>('.start button.repo')].find((b) => b.title === path);
    if (!found) throw new Error('no recent entry');
    return found;
  });
  await fireEvent.click(line);
  await waitFor(() => {
    if (opensOf(path) <= before) throw new Error('not reopened');
  });
  await rowsUp(container);
}

async function closeActive(name: string) {
  const close = [...document.querySelectorAll<HTMLElement>('button')].find((b) => b.getAttribute('aria-label') === `Close ${name} (Ctrl W)`);
  if (!close) throw new Error(`no close for ${name}`);
  await fireEvent.click(close);
}

describe('a tab id the other profile used too', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  for (const firstId of [1, 50]) {
    // Each profile keeps its own session, and each numbers its tabs from 1: the new profile's
    // tab 1 inherited what the old one's had shown, and closing REPO's tab put nothing away.
    it(`asks nothing once REPO's only tab closed and it was reopened, the other profile's first tab id ${firstId}`, async () => {
      const push = heldPush();
      const { view, tabIds } = twoProfiles(firstId, { repo_action: push.repo_action });
      const { container } = view;
      await rowsUp(container);
      // Work -> Personal from the chip.
      await waitFor(() => {
        if (!container.querySelector('.strip .chip')?.textContent?.includes('Work')) throw new Error('chip not Work');
      });
      await fireEvent.click(container.querySelector('.strip .chip') as HTMLElement);
      const personal = [...container.querySelectorAll('.menu button')].find((b) => b.textContent?.includes('Personal'));
      await fireEvent.click(personal as HTMLElement);
      await waitFor(() => {
        if (!container.querySelector('.strip .chip')?.textContent?.includes('Personal')) throw new Error('still work');
      });
      await waitFor(() => {
        if (opensOf(OTHER) < 1) throw new Error('other not open');
      });
      await rowsUp(container);
      // In Personal, REPO opened in a tab of its own, pushed from, and that tab closed.
      await reopenFromRecent(container, REPO, opensOf(REPO));
      await pushFromToolbar(container);
      await closeActive('repo');
      await waitFor(() => {
        if (opensOf(OTHER) < 2) throw new Error('other not in front again');
      });
      await rowsUp(container);
      await new Promise((r) => setTimeout(r, 50));
      await reopenFromRecent(container, REPO, opensOf(REPO));
      await new Promise((r) => setTimeout(r, 50));
      push.release();
      await new Promise((r) => setTimeout(r, 300));
      const asked = refusalQuestion(container);
      let forced = 0;
      if (asked === 'asked') {
        const force = [...container.querySelectorAll<HTMLButtonElement>('[role="dialog"] button')].find((b) => /force/iu.test(b.textContent ?? ''));
        if (force) {
          await fireEvent.click(force);
          await new Promise((r) => setTimeout(r, 200));
        }
        forced = sentActions().filter((a) => a.kind === 'forcePush').length;
      }
      expect({ asked, forced, tabs: tabIds().length }).toEqual({ asked: 'not asked', forced: 0, tabs: 2 });
    });
  }
});

describe('a submodule once stepped into by another tab', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  const LIB = `${REPO}/lib`;
  const LIBREFS = [bref('refs/heads/master', 'master', { kind: 'local_branch' }, 0, 'origin/master'), bref('refs/remotes/origin/master', 'origin/master', { kind: 'remote_branch', remote: 'origin' }, 1)];

  for (const stepped of [false, true]) {
    // Put away when the last tab to have shown it closes: a tab that stepped into it can step in
    // again, as a tab switched away from can be switched back to.
    it(`${stepped ? 'still asks' : 'asks nothing'} once lib's own tab closed, ${stepped ? 'with' : 'without'} tab 1 having stepped into lib`, async () => {
      const push = heldPush();
      const { container } = twoTabs({
        repo_action: push.repo_action,
        recent_repos: [
          { path: REPO, name: 'repo', opened: 1_756_000_000, missing: false },
          { path: LIB, name: 'lib', opened: 1_756_000_000, missing: false },
        ],
        repo_refs: (a: { path: string }) => (a.path === OTHER ? [] : LIBREFS),
      });
      await rowsUp(container);
      if (stepped) {
        const row = await waitFor(() => {
          const found = [...container.querySelectorAll('[data-section="submodules"] li .row')];
          if (found.length === 0) throw new Error('no submodules listed');
          return found[0] as HTMLElement;
        });
        await fireEvent.click(row.querySelector('.dots') as HTMLElement);
        await fireEvent.click(await waitFor(() => {
          const found = [...document.querySelectorAll('.menu .label')].find((e) => e.textContent?.trim() === 'Open this submodule');
          if (!found) throw new Error('no open item');
          return found as HTMLElement;
        }));
        await waitFor(() => {
          if (opensOf(LIB) < 1) throw new Error('submodule not open');
        });
        await rowsUp(container);
        await fireEvent.click(await waitFor(() => {
          const found = container.querySelector<HTMLElement>('[aria-label="Back to repo"]');
          if (!found) throw new Error('no back');
          return found;
        }));
        await waitFor(() => {
          if (opensOf(REPO) < 2) throw new Error('repo not back');
        });
        await rowsUp(container);
      }
      await reopenFromRecent(container, LIB, opensOf(LIB));
      await pushFromToolbar(container);
      await closeActive('lib');
      await new Promise((r) => setTimeout(r, 100));
      await rowsUp(container);
      await reopenFromRecent(container, LIB, opensOf(LIB));
      await new Promise((r) => setTimeout(r, 50));
      push.release();
      await new Promise((r) => setTimeout(r, 300));
      const asked = refusalQuestion(container);
      expect(asked).toBe(stepped ? 'asked' : 'not asked');
    });
  }
});

describe('a key test, and a tab switch away and back', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });
  const AGENT = { useAgent: true, privateKey: '', publicKey: '', command: null, credentialHelper: '' };
  const SCOPES = {
    effective: AGENT,
    global: AGENT,
    local: { signsIn: { kind: 'inherit' }, publicKey: null, credentialHelper: null },
    inherited: null,
    remotes: ['origin'],
  };

  for (const away of [false, true]) {
    it(`asks about the host ${away ? 'after a switch to OTHER and back' : 'with the tab left alone'}`, async () => {
      let fail: (e: unknown) => void = () => undefined;
      const { container } = twoTabs({
        profile_list: registryOf('work'),
        ssh_read: SCOPES,
        ssh_read_app: AGENT,
        signing_read: signingScopes(),
        repo_config_read: null,
        experimental_git: { chosen: { kind: 'system' }, candidates: [], effective: '/usr/bin/git' },
        repo_identity: { effective: { name: 'Ada', email: 'ada@example.invalid' }, local: { name: null, email: null } },
        ssh_test: () =>
          new Promise((_, reject) => {
            fail = reject;
          }),
        ssh_trust_host_key: null,
      });
      await rowsUp(container);
      await openSettings({ getByLabelText: (l: string) => container.querySelector(`[aria-label="${l}"]`) as HTMLElement });
      const button = await waitFor(() => {
        const found = [...document.querySelectorAll<HTMLButtonElement>('nav button.pane')].find((b) => b.textContent?.trim() === 'SSH');
        if (!found) throw new Error('no SSH pane');
        return found;
      });
      await fireEvent.click(button);
      const test = await waitFor(() => {
        const found = [...document.querySelectorAll<HTMLButtonElement>('button')].find((b) => b.textContent?.trim() === 'Test this key');
        if (!found || found.disabled) throw new Error('no test button');
        return found;
      });
      await fireEvent.click(test);
      await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'ssh_test')).toBe(true));
      const reads = (p: string) => invoke.mock.calls.filter(([cmd, a]) => cmd === 'ssh_read' && (a as { path: string }).path === p).length;
      if (away) {
        await fireEvent.click([...container.querySelectorAll('nav.bar .tab .pick')][1] as HTMLElement);
        await waitFor(() => {
          if (reads(OTHER) < 1) throw new Error('other not read');
        });
        const back = reads(REPO);
        await fireEvent.click([...container.querySelectorAll('nav.bar .tab .pick')][0] as HTMLElement);
        await waitFor(() => {
          if (reads(REPO) <= back) throw new Error('repo not read again');
        });
        await rowsUp(container);
      }
      await new Promise((r) => setTimeout(r, 50));
      fail({
        code: 'unknown_host_key',
        message: 'Host key verification failed.',
        hostKey: { host: 'git.example.invalid', kind: 'ED25519', fingerprint: 'SHA256:abc' },
      });
      await new Promise((r) => setTimeout(r, 150));
      const asked = document.body.textContent?.includes('Trust git.example.invalid?') ?? false;
      // A tab switch away and back is not putting the repository away.
      expect(asked).toBe(true);
    });
  }
});

describe('a sign-in answering after another tab was chosen', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });
  const GITEA = { host: { kind: 'gitea', origin: 'https://git.example.invalid', owner: 'ada', repo: 'notes' }, detail: null, token: 'none' };
  const GITHUB = { host: { kind: 'github', origin: 'https://github.com', owner: 'bob', repo: 'other' }, detail: null, token: 'none' };

  it('leaves OTHER showing its own host', async () => {
    let release: (v: unknown) => void = () => undefined;
    const { container } = twoTabs({
      hosting_status: (a: { path: string }) => (a.path === REPO ? GITEA : GITHUB),
      hosting_login: () => new Promise((resolve) => { release = resolve; }),
      hosting_pull_requests: [],
      hosting_checks: { state: 'none', runs: [] },
      hosting_logout: (a: { path: string }) => (a.path === OTHER ? GITHUB : GITEA),
    });
    await rowsUp(container);
    const chip = await waitFor(() => {
      const found = container.querySelector<HTMLElement>('[title="ada/notes at https://git.example.invalid"]');
      if (!found) throw new Error('no host chip');
      return found;
    });
    await fireEvent.click(chip);
    const field = await waitFor(() => {
      const f = document.querySelector<HTMLInputElement>('[aria-label$=" account"] input[type="password"]');
      if (!f) throw new Error('no sheet');
      return f;
    });
    await fireEvent.input(field, { target: { value: 'tok-for-gitea' } });
    await fireEvent.click([...document.querySelectorAll<HTMLButtonElement>('[aria-label$=" account"] button')].find((b) => b.textContent?.trim() === 'Sign in') as HTMLElement);
    await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'hosting_login')).toBe(true));
    await fireEvent.click([...container.querySelectorAll('nav.bar .tab .pick')][1] as HTMLElement);
    await waitFor(() => {
      if (opensOf(OTHER) < 1) throw new Error('other not open');
    });
    await rowsUp(container);
    await waitFor(() => {
      if (!container.querySelector('[title="bob/other at https://github.com"]')) throw new Error('other host not shown');
    });
    release({ ...GITEA, token: 'own' });
    await new Promise((r) => setTimeout(r, 200));
    // Written over OTHER's view, its chip named REPO's server, and its sheet's Sign out dropped
    // OTHER's own token.
    const chipNow = [...container.querySelectorAll<HTMLElement>('[title$="github.com"], [title$="git.example.invalid"]')].map((e) => e.title);
    expect(chipNow).toEqual(['bob/other at https://github.com']);
  });
});

const AGENT = { useAgent: true, privateKey: '', publicKey: '', command: null, credentialHelper: '' };
const SCOPES = {
  effective: AGENT,
  global: AGENT,
  local: { signsIn: { kind: 'inherit' }, publicKey: null, credentialHelper: null },
  inherited: null,
  remotes: ['origin'],
};
const PREFS = {
  profile_list: registryOf('work'),
  ssh_read: SCOPES,
  ssh_read_app: AGENT,
  signing_read: signingScopes(),
  repo_config_read: null,
  experimental_git: { chosen: { kind: 'system' }, candidates: [], effective: '/usr/bin/git' },
  repo_identity: { effective: { name: 'Ada', email: 'ada@example.invalid' }, local: { name: null, email: null } },
};

async function startKeyTest(container: HTMLElement) {
  await openSettings({ getByLabelText: (l: string) => container.querySelector(`[aria-label="${l}"]`) as HTMLElement });
  const button = await waitFor(() => {
    const found = [...document.querySelectorAll<HTMLButtonElement>('nav button.pane')].find((b) => b.textContent?.trim() === 'SSH');
    if (!found) throw new Error('no SSH pane');
    return found;
  });
  await fireEvent.click(button);
  const test = await waitFor(() => {
    const found = [...document.querySelectorAll<HTMLButtonElement>('button')].find((b) => b.textContent?.trim() === 'Test this key');
    if (!found || found.disabled) throw new Error('no test button');
    return found;
  });
  await fireEvent.click(test);
  await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'ssh_test')).toBe(true));
}

const UNKNOWN = {
  code: 'unknown_host_key',
  message: 'Host key verification failed.',
  hostKey: { host: 'git.example.invalid', kind: 'ED25519', fingerprint: 'SHA256:abc' },
};

describe('a key test, and its repository put away by closing its only tab beside another', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  for (const prefsOpen of [false, true]) {
    it(`asks nothing once REPO was closed beside OTHER and reopened (settings ${prefsOpen ? 'left open' : 'closed'} across the close)`, async () => {
      let fail: (e: unknown) => void = () => undefined;
      const { container } = twoTabs({
        ...PREFS,
        ssh_test: () =>
          new Promise((_, reject) => {
            fail = reject;
          }),
        ssh_trust_host_key: null,
      });
      await rowsUp(container);
      await startKeyTest(container);
      if (!prefsOpen) {
        await fireEvent.click([...document.querySelectorAll<HTMLButtonElement>('.prefs button.shut')][0] as HTMLElement);
        await new Promise((r) => setTimeout(r, 50));
      }
      await closeActive('repo');
      await waitFor(() => {
        if (opensOf(OTHER) < 1) throw new Error('other not open');
      });
      await rowsUp(container);
      if (prefsOpen) {
        await fireEvent.click([...document.querySelectorAll<HTMLButtonElement>('.prefs button.shut')][0] as HTMLElement);
        await new Promise((r) => setTimeout(r, 50));
      }
      await reopenFromRecent(container, REPO, opensOf(REPO));
      await new Promise((r) => setTimeout(r, 50));
      fail(UNKNOWN);
      await new Promise((r) => setTimeout(r, 150));
      const asked = document.body.textContent?.includes('Trust git.example.invalid?') ?? false;
      const trust = [...document.querySelectorAll<HTMLButtonElement>('[role="dialog"] button')].find((b) => b.textContent?.trim() === 'Trust');
      if (trust) {
        await new Promise((r) => setTimeout(r, 600));
        await fireEvent.click(trust);
        await new Promise((r) => setTimeout(r, 100));
      }
      const tabsNow = [...container.querySelectorAll('nav.bar .tab')].map((t) => t.textContent?.trim());
      expect({
        tabsNow,
        asked,
        trusted: invoke.mock.calls.filter(([cmd]) => cmd === 'ssh_trust_host_key').length,
        tests: invoke.mock.calls.filter(([cmd]) => cmd === 'ssh_test').map(([, a]) => (a as { path: string }).path),
      }).toEqual({ tabsNow, asked: false, trusted: 0, tests: [REPO] });
    });
  }

  it('control: asks nothing once the LAST tab closed and REPO was reopened', async () => {
    let fail: (e: unknown) => void = () => undefined;
    const { container } = twoTabs({
      ...PREFS,
      ssh_test: () =>
        new Promise((_, reject) => {
          fail = reject;
        }),
      ssh_trust_host_key: null,
    });
    await rowsUp(container);
    // Close OTHER first, so REPO's is the last tab.
    await fireEvent.click([...container.querySelectorAll('nav.bar .tab .pick')][1] as HTMLElement);
    await waitFor(() => {
      if (opensOf(OTHER) < 1) throw new Error('other not open');
    });
    await rowsUp(container);
    await closeActive('other');
    await waitFor(() => {
      if (opensOf(REPO) < 2) throw new Error('repo not back');
    });
    await rowsUp(container);
    await startKeyTest(container);
    await fireEvent.click([...document.querySelectorAll<HTMLButtonElement>('.prefs button.shut')][0] as HTMLElement);
    await new Promise((r) => setTimeout(r, 50));
    await closeActive('repo');
    await new Promise((r) => setTimeout(r, 100));
    const line = await waitFor(() => {
      const found = [...container.querySelectorAll<HTMLButtonElement>('.start button.repo')].find((b) => b.title === REPO);
      if (!found) throw new Error('no recent entry');
      return found;
    });
    const before = opensOf(REPO);
    await fireEvent.click(line);
    await waitFor(() => {
      if (opensOf(REPO) <= before) throw new Error('not reopened');
    });
    await rowsUp(container);
    await new Promise((r) => setTimeout(r, 50));
    fail(UNKNOWN);
    await new Promise((r) => setTimeout(r, 150));
    const asked = document.body.textContent?.includes('Trust git.example.invalid?') ?? false;
    expect(asked).toBe(false);
  });
});

describe('a key test with Settings open across its repository closing beside another, and opened again there', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  it('asks nothing about the host', async () => {
    let fail: (e: unknown) => void = () => undefined;
    const { container } = twoTabs({
      ...PREFS,
      ssh_test: () =>
        new Promise((_, reject) => {
          fail = reject;
        }),
      ssh_trust_host_key: null,
    });
    await rowsUp(container);
    await startKeyTest(container);
    await closeActive('repo');
    await waitFor(() => {
      if (opensOf(OTHER) < 1) throw new Error('other not open');
    });
    await rowsUp(container);
    await waitFor(() => {
      if (!invoke.mock.calls.some(([cmd, a]) => cmd === 'ssh_read' && (a as { path: string }).path === OTHER)) throw new Error('other ssh not read');
    });
    await fireEvent.click([...document.querySelectorAll<HTMLButtonElement>('.prefs button.shut')][0] as HTMLElement);
    await new Promise((r) => setTimeout(r, 50));
    await reopenFromRecent(container, REPO, opensOf(REPO));
    const reads = invoke.mock.calls.filter(([cmd, a]) => cmd === 'ssh_read' && (a as { path: string }).path === REPO).length;
    await openSettings({ getByLabelText: (l: string) => container.querySelector(`[aria-label="${l}"]`) as HTMLElement });
    await waitFor(() => {
      if (invoke.mock.calls.filter(([cmd, a]) => cmd === 'ssh_read' && (a as { path: string }).path === REPO).length <= reads) throw new Error('repo ssh not read again');
    });
    await new Promise((r) => setTimeout(r, 50));
    fail(UNKNOWN);
    await new Promise((r) => setTimeout(r, 150));
    const asked = document.body.textContent?.includes('Trust git.example.invalid?') ?? false;
    expect(asked).toBe(false);
  });
});

describe('a sign-in or sign-out begun under one profile, answering under another on the same repository', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });
  const HOST = { kind: 'gitea', origin: 'https://git.example.invalid', owner: 'ada', repo: 'notes' };

  /** Both profiles have REPO in their tab 1; each has its own token source for the host. */
  function sameRepoTwoProfiles(tokens: Record<string, string>, over: Record<string, unknown>) {
    let profile = 'work';
    const session = () => ({ tabs: [{ id: 1, path: REPO, group: null, submodule: null }], active: 1, groups: [] });
    const table = answers({
      profile_list: () => registryOf(profile),
      profile_switch: (a: { id: string }) => {
        profile = a.id;
        return { registry: registryOf(profile), session: session(), recents: [] };
      },
      session_get: () => session(),
      tab_activate: () => session(),
      hosting_status: () => ({ host: HOST, detail: null, token: tokens[profile] }),
      hosting_pull_requests: [],
      hosting_checks: { state: 'none', runs: [] },
      ...over,
    });
    invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
      if (!(cmd in table)) throw new Error(`unstubbed command ${cmd}`);
      const answer = table[cmd];
      if (answer instanceof Error) throw answer;
      return typeof answer === 'function' ? (answer as (x: unknown, p: string) => unknown)(args, profile) : answer;
    });
    return { view: render(App), profile: () => profile };
  }

  async function openSheet(container: HTMLElement) {
    const chip = await waitFor(() => {
      const found = container.querySelector<HTMLElement>('[title="ada/notes at https://git.example.invalid"]');
      if (!found) throw new Error('no host chip');
      return found;
    });
    await fireEvent.click(chip);
    return waitFor(() => {
      const sheet = document.querySelector<HTMLElement>('[aria-label="Gitea account"]');
      if (!sheet) throw new Error('no sheet');
      return sheet;
    });
  }

  async function toPersonal(container: HTMLElement) {
    await fireEvent.click(container.querySelector('.strip .chip') as HTMLElement);
    const personal = await waitFor(() => {
      const found = [...document.querySelectorAll('.menu button')].find((b) => b.textContent?.includes('Personal'));
      if (!found) throw new Error('no personal item');
      return found as HTMLElement;
    });
    await fireEvent.click(personal);
    await waitFor(() => {
      if (!container.querySelector('.strip .chip')?.textContent?.includes('Personal')) throw new Error('still work');
    });
    await rowsUp(container);
    await waitFor(() => {
      if (invoke.mock.calls.filter(([cmd]) => cmd === 'hosting_status').length < 2) throw new Error('host not read again');
    });
    await new Promise((r) => setTimeout(r, 50));
  }

  it('sign-in: Personal (on the shared token) is not shown as signed in with a token of its own', async () => {
    let release: (v: unknown) => void = () => undefined;
    const tokens: Record<string, string> = { work: 'none', personal: 'shared' };
    const { view } = sameRepoTwoProfiles(tokens, {
      hosting_login: (_a: unknown, p: string) =>
        new Promise((resolve) => {
          release = () => {
            tokens[p] = 'own';
            resolve({ host: HOST, detail: null, token: 'own' });
          };
        }),
      hosting_logout: () => ({ host: HOST, detail: null, token: 'none' }),
    });
    const { container } = view;
    await rowsUp(container);
    const sheet = await openSheet(container);
    await fireEvent.input(sheet.querySelector('input[type="password"]') as HTMLInputElement, { target: { value: 'work-token' } });
    await fireEvent.click([...sheet.querySelectorAll('button')].find((b) => b.textContent?.trim() === 'Sign in') as HTMLElement);
    await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'hosting_login')).toBe(true));
    // Closed while the host checks the token, then the profile chip.
    await fireEvent.click([...sheet.querySelectorAll('button')].find((b) => b.textContent?.trim() === 'Close') as HTMLElement);
    await toPersonal(container);
    release(null);
    await new Promise((r) => setTimeout(r, 200));
    const again = await openSheet(container);
    const state = again.querySelector('.state')?.textContent?.trim();
    const out = [...again.querySelectorAll('button')].find((b) => b.classList.contains('out'))?.textContent?.trim();
    expect({ backendSaysPersonalUses: tokens.personal, state, out }).toEqual({
      backendSaysPersonalUses: 'shared',
      state: 'Signed in for every profile, with the token the command line stored.',
      out: 'Sign out everywhere',
    });
  });

  it('sign-out: Personal (with a token of its own) is not shown as having none', async () => {
    let release: (v: unknown) => void = () => undefined;
    const tokens: Record<string, string> = { work: 'own', personal: 'own' };
    const { view } = sameRepoTwoProfiles(tokens, {
      hosting_logout: (_a: unknown, p: string) =>
        new Promise((resolve) => {
          release = () => {
            tokens[p] = 'none';
            resolve({ host: HOST, detail: null, token: 'none' });
          };
        }),
    });
    const { container } = view;
    await rowsUp(container);
    const sheet = await openSheet(container);
    await fireEvent.click([...sheet.querySelectorAll('button')].find((b) => b.classList.contains('out')) as HTMLElement);
    await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'hosting_logout')).toBe(true));
    await fireEvent.click([...sheet.querySelectorAll('button')].find((b) => b.textContent?.trim() === 'Close') as HTMLElement);
    await toPersonal(container);
    release(null);
    await new Promise((r) => setTimeout(r, 200));
    const again = await openSheet(container);
    const state = again.querySelector('.state')?.textContent?.trim();
    expect({ backendSaysPersonalUses: tokens.personal, state }).toEqual({
      backendSaysPersonalUses: 'own',
      state: 'Signed in as Personal. No other profile can see this token.',
    });
  });
});

describe('a server placed under one profile, answering under another on the same repository', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });
  const HOST = { kind: 'gitea', origin: 'https://git.example.invalid', owner: 'ada', repo: 'notes' };

  it('Personal (on the shared token) is not shown as signed in with a token of its own', async () => {
    let profile = 'work';
    let placed = false;
    const tokens: Record<string, string> = { work: 'own', personal: 'shared' };
    let release: () => void = () => undefined;
    const session = () => ({ tabs: [{ id: 1, path: REPO, group: null, submodule: null }], active: 1, groups: [] });
    const table = answers({
      profile_list: () => registryOf(profile),
      profile_switch: (a: { id: string }) => {
        profile = a.id;
        return { registry: registryOf(profile), session: session(), recents: [] };
      },
      session_get: () => session(),
      tab_activate: () => session(),
      hosting_status: () => (placed ? { host: HOST, detail: null, token: tokens[profile] } : { host: null, detail: null, token: 'none', unplaced: 'git.example.invalid' }),
      hosting_declare: () => {
        const asked = profile;
        return new Promise((resolve) => {
          release = () => {
            placed = true;
            resolve({ host: HOST, detail: null, token: tokens[asked] });
          };
        });
      },
      hosting_pull_requests: [],
      hosting_checks: { state: 'none', runs: [] },
    });
    invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
      if (!(cmd in table)) throw new Error(`unstubbed command ${cmd}`);
      const answer = table[cmd];
      if (answer instanceof Error) throw answer;
      return typeof answer === 'function' ? (answer as (x: unknown) => unknown)(args) : answer;
    });
    const { container } = render(App);
    await rowsUp(container);
    const place = await waitFor(() => {
      const found = container.querySelector<HTMLButtonElement>('button[title="Say what git.example.invalid runs"]');
      if (!found) throw new Error('no server to place');
      return found;
    });
    await fireEvent.click(place);
    await fireEvent.click(await waitFor(() => {
      const found = [...container.querySelectorAll<HTMLButtonElement>('[role="dialog"] button')].find((b) => b.textContent?.trim() === 'Gitea or Forgejo');
      if (!found) throw new Error('no question');
      return found;
    }));
    await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'hosting_declare')).toBe(true));
    await fireEvent.click(container.querySelector('.strip .chip') as HTMLElement);
    await fireEvent.click(await waitFor(() => {
      const found = [...document.querySelectorAll('.menu button')].find((b) => b.textContent?.includes('Personal'));
      if (!found) throw new Error('no personal item');
      return found as HTMLElement;
    }));
    await waitFor(() => {
      if (!container.querySelector('.strip .chip')?.textContent?.includes('Personal')) throw new Error('still work');
    });
    await rowsUp(container);
    await waitFor(() => {
      if (invoke.mock.calls.filter(([cmd]) => cmd === 'hosting_status').length < 2) throw new Error('host not read again');
    });
    await new Promise((r) => setTimeout(r, 50));
    release();
    await new Promise((r) => setTimeout(r, 200));
    const chip = await waitFor(() => {
      const found = container.querySelector<HTMLElement>('[title="ada/notes at https://git.example.invalid"]');
      if (!found) throw new Error('no host chip');
      return found;
    });
    await fireEvent.click(chip);
    const sheet = await waitFor(() => {
      const s = document.querySelector<HTMLElement>('[aria-label="Gitea account"]');
      if (!s) throw new Error('no sheet');
      return s;
    });
    expect({ backend: tokens.personal, state: sheet.querySelector('.state')?.textContent?.trim() }).toEqual({
      backend: 'shared',
      state: 'Signed in for every profile, with the token the command line stored.',
    });
  });
});

describe('a sign-in answering while another tab\'s account sheet is open', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });
  const GITEA = { host: { kind: 'gitea', origin: 'https://git.example.invalid', owner: 'ada', repo: 'notes' }, detail: null, token: 'none' };
  const GITHUB = { host: { kind: 'github', origin: 'https://github.com', owner: 'bob', repo: 'other' }, detail: null, token: 'none' };

  it('leaves OTHER\'s sheet, and what is typed in it, up', async () => {
    let release: (v: unknown) => void = () => undefined;
    const { container } = twoTabs({
      hosting_status: (a: { path: string }) => (a.path === REPO ? GITEA : GITHUB),
      hosting_login: () => new Promise((resolve) => { release = resolve; }),
      hosting_pull_requests: [],
      hosting_checks: { state: 'none', runs: [] },
    });
    await rowsUp(container);
    await fireEvent.click(await waitFor(() => {
      const found = container.querySelector<HTMLElement>('[title="ada/notes at https://git.example.invalid"]');
      if (!found) throw new Error('no host chip');
      return found;
    }));
    const field = await waitFor(() => {
      const f = document.querySelector<HTMLInputElement>('[aria-label="Gitea account"] input[type="password"]');
      if (!f) throw new Error('no sheet');
      return f;
    });
    await fireEvent.input(field, { target: { value: 'tok-for-gitea' } });
    await fireEvent.click([...document.querySelectorAll<HTMLButtonElement>('[aria-label="Gitea account"] button')].find((b) => b.textContent?.trim() === 'Sign in') as HTMLElement);
    await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'hosting_login')).toBe(true));
    await fireEvent.click([...container.querySelectorAll('nav.bar .tab .pick')][1] as HTMLElement);
    await waitFor(() => {
      if (opensOf(OTHER) < 1) throw new Error('other not open');
    });
    await rowsUp(container);
    await fireEvent.click(await waitFor(() => {
      const found = container.querySelector<HTMLElement>('[title="bob/other at https://github.com"]');
      if (!found) throw new Error('other host not shown');
      return found;
    }));
    const otherField = await waitFor(() => {
      const f = document.querySelector<HTMLInputElement>('[aria-label="GitHub account"] input[type="password"]');
      if (!f) throw new Error('no github sheet');
      return f;
    });
    await fireEvent.input(otherField, { target: { value: 'half-typed' } });
    release({ ...GITEA, token: 'own' });
    await new Promise((r) => setTimeout(r, 200));
    expect(document.querySelector('[aria-label="GitHub account"]')).not.toBeNull();
  });
});

describe('a merge continued, refused for want of an identity after a switch to another tab', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  it('continues nothing in OTHER, and writes no identity there', async () => {
    let refuse: (e: unknown) => void = () => undefined;
    const steps: Array<{ path: string; step: string; message: string | null }> = [];
    const applied: string[] = [];
    const merging = { state: 'merge', labels: { ours: 'ours', theirs: 'theirs', swapped: false }, progress: null, headName: 'master', stoppedAt: null, interactive: false, resumable: true };
    const { container } = twoTabs({
      profile_list: registryOf('work'),
      profile_set_settings: registryOf('work'),
      profile_apply_here: (a: { path: string }) => {
        applied.push(a.path);
        return null;
      },
      repo_operation: merging,
      repo_conflicts: [],
      operation_step: (a: { path: string; step: string; message: string | null }) => {
        steps.push(a);
        if (steps.length === 1) return new Promise((_, reject) => { refuse = reject; });
        return { completed: true, state: 'clean', conflicts: [], message: '' };
      },
    });
    await rowsUp(container);
    const go = await waitFor(() => {
      const b = [...container.querySelectorAll<HTMLButtonElement>('button.primary')].find((x) => x.textContent?.trim() === 'Continue');
      if (!b || b.disabled) throw new Error('no continue');
      return b;
    });
    await fireEvent.click(go);
    await waitFor(() => expect(steps.length).toBe(1));
    await fireEvent.click([...container.querySelectorAll('nav.bar .tab .pick')][1] as HTMLElement);
    await waitFor(() => {
      if (opensOf(OTHER) < 1) throw new Error('other not open');
    });
    await rowsUp(container);
    await new Promise((r) => setTimeout(r, 50));
    refuse({ code: 'git_exit', message: 'Author identity unknown\n\n*** Please tell me who you are.\n\nfatal: unable to auto-detect email address' });
    const asked = await waitFor(() => {
      const d = [...document.querySelectorAll('[role="dialog"]')].find((x) => x.textContent?.includes('Git does not know who you are'));
      if (!d) throw new Error('not asked');
      return d as HTMLElement;
    }).catch(() => null);
    if (asked) {
      await fireEvent.input(asked.querySelector('input') as HTMLInputElement, { target: { value: 'Ada' } });
      await fireEvent.click([...asked.querySelectorAll('button')].find((b) => b.textContent?.trim() === 'OK') as HTMLElement);
      const second = await waitFor(() => {
        const d = [...document.querySelectorAll('[role="dialog"]')].find((x) => x.textContent?.includes('And an address'));
        if (!d) throw new Error('no address question');
        return d as HTMLElement;
      });
      await fireEvent.input(second.querySelector('input') as HTMLInputElement, { target: { value: 'ada@example.invalid' } });
      await fireEvent.click([...second.querySelectorAll('button')].find((b) => b.textContent?.trim() === 'OK') as HTMLElement);
      await new Promise((r) => setTimeout(r, 200));
    }
    const front = container.querySelector('nav.bar .tab.active, nav.bar .tab[aria-selected="true"]')?.textContent?.trim();
    expect({ front, askedOverOther: asked !== null, applied, steps: steps.map((s) => `${s.step} ${s.path}`) }).toEqual({
      front,
      askedOverOther: false,
      applied: [],
      steps: [`continue ${REPO}`],
    });
    expect(container.querySelector('.error')?.textContent ?? '').not.toContain('Please tell me who you are');
  });

  it('says nothing in OTHER of where the step in REPO stopped', async () => {
    let stop: (out: unknown) => void = () => undefined;
    const merging = { state: 'merge', labels: { ours: 'ours', theirs: 'theirs', swapped: false }, progress: null, headName: 'master', stoppedAt: null, interactive: false, resumable: true };
    const { container } = twoTabs({
      profile_list: registryOf('work'),
      repo_operation: merging,
      repo_conflicts: [],
      operation_step: () => new Promise((resolve) => { stop = resolve; }),
    });
    await rowsUp(container);
    await fireEvent.click(await waitFor(() => {
      const b = [...container.querySelectorAll<HTMLButtonElement>('button.primary')].find((x) => x.textContent?.trim() === 'Continue');
      if (!b || b.disabled) throw new Error('no continue');
      return b;
    }));
    await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'operation_step')).toBe(true));
    await fireEvent.click([...container.querySelectorAll('nav.bar .tab .pick')][1] as HTMLElement);
    await waitFor(() => {
      if (opensOf(OTHER) < 1) throw new Error('other not open');
    });
    await rowsUp(container);

    stop({ completed: false, state: 'merge', conflicts: [], message: 'error: commit-msg hook of REPO refused the message' });
    await new Promise((r) => setTimeout(r, 150));

    expect(container.textContent).not.toContain('commit-msg hook of REPO');
  });
});

describe('a commit refused by its hook after a switch to another tab', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  it('keeps the message that was not committed', async () => {
    let refuse: (e: unknown) => void = () => undefined;
    const { container } = twoTabs({
      repo_status: { entries: [{ path: 'a.txt', staged: 'modified', worktree: null, conflict: null }], conflicted: [] },
      commit_staged: () => new Promise((_, reject) => { refuse = reject; }),
    });
    await rowsUp(container);
    await waitFor(() => {
      if (!container.querySelector('button.row.wip')) throw new Error('no working copy row yet');
    });
    await fireEvent.click(container.querySelector('button.row.wip') as HTMLButtonElement);
    const summary = await waitFor(() => {
      const s = container.querySelector<HTMLInputElement>('input.summary');
      if (!s) throw new Error('no staging panel yet');
      return s;
    });
    summary.value = 'Explain the long change';
    await fireEvent.input(summary);
    await fireEvent.click(container.querySelector('button.commit') as HTMLButtonElement);
    await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'commit_staged')).toBe(true));
    await fireEvent.click([...container.querySelectorAll('nav.bar .tab .pick')][1] as HTMLElement);
    await waitFor(() => {
      if (opensOf(OTHER) < 1) throw new Error('other not open');
    });
    await rowsUp(container);
    await new Promise((r) => setTimeout(r, 50));
    refuse({ code: 'git_exit', message: 'git commit exited with 1: pre-commit hook: lint failed' });
    await new Promise((r) => setTimeout(r, 200));
    await fireEvent.click([...container.querySelectorAll('nav.bar .tab .pick')][0] as HTMLElement);
    await waitFor(() => {
      if (opensOf(REPO) < 2) throw new Error('repo not back');
    });
    await rowsUp(container);
    await fireEvent.click(await waitFor(() => {
      const w = container.querySelector<HTMLButtonElement>('button.row.wip');
      if (!w) throw new Error('no wip');
      return w;
    }));
    const again = await waitFor(() => {
      const s = container.querySelector<HTMLInputElement>('input.summary');
      if (!s) throw new Error('no staging panel yet');
      return s;
    });
    expect(again.value).toBe('Explain the long change');
    expect(document.body.textContent).toContain('Nothing committed');
    expect(document.body.textContent).toContain('pre-commit hook: lint failed');
  });
});

function tabsOf(
  initial: Array<{ id: number; path: string }>,
  firstActive: number,
  resolve: (p: string) => string,
  over: Record<string, unknown> = {},
) {
  let tabsNow: Array<{ id: number; path: string; group: null; submodule: string | null }> = initial.map((t) => ({ ...t, group: null, submodule: null }));
  let active = firstActive;
  let next = 100;
  const session = () => ({ tabs: tabsNow.map((t) => ({ ...t })), active, groups: [] });
  const table = answers({
    initial_repo: '.',
    start_page: { recent: [], cloneDefault: '/home/me' },
    recent_repos: initial.map((t) => ({ path: t.path, name: 'x', opened: 1_756_000_000, missing: false })),
    ssh_keys: [],
    session_get: () => session(),
    tab_activate: (a: { id: number }) => {
      active = Number(a.id);
      return session();
    },
    tab_close: (a: { id: number }) => {
      const id = Number(a.id);
      tabsNow = tabsNow.filter((t) => t.id !== id);
      if (active === id) active = tabsNow[0]?.id ?? 0;
      return session();
    },
    tab_open: (a: { path: string }) => {
      const there = tabsNow.find((t) => t.path === a.path);
      if (there) {
        there.submodule = null;
        active = there.id;
      } else {
        tabsNow = [...tabsNow, { id: next, path: a.path, group: null, submodule: null }];
        active = next;
        next += 1;
      }
      return session();
    },
    // git names a repository by its own folder, links resolved, and a `.git` picked is its parent's.
    open_repo: (a: { path: string }) => {
      const p = resolve(a.path);
      return { path: p, gitDir: `${p}/.git`, gitVersion: '2.43.0', head: { kind: 'branch', name: 'master' }, state: 'clean', commitGraph: true };
    },
    repo_refs: (a: { path: string }) =>
      a.path === REPO
        ? [bref('refs/heads/master', 'master', { kind: 'local_branch' }, 0, 'origin/master'), bref('refs/remotes/origin/master', 'origin/master', { kind: 'remote_branch', remote: 'origin' }, 1)]
        : [],
    force_plan: MASTER_PLAN,
    unpushed_merges: false,
    ...over,
  });
  invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
    if (!(cmd in table)) throw new Error(`unstubbed command ${cmd}`);
    const answer = table[cmd];
    if (answer instanceof Error) throw answer;
    return typeof answer === 'function' ? (answer as (x: unknown) => unknown)(args) : answer;
  });
  return { view: render(App), tabs: () => tabsNow.map((t) => `${t.id}:${t.path}`), active: () => active };
}

const LINK = '/link/repo';
const resolveLink = (p: string) => (p === LINK ? REPO : p === `${REPO}/.git` ? REPO : p);

async function forceIfAsked(container: HTMLElement) {
  const asked = refusalQuestion(container);
  if (asked === 'asked') {
    const force = [...container.querySelectorAll<HTMLButtonElement>('[role="dialog"] button')].find((b) => /force/iu.test(b.textContent ?? ''));
    if (force) {
      await fireEvent.click(force);
      await new Promise((r) => setTimeout(r, 200));
    }
  }
  const forcedAt = invoke.mock.calls.filter(([c, a]) => c === 'repo_action' && (a as { action: { kind: string } }).action.kind === 'forcePush').map(([, a]) => (a as { path: string }).path);
  return { asked, forced: forcedAt.length };
}

describe('a repository whose tab path is not the path git names it by', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  for (const [tabPath, title] of [[REPO, 'repo'], [LINK, 'repo'], [`${REPO}/.git`, '.git']] as const) {
    it(`asks nothing once its only tab (${tabPath}) closed beside OTHER and it was reopened`, async () => {
      const push = heldPush();
      const { view } = tabsOf([{ id: 1, path: tabPath }, { id: 2, path: OTHER }], 1, resolveLink, { repo_action: push.repo_action });
      const { container } = view;
      await rowsUp(container);
      await pushFromToolbar(container);
      await closeActive(title);
      await new Promise((r) => setTimeout(r, 200));
      await waitFor(() => {
        if (opensOf(OTHER) < 1) throw new Error('other not in front');
      });
      await rowsUp(container);
      await new Promise((r) => setTimeout(r, 50));
      await reopenFromRecent(container, tabPath, opensOf(tabPath));
      await new Promise((r) => setTimeout(r, 50));
      push.release();
      await new Promise((r) => setTimeout(r, 300));
      expect(await forceIfAsked(container)).toEqual({ asked: 'not asked', forced: 0 });
    });
  }

  for (const [front, closed] of [[LINK, REPO], [REPO, LINK]] as const) {
    it(`still asks with ${front}'s tab in front all along, once the other tab on the same repository (${closed}) closed`, async () => {
      const push = heldPush();
      const { view, active } = tabsOf([{ id: 1, path: closed }, { id: 2, path: OTHER }, { id: 3, path: front }], 3, resolveLink, { repo_action: push.repo_action });
      const { container } = view;
      await rowsUp(container);
      await pushFromToolbar(container);
      await closeActive('repo'); // the first close button named repo: tab 1, which is not in front
      await waitFor(() => {
        if (invoke.mock.calls.filter(([c]) => c === 'tab_close').length < 1) throw new Error('not closed');
      });
      await new Promise((r) => setTimeout(r, 100));
      expect(active()).toBe(3);
      push.release();
      await new Promise((r) => setTimeout(r, 300));
      expect(refusalQuestion(container)).toBe('asked');
    });
  }
});

const MERGING = { state: 'merge', labels: { ours: 'ours', theirs: 'theirs', swapped: false }, progress: null, headName: 'master', stoppedAt: null, interactive: false, resumable: true };
const CLEAN = { state: 'clean', labels: { ours: 'ours', theirs: 'theirs', swapped: false }, progress: null, headName: null, stoppedAt: null, interactive: false, resumable: true };
const WHO = { code: 'git_exit', message: 'Author identity unknown\n\n*** Please tell me who you are.\n\nfatal: unable to auto-detect email address' };

/** Two profiles whose sessions are given, as the app keeps them. */
function profilesOf(work: T[], personal: T[], over: Record<string, unknown> = {}) {
  const sessions: Record<string, { tabs: T[]; active: number; next: number }> = {
    work: { tabs: work, active: work[0]?.id ?? 0, next: 10 },
    personal: { tabs: personal, active: personal[0]?.id ?? 0, next: 20 },
  };
  let profile = 'work';
  const cur = () => sessions[profile] as { tabs: T[]; active: number; next: number };
  const session = () => ({ tabs: cur().tabs.map((t) => ({ ...t })), active: cur().active, groups: [] });
  const table = answers({
    initial_repo: '.',
    profile_list: () => registryOf(profile),
    profile_switch: (a: { id: string }) => {
      profile = a.id;
      return { registry: registryOf(profile), session: session(), recents: [] };
    },
    start_page: { recent: [], cloneDefault: '/home/me' },
    recent_repos: [{ path: REPO, name: 'repo', opened: 1_756_000_000, missing: false }],
    ssh_keys: [],
    session_get: () => session(),
    tab_activate: (a: { id: number }) => {
      cur().active = Number(a.id);
      return session();
    },
    tab_close: (a: { id: number }) => {
      cur().tabs = cur().tabs.filter((t) => t.id !== Number(a.id));
      cur().active = cur().tabs[0]?.id ?? 0;
      return session();
    },
    tab_open: (a: { path: string }) => {
      const c = cur();
      const there = c.tabs.find((t) => t.path === a.path);
      if (there) c.active = there.id;
      else {
        c.tabs = [...c.tabs, { id: c.next, path: a.path, group: null, submodule: null }];
        c.active = c.next;
        c.next += 1;
      }
      return session();
    },
    open_repo: (a: { path: string }) => ({ path: a.path, gitDir: `${a.path}/.git`, gitVersion: '2.43.0', head: { kind: 'branch', name: 'master' }, state: 'clean', commitGraph: true }),
    ...over,
  });
  invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
    if (!(cmd in table)) throw new Error(`unstubbed command ${cmd}`);
    const answer = table[cmd];
    if (answer instanceof Error) throw answer;
    return typeof answer === 'function' ? (answer as (x: unknown) => unknown)(args) : answer;
  });
  return { view: render(App), profile: () => profile };
}

async function switchProfile(container: HTMLElement, to: string) {
  await fireEvent.click(container.querySelector('.strip .chip') as HTMLElement);
  const item = await waitFor(() => {
    const found = [...container.querySelectorAll('.menu button')].find((b) => b.textContent?.includes(to));
    if (!found) throw new Error('no profile item');
    return found as HTMLElement;
  });
  await fireEvent.click(item);
  await waitFor(() => {
    if (!container.querySelector('.strip .chip')?.textContent?.includes(to)) throw new Error('not switched');
  });
}

async function clickContinue(container: HTMLElement) {
  const go = await waitFor(() => {
    const b = [...container.querySelectorAll<HTMLButtonElement>('button.primary')].find((x) => x.textContent?.trim() === 'Continue');
    if (!b || b.disabled) throw new Error('no continue');
    return b;
  });
  await fireEvent.click(go);
}

/** Answers the identity questions if they come, and says whether they came. */
async function answerIdentity(): Promise<boolean> {
  const asked = await waitFor(() => {
    const d = [...document.querySelectorAll('[role="dialog"]')].find((x) => x.textContent?.includes('Git does not know who you are'));
    if (!d) throw new Error('not asked');
    return d as HTMLElement;
  }).catch(() => null);
  if (!asked) return false;
  await fireEvent.input(asked.querySelector('input') as HTMLInputElement, { target: { value: 'Ada' } });
  await fireEvent.click([...asked.querySelectorAll('button')].find((b) => b.textContent?.trim() === 'OK') as HTMLElement);
  const second = await waitFor(() => {
    const d = [...document.querySelectorAll('[role="dialog"]')].find((x) => x.textContent?.includes('And an address'));
    if (!d) throw new Error('no address question');
    return d as HTMLElement;
  });
  await fireEvent.input(second.querySelector('input') as HTMLInputElement, { target: { value: 'ada@example.invalid' } });
  await fireEvent.click([...second.querySelectorAll('button')].find((b) => b.textContent?.trim() === 'OK') as HTMLElement);
  await new Promise((r) => setTimeout(r, 200));
  return true;
}

describe('a merge step refused for want of an identity, its repository put away and in front again', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  function stepping() {
    let refuse: (e: unknown) => void = () => undefined;
    const steps: string[] = [];
    const settings: string[] = [];
    const applied: string[] = [];
    const over = {
      profile_set_settings: (a: { id: string }) => {
        settings.push(a.id);
        return registryOf('work');
      },
      profile_apply_here: (a: { path: string }) => {
        applied.push(a.path);
        return null;
      },
      repo_operation: (a: { path: string }) => (a.path === REPO ? MERGING : CLEAN),
      repo_conflicts: [],
      operation_step: (a: { path: string; step: string }) => {
        steps.push(`${a.step} ${a.path}`);
        if (steps.length === 1) return new Promise((_, reject) => { refuse = reject; });
        return { completed: true, state: 'clean', conflicts: [], message: '' };
      },
    };
    return { over, refuse: (e: unknown) => refuse(e), steps, settings, applied };
  }

  it('closed beside OTHER and reopened: asks nothing, continues nothing', async () => {
    const s = stepping();
    const { view } = tabsOf([{ id: 1, path: REPO }, { id: 2, path: OTHER }], 1, (p) => p, { ...s.over, profile_list: registryOf('work') });
    const { container } = view;
    await rowsUp(container);
    await clickContinue(container);
    await waitFor(() => expect(s.steps.length).toBe(1));
    await closeActive('repo');
    await waitFor(() => {
      if (opensOf(OTHER) < 1) throw new Error('other not in front');
    });
    await rowsUp(container);
    await reopenFromRecent(container, REPO, opensOf(REPO));
    await new Promise((r) => setTimeout(r, 100));
    s.refuse(WHO);
    const asked = await answerIdentity();
    expect({ asked, steps: s.steps, settings: s.settings, applied: s.applied }).toEqual({ asked: false, steps: [`continue ${REPO}`], settings: [], applied: [] });
  });

  it('Work -> Personal, both on REPO: asks nothing under Personal, writes nothing into it, continues nothing', async () => {
    const s = stepping();
    const { view } = profilesOf(
      [{ id: 1, path: REPO, group: null, submodule: null }],
      [{ id: 1, path: REPO, group: null, submodule: null }],
      s.over,
    );
    const { container } = view;
    await rowsUp(container);
    await waitFor(() => {
      if (!container.querySelector('.strip .chip')?.textContent?.includes('Work')) throw new Error('chip not Work');
    });
    await clickContinue(container);
    await waitFor(() => expect(s.steps.length).toBe(1));
    await switchProfile(container, 'Personal');
    await waitFor(() => {
      if (opensOf(REPO) < 2) throw new Error('repo not reopened under Personal');
    });
    await rowsUp(container);
    await new Promise((r) => setTimeout(r, 100));
    s.refuse(WHO);
    const asked = await answerIdentity();
    expect({ asked, steps: s.steps, settings: s.settings, applied: s.applied }).toEqual({ asked: false, steps: [`continue ${REPO}`], settings: [], applied: [] });
  });

  it('control: a switch to OTHER and back still asks, and continues in REPO', async () => {
    const s = stepping();
    const { view } = tabsOf([{ id: 1, path: REPO }, { id: 2, path: OTHER }], 1, (p) => p, { ...s.over, profile_list: registryOf('work') });
    const { container } = view;
    await rowsUp(container);
    await clickContinue(container);
    await waitFor(() => expect(s.steps.length).toBe(1));
    await fireEvent.click([...container.querySelectorAll('nav.bar .tab .pick')][1] as HTMLElement);
    await waitFor(() => {
      if (opensOf(OTHER) < 1) throw new Error('other not open');
    });
    await rowsUp(container);
    await fireEvent.click([...container.querySelectorAll('nav.bar .tab .pick')][0] as HTMLElement);
    await waitFor(() => {
      if (opensOf(REPO) < 2) throw new Error('repo not back');
    });
    await rowsUp(container);
    await new Promise((r) => setTimeout(r, 100));
    s.refuse(WHO);
    const asked = await answerIdentity();
    expect({ asked, steps: s.steps }).toEqual({ asked: true, steps: [`continue ${REPO}`, `continue ${REPO}`] });
  });
});

describe('stage all and commit, with another tab chosen while the staging ran', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  for (const amend of [false, true]) {
    it(`commits nothing in OTHER${amend ? ' (amend ticked, OTHER with nothing staged)' : ''}`, async () => {
      let release: () => void = () => undefined;
      const held = new Promise<void>((r) => { release = r; });
      const commits: Array<{ path: string; message: string; amend: boolean }> = [];
      const unstaged = { entries: [{ path: 'b.txt', staged: null, worktree: 'modified', conflict: null }], conflicted: [] };
      const staged = (p: string) => ({ entries: [{ path: p, staged: 'modified', worktree: null, conflict: null }], conflicted: [] });
      const { view } = tabsOf([{ id: 1, path: REPO }, { id: 2, path: OTHER }], 1, (p) => p, {
        repo_status: (a: { path: string }) => (a.path === REPO ? unstaged : amend ? { entries: [], conflicted: [] } : staged('o.txt')),
        stage_paths: async () => {
          await held;
          return staged('b.txt');
        },
        commit_staged: (a: { path: string; message: string; amend: boolean }) => {
          commits.push({ path: a.path, message: a.message, amend: a.amend });
          return { entries: [], conflicted: [] };
        },
        commit_template: null,
        commit_detail: (a: { path: string }) => ({ commit: { oid: frameOids[0], parents: [], summary: `head of ${a.path}`, body: '', author: 'A', email: 'a@example.invalid', time: 1, committer: 'A', committerEmail: 'a@example.invalid', committerTime: 1, refs: [] }, files: [] }),
      });
      const { container } = view;
      await rowsUp(container);
      await waitFor(() => {
        if (!container.querySelector('button.row.wip')) throw new Error('no working copy row yet');
      });
      await fireEvent.click(container.querySelector('button.row.wip') as HTMLButtonElement);
      const summary = await waitFor(() => {
        const s = container.querySelector<HTMLInputElement>('input.summary');
        if (!s) throw new Error('no staging panel yet');
        return s;
      });
      if (amend) {
        const box = [...container.querySelectorAll<HTMLInputElement>('input[type="checkbox"]')].find((b) => b.closest('label')?.textContent?.toLowerCase().includes('amend'));
        if (!box) throw new Error('no amend box: ' + [...container.querySelectorAll('label')].map((l) => l.textContent?.trim()).join('|'));
        await fireEvent.click(box);
        await new Promise((r) => setTimeout(r, 50));
      }
      summary.value = 'Message written for REPO';
      await fireEvent.input(summary);
      await fireEvent.keyDown(summary, { key: 'Enter', ctrlKey: true, shiftKey: true });
      await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'stage_paths')).toBe(true));
      await fireEvent.click([...container.querySelectorAll('nav.bar .tab .pick')][1] as HTMLElement);
      await waitFor(() => {
        if (opensOf(OTHER) < 1) throw new Error('other not open');
      });
      await rowsUp(container);
      await waitFor(() => {
        if (!invoke.mock.calls.some(([c, a]) => c === 'repo_status' && (a as { path: string }).path === OTHER)) throw new Error('no status of OTHER');
      });
      await new Promise((r) => setTimeout(r, 100));
      release();
      await new Promise((r) => setTimeout(r, 300));
      expect(commits.filter((c) => c.path === OTHER)).toEqual([]);
    });
  }
});

describe('a fixup refused by its hook after a switch to another tab', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  for (const away of [true, false]) {
    it(`says the fixup was not made ${away ? '(OTHER chosen while it ran, then REPO again)' : '(control: REPO left in front)'}`, async () => {
      let refuse: (e: unknown) => void = () => undefined;
      const { view } = tabsOf([{ id: 1, path: REPO }, { id: 2, path: OTHER }], 1, (p) => p, {
        repo_status: (a: { path: string }) => (a.path === REPO ? { entries: [{ path: 'a.txt', staged: 'modified', worktree: null, conflict: null }], conflicted: [] } : { entries: [], conflicted: [] }),
        rev_ancestry: 'behind',
        commit_staged: () => new Promise((_, reject) => { refuse = reject; }),
        commit_note: null,
        repo_notes: [],
      });
      const { container } = view;
      await rowsUp(container);
      await waitFor(() => {
        if (!container.querySelector('button.row.wip')) throw new Error('no working copy row yet');
      });
      const row = container.querySelectorAll<HTMLElement>('li.row')[1] as HTMLElement;
      await fireEvent.contextMenu(row);
      const item = await waitFor(() => {
        const found = [...document.querySelectorAll<HTMLButtonElement>('.menu button')].find((b) => b.textContent?.includes('Fix up with the staged changes'));
        if (!found || found.disabled) throw new Error('no fixup item');
        return found;
      });
      await fireEvent.click(item);
      await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'commit_staged')).toBe(true));
      if (away) {
        await fireEvent.click([...container.querySelectorAll('nav.bar .tab .pick')][1] as HTMLElement);
        await waitFor(() => {
          if (opensOf(OTHER) < 1) throw new Error('other not open');
        });
        await rowsUp(container);
        await new Promise((r) => setTimeout(r, 50));
      }
      refuse({ code: 'git_exit', message: 'git commit exited with 1: pre-commit hook: lint failed' });
      await new Promise((r) => setTimeout(r, 200));
      const saidInOther = document.body.textContent?.includes('lint failed') ?? false;
      if (away) {
        await fireEvent.click([...container.querySelectorAll('nav.bar .tab .pick')][0] as HTMLElement);
        await waitFor(() => {
          if (opensOf(REPO) < 2) throw new Error('repo not back');
        });
        await rowsUp(container);
        await new Promise((r) => setTimeout(r, 100));
      }
      const saidAnywhere = saidInOther || (document.body.textContent?.includes('lint failed') ?? false);
      expect({ saidAnywhere }).toEqual({ saidAnywhere: true });
    });
  }
});

describe('a request opened in one repository answering while another has its own request form open', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  it("leaves OTHER's form, and what is typed in it, up", async () => {
    let answer: (v: unknown) => void = () => undefined;
    const created: string[] = [];
    const topic = bref('refs/heads/topic', 'topic', { kind: 'local_branch' }, 2);
    const theirs = bref('refs/remotes/origin/topic', 'origin/topic', { kind: 'remote_branch', remote: 'origin' }, 2);
    const { view } = tabsOf([{ id: 1, path: REPO }, { id: 2, path: OTHER }], 1, (p) => p, {
      hosting_status: { host: { kind: 'github', origin: 'https://github.com', owner: 'ada', repo: 'notes' }, detail: null, token: 'shared' },
      repo_refs: () => [...masterFollowsOrigin(), topic, theirs],
      hosting_create: (a: { path: string }) => {
        created.push(a.path);
        return new Promise((r) => { answer = r; });
      },
    });
    const { container } = view;
    async function openForm(at: string) {
      await waitFor(() => expect(invoke.mock.calls.some(([cmd, a]) => cmd === 'hosting_status' && (a as { path: string }).path === at)).toBe(true));
      await new Promise((r) => setTimeout(r, 30));
      const dots = await waitFor(() => {
        const found = container.querySelector('[title="What can be done with topic"]');
        if (!found) throw new Error('no topic yet');
        return found as HTMLElement;
      });
      await fireEvent.click(dots);
      const open = await waitFor(() => {
        const found = [...container.querySelectorAll('.menu .label')].find((e) => e.textContent?.trim() === 'Open a pull request from topic');
        if (!found) throw new Error('no request item: ' + [...container.querySelectorAll('.menu .label')].map((e) => e.textContent?.trim()).join('|'));
        return found.closest('button') as HTMLButtonElement;
      });
      await fireEvent.click(open);
      return waitFor(() => {
        const found = container.querySelector<HTMLButtonElement>('button.go');
        if (!found) throw new Error('no form');
        return found;
      });
    }
    await rowsUp(container);
    await fireEvent.click(await openForm(REPO));
    await waitFor(() => expect(created).toEqual([REPO]));
    await fireEvent.click([...container.querySelectorAll('nav.bar .tab .pick')][1] as HTMLElement);
    await waitFor(() => {
      if (opensOf(OTHER) < 1) throw new Error('other not open');
    });
    await rowsUp(container);
    await openForm(OTHER);
    const field = container.querySelector<HTMLInputElement>('[aria-label^="New pull request"] input') as HTMLInputElement;
    field.value = 'Typed in OTHER, half done';
    await fireEvent.input(field);
    answer({ number: 7, title: 'topic', url: '', state: 'open', author: '', draft: false });
    await new Promise((r) => setTimeout(r, 200));
    const still = container.querySelector<HTMLInputElement>('[aria-label^="New pull request"] input');
    expect({ formUp: still !== null, typed: still?.value ?? null }).toEqual({ formUp: true, typed: 'Typed in OTHER, half done' });
  });
});

const pick = (container: HTMLElement, i: number) => [...container.querySelectorAll('nav.bar .tab .pick')][i] as HTMLElement;

async function typeAndCommit(container: HTMLElement, text: string) {
  await waitFor(() => {
    if (!container.querySelector('button.row.wip')) throw new Error('no working copy row yet');
  });
  await fireEvent.click(container.querySelector('button.row.wip') as HTMLButtonElement);
  const summary = await waitFor(() => {
    const s = container.querySelector<HTMLInputElement>('input.summary');
    if (!s) throw new Error('no staging panel yet');
    return s;
  });
  summary.value = text;
  await fireEvent.input(summary);
  await waitFor(() => {
    const b = container.querySelector<HTMLButtonElement>('button.commit');
    if (!b || b.disabled) throw new Error('commit not ready');
  });
  await fireEvent.click(container.querySelector('button.commit') as HTMLButtonElement);
}

describe('a commit refused for want of a name, another tab chosen while the name is saved', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  for (const away of [true, false]) {
    it(away ? 'acts in neither once another tab is chosen during the save' : 'retries in the same repository left in front', async () => {
      let releaseSave: () => void = () => undefined;
      const saving = new Promise<void>((r) => { releaseSave = r; });
      const commits: string[] = [];
      const applied: string[] = [];
      const staged = (p: string) => ({ entries: [{ path: `${p.slice(1)}.txt`, staged: 'modified', worktree: null, conflict: null }], conflicted: [] });
      const { view } = tabsOf([{ id: 1, path: REPO }, { id: 2, path: OTHER }], 1, (p) => p, {
        profile_list: registryOf('work'),
        profile_set_settings: async () => {
          await saving;
          return registryOf('work');
        },
        profile_apply_here: (a: { path: string }) => {
          applied.push(a.path);
          return null;
        },
        repo_status: (a: { path: string }) => staged(a.path),
        commit_template: null,
        commit_staged: (a: { path: string; message: string }) => {
          commits.push(`${a.path}: ${a.message}`);
          if (commits.length === 1) throw WHO;
          return { entries: [], conflicted: [] };
        },
      });
      const { container } = view;
      await rowsUp(container);
      await typeAndCommit(container, 'Message written for REPO');
      await waitFor(() => expect(commits.length).toBe(1));
      expect(await answerIdentityNoWait()).toBe(true);
      if (away) {
        await fireEvent.click(pick(container, 1));
        await waitFor(() => {
          if (opensOf(OTHER) < 1) throw new Error('other not open');
        });
        await rowsUp(container);
        await waitFor(() => {
          if (!invoke.mock.calls.some(([c, a]) => c === 'repo_status' && (a as { path: string }).path === OTHER)) throw new Error('no status of OTHER');
        });
        await new Promise((r) => setTimeout(r, 100));
      }
      releaseSave();
      await new Promise((r) => setTimeout(r, 300));
      expect({ applied, commits }).toEqual(
        away
          ? { applied: [], commits: [`${REPO}: Message written for REPO`] }
          : { applied: [REPO], commits: [`${REPO}: Message written for REPO`, `${REPO}: Message written for REPO`] },
      );
    });
  }
});

/** As `answerIdentity`, without waiting after the second OK. */
async function answerIdentityNoWait(): Promise<boolean> {
  const asked = await waitFor(() => {
    const d = [...document.querySelectorAll('[role="dialog"]')].find((x) => x.textContent?.includes('Git does not know who you are'));
    if (!d) throw new Error('not asked');
    return d as HTMLElement;
  }).catch(() => null);
  if (!asked) return false;
  await fireEvent.input(asked.querySelector('input') as HTMLInputElement, { target: { value: 'Ada' } });
  await fireEvent.click([...asked.querySelectorAll('button')].find((b) => b.textContent?.trim() === 'OK') as HTMLElement);
  const second = await waitFor(() => {
    const d = [...document.querySelectorAll('[role="dialog"]')].find((x) => x.textContent?.includes('And an address'));
    if (!d) throw new Error('no address question');
    return d as HTMLElement;
  });
  await fireEvent.input(second.querySelector('input') as HTMLInputElement, { target: { value: 'ada@example.invalid' } });
  await fireEvent.click([...second.querySelectorAll('button')].find((b) => b.textContent?.trim() === 'OK') as HTMLElement);
  return true;
}

describe('a merge step refused for want of a name, another tab mid-merge chosen while the name is saved', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  for (const away of [true, false]) {
    it(away ? 'acts in neither once another tab is chosen during the save' : 'retries in the same repository left in front', async () => {
      let releaseSave: () => void = () => undefined;
      const saving = new Promise<void>((r) => { releaseSave = r; });
      const steps: string[] = [];
      const applied: string[] = [];
      const { view } = tabsOf([{ id: 1, path: REPO }, { id: 2, path: OTHER }], 1, (p) => p, {
        profile_list: registryOf('work'),
        profile_set_settings: async () => {
          await saving;
          return registryOf('work');
        },
        profile_apply_here: (a: { path: string }) => {
          applied.push(a.path);
          return null;
        },
        repo_operation: MERGING,
        repo_conflicts: [],
        operation_step: (a: { path: string; step: string }) => {
          steps.push(`${a.step} ${a.path}`);
          if (steps.length === 1) throw WHO;
          return { completed: true, state: 'clean', conflicts: [], message: '' };
        },
      });
      const { container } = view;
      await rowsUp(container);
      await clickContinue(container);
      await waitFor(() => expect(steps.length).toBe(1));
      expect(await answerIdentityNoWait()).toBe(true);
      if (away) {
        await fireEvent.click(pick(container, 1));
        await waitFor(() => {
          if (opensOf(OTHER) < 1) throw new Error('other not open');
        });
        await rowsUp(container);
        await waitFor(() => {
          if (!invoke.mock.calls.some(([c, a]) => c === 'repo_operation' && (a as { path: string }).path === OTHER)) throw new Error('no op of OTHER');
        });
        await new Promise((r) => setTimeout(r, 100));
      }
      releaseSave();
      await new Promise((r) => setTimeout(r, 300));
      expect({ applied, steps }).toEqual(
        away
          ? { applied: [], steps: [`continue ${REPO}`] }
          : { applied: [REPO], steps: [`continue ${REPO}`, `continue ${REPO}`] },
      );
    });
  }
});

describe('a commit refused for want of a name, the tab left while the name is written into the repository', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  for (const how of ['switch', 'switch+amend', 'close'] as const) {
    it(`asks nothing more, and commits nowhere else: ${how}`, async () => {
      let releaseApply: () => void = () => undefined;
      const applying = new Promise<void>((r) => { releaseApply = r; });
      const commits: string[] = [];
      const applied: string[] = [];
      const staged = (p: string) => (p === OTHER && how === 'switch+amend' ? { entries: [], conflicted: [] } : { entries: [{ path: `${p.slice(1)}.txt`, staged: 'modified', worktree: null, conflict: null }], conflicted: [] });
      const { view } = tabsOf([{ id: 1, path: REPO }, { id: 2, path: OTHER }], 1, (p) => p, {
        profile_list: registryOf('work'),
        profile_set_settings: registryOf('work'),
        profile_apply_here: async (a: { path: string }) => {
          applied.push(a.path);
          await applying;
          return null;
        },
        repo_status: (a: { path: string }) => staged(a.path),
        commit_template: null,
        commit_detail: (a: { path: string }) => ({ commit: { oid: frameOids[0], parents: [], summary: `head of ${a.path}`, body: '', author: 'A', email: 'a@example.invalid', time: 1, committer: 'A', committerEmail: 'a@example.invalid', committerTime: 1, refs: [] }, files: [] }),
        commit_staged: (a: { path: string; message: string; amend: boolean }) => {
          commits.push(`${a.path}: ${a.amend ? 'amend ' : ''}${a.message}`);
          if (commits.length === 1) throw WHO;
          return { entries: [], conflicted: [] };
        },
      });
      const { container } = view;
      await rowsUp(container);
      if (how === 'switch+amend') {
        await waitFor(() => {
          if (!container.querySelector('button.row.wip')) throw new Error('no wip');
        });
        await fireEvent.click(container.querySelector('button.row.wip') as HTMLButtonElement);
        const box = await waitFor(() => {
          const b = [...container.querySelectorAll<HTMLInputElement>('input[type="checkbox"]')].find((x) => x.closest('label')?.textContent?.toLowerCase().includes('amend'));
          if (!b) throw new Error('no amend box');
          return b;
        });
        await fireEvent.click(box);
        await new Promise((r) => setTimeout(r, 50));
      }
      await typeAndCommit(container, 'Message written for REPO');
      await waitFor(() => expect(commits.length).toBe(1));
      expect(await answerIdentityNoWait()).toBe(true);
      await waitFor(() => expect(applied.length).toBe(1));
      if (how === 'close') await closeActive('repo');
      else await fireEvent.click(pick(container, 1));
      await waitFor(() => {
        if (opensOf(OTHER) < 1) throw new Error('other not open');
      });
      await rowsUp(container);
      await waitFor(() => {
        if (!invoke.mock.calls.some(([c, a]) => c === 'repo_status' && (a as { path: string }).path === OTHER)) throw new Error('no status of OTHER');
      });
      await new Promise((r) => setTimeout(r, 100));
      releaseApply();
      await new Promise((r) => setTimeout(r, 300));
      expect({ applied, commits }).toEqual({ applied: [REPO], commits: [`${REPO}: ${how === 'switch+amend' ? 'amend ' : ''}Message written for REPO`] });
    });
  }
});

describe('a repository open in two tabs by two paths, the one in front closed, the other not yet shown', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  for (const [other, closedTitle] of [[LINK, 'repo'], [`${REPO}/.git`, 'repo'], [REPO, 'repo']] as const) {
    it(`still asks the refusal question once REPO's front tab closed and ${other}'s tab came up`, async () => {
      const push = heldPush();
      // Tab 1 (REPO, in front) pushes; tab 2 shows the same repository by another path; tab 3 is OTHER.
      const tabs = other === REPO ? [{ id: 1, path: LINK }, { id: 2, path: REPO }, { id: 3, path: OTHER }] : [{ id: 1, path: REPO }, { id: 2, path: other }, { id: 3, path: OTHER }];
      const { view, active } = tabsOf(tabs, 1, resolveLink, { repo_action: push.repo_action });
      const { container } = view;
      await rowsUp(container);
      await pushFromToolbar(container);
      await closeActive(closedTitle);
      await waitFor(() => {
        if (invoke.mock.calls.filter(([c]) => c === 'tab_close').length < 1) throw new Error('not closed');
      });
      await waitFor(() => {
        if (!container.querySelector('li.row')) throw new Error('no rows');
      });
      await new Promise((r) => setTimeout(r, 200));
      const shownNow = invoke.mock.calls.filter(([c]) => c === 'open_repo').map(([, a]) => (a as { path: string }).path);
      push.release();
      await new Promise((r) => setTimeout(r, 300));
      expect({ active: active(), opened: shownNow, asked: refusalQuestion(container) }).toEqual({ active: 2, opened: shownNow, asked: 'asked' });
    });
  }
});

describe('a repository open in a second tab on a subfolder, the one in front closed', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });
  it('still asks once the front tab closed and the subfolder tab, never shown, came up', async () => {
    const push = heldPush();
    const res = (p: string) => (p === `${REPO}/src` ? REPO : p);
    const { view, active } = tabsOf([{ id: 1, path: REPO }, { id: 2, path: `${REPO}/src` }, { id: 3, path: OTHER }], 1, res, { repo_action: push.repo_action });
    const { container } = view;
    await rowsUp(container);
    await pushFromToolbar(container);
    await closeActive('repo');
    await waitFor(() => {
      if (opensOf(`${REPO}/src`) < 1) throw new Error('src not opened');
    });
    await rowsUp(container);
    await new Promise((r) => setTimeout(r, 200));
    push.release();
    await new Promise((r) => setTimeout(r, 300));
    expect({ active: active(), asked: refusalQuestion(container) }).toEqual({ active: 2, asked: 'asked' });
  });
  it('still asks where the subfolder tab was shown before', async () => {
    const push = heldPush();
    const res = (p: string) => (p === `${REPO}/src` ? REPO : p);
    const { view, active } = tabsOf([{ id: 1, path: REPO }, { id: 2, path: `${REPO}/src` }, { id: 3, path: OTHER }], 1, res, { repo_action: push.repo_action });
    const { container } = view;
    await rowsUp(container);
    await fireEvent.click(pick(container, 1));
    await waitFor(() => {
      if (opensOf(`${REPO}/src`) < 1) throw new Error('src not opened');
    });
    await rowsUp(container);
    await fireEvent.click(pick(container, 0));
    await waitFor(() => {
      if (opensOf(REPO) < 2) throw new Error('repo not back');
    });
    await rowsUp(container);
    await pushFromToolbar(container);
    await closeActive('repo');
    await waitFor(() => {
      if (opensOf(`${REPO}/src`) < 2) throw new Error('src not opened');
    });
    await rowsUp(container);
    await new Promise((r) => setTimeout(r, 200));
    push.release();
    await new Promise((r) => setTimeout(r, 300));
    expect({ active: active(), asked: refusalQuestion(container) }).toEqual({ active: 2, asked: 'asked' });
  });
});

describe('a request answering after a switch away and back, a new form opened meanwhile', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  it("leaves REPO's new form, and what is typed in it, up", async () => {
    let answer: (v: unknown) => void = () => undefined;
    const created: string[] = [];
    const topic = bref('refs/heads/topic', 'topic', { kind: 'local_branch' }, 2);
    const theirs = bref('refs/remotes/origin/topic', 'origin/topic', { kind: 'remote_branch', remote: 'origin' }, 2);
    const { view } = tabsOf([{ id: 1, path: REPO }, { id: 2, path: OTHER }], 1, (p) => p, {
      hosting_status: { host: { kind: 'github', origin: 'https://github.com', owner: 'ada', repo: 'notes' }, detail: null, token: 'shared' },
      repo_refs: () => [...masterFollowsOrigin(), topic, theirs],
      hosting_create: (a: { path: string }) => {
        created.push(a.path);
        if (created.length === 1) return new Promise((r) => { answer = r; });
        return { number: 8, title: 'x', url: '', state: 'open', author: '', draft: false };
      },
    });
    const { container } = view;
    async function openForm(at: string, n: number) {
      await waitFor(() => expect(invoke.mock.calls.filter(([cmd, a]) => cmd === 'hosting_status' && (a as { path: string }).path === at).length).toBeGreaterThanOrEqual(n));
      await new Promise((r) => setTimeout(r, 30));
      const dots = await waitFor(() => {
        const found = container.querySelector('[title="What can be done with topic"]');
        if (!found) throw new Error('no topic yet');
        return found as HTMLElement;
      });
      await fireEvent.click(dots);
      const open = await waitFor(() => {
        const found = [...container.querySelectorAll('.menu .label')].find((e) => e.textContent?.trim() === 'Open a pull request from topic');
        if (!found) throw new Error('no request item');
        return found.closest('button') as HTMLButtonElement;
      });
      await fireEvent.click(open);
      return waitFor(() => {
        const found = container.querySelector<HTMLButtonElement>('button.go');
        if (!found) throw new Error('no form');
        return found;
      });
    }
    await rowsUp(container);
    await fireEvent.click(await openForm(REPO, 1));
    await waitFor(() => expect(created).toEqual([REPO]));
    await fireEvent.click(pick(container, 1));
    await waitFor(() => {
      if (opensOf(OTHER) < 1) throw new Error('other not open');
    });
    await rowsUp(container);
    await fireEvent.click(pick(container, 0));
    await waitFor(() => {
      if (opensOf(REPO) < 2) throw new Error('repo not back');
    });
    await rowsUp(container);
    await openForm(REPO, 2);
    const field = container.querySelector<HTMLInputElement>('[aria-label^="New pull request"] input') as HTMLInputElement;
    field.value = 'Second request, typed in REPO, half done';
    await fireEvent.input(field);
    answer({ number: 7, title: 'topic', url: '', state: 'open', author: '', draft: false });
    await new Promise((r) => setTimeout(r, 200));
    const still = container.querySelector<HTMLInputElement>('[aria-label^="New pull request"] input');
    expect({ formUp: still !== null, typed: still?.value ?? null }).toEqual({ formUp: true, typed: 'Second request, typed in REPO, half done' });
  });
});

describe('a submodule added in one repository landing while another has its own form open', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  async function openAdd(container: HTMLElement) {
    const link = await waitFor(() => {
      const b = [...container.querySelectorAll<HTMLButtonElement>('button.link')].find((x) => x.textContent?.trim() === 'Add one');
      if (!b) throw new Error('no add-one link');
      return b;
    });
    await fireEvent.click(link);
    return waitFor(() => {
      const s = container.querySelector<HTMLElement>('[aria-label="Add a submodule"]');
      if (!s) throw new Error('no sheet');
      return s;
    });
  }

  it("leaves OTHER's form, and the URL typed in it, up", async () => {
    let land: (v: unknown) => void = () => undefined;
    const sent: string[] = [];
    const { view } = tabsOf([{ id: 1, path: REPO }, { id: 2, path: OTHER }], 1, (p) => p, {
      repo_action: (a: { path: string; action: { kind: string } }) => {
        sent.push(`${a.action.kind} ${a.path}`);
        if (a.action.kind === 'submoduleAdd') return new Promise((r) => { land = r; });
        return { what: a.action.kind, conflicted: false, stopped: false, message: '' };
      },
    });
    const { container } = view;
    await rowsUp(container);
    const sheet = await openAdd(container);
    const url = sheet.querySelector('input') as HTMLInputElement;
    url.value = 'https://example.invalid/lib.git';
    await fireEvent.input(url);
    await fireEvent.click([...sheet.querySelectorAll<HTMLButtonElement>('button.primary')][0] as HTMLButtonElement);
    await waitFor(() => expect(sent).toEqual([`submoduleAdd ${REPO}`]));
    await fireEvent.click(pick(container, 1));
    await waitFor(() => {
      if (opensOf(OTHER) < 1) throw new Error('other not open');
    });
    await rowsUp(container);
    const other = await openAdd(container);
    const otherUrl = other.querySelector('input') as HTMLInputElement;
    otherUrl.value = 'https://example.invalid/typed-in-other.git';
    await fireEvent.input(otherUrl);
    land({ what: 'submoduleAdd', conflicted: false, stopped: false, message: '' });
    await new Promise((r) => setTimeout(r, 200));
    const still = container.querySelector<HTMLElement>('[aria-label="Add a submodule"] input') as HTMLInputElement | null;
    expect({ formUp: still !== null, typed: still?.value ?? null }).toEqual({ formUp: true, typed: 'https://example.invalid/typed-in-other.git' });
  });
});

describe('an interactive rebase stopping while another tab is in front', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  async function openPicker(container: HTMLElement) {
    const row = container.querySelectorAll<HTMLElement>('li.row')[2] as HTMLElement;
    await fireEvent.contextMenu(row);
    const item = await waitFor(() => {
      const found = [...document.querySelectorAll<HTMLButtonElement>('.menu button')].find((b) => /interactively/u.test(b.textContent ?? ''));
      if (!found || found.disabled) throw new Error('no interactive item');
      return found;
    });
    await fireEvent.click(item);
    return waitFor(() => {
      const d = document.querySelector<HTMLElement>('[aria-label="Rebase"]');
      if (!d || d.querySelectorAll('li').length === 0) throw new Error('no picker');
      return d;
    });
  }

  for (const otherPicker of [true, false]) {
    it(otherPicker ? "with OTHER's own picker open: leaves it up, and still says REPO stopped" : 'control: OTHER with no picker: says REPO stopped', async () => {
      let stop: (v: unknown) => void = () => undefined;
      const started: string[] = [];
      const todo = (a: { path: string }) => ({ items: [
        { step: 'pick', oid: 'a'.repeat(40), summary: `first of ${a.path}`, message: null },
        { step: 'pick', oid: 'b'.repeat(40), summary: `second of ${a.path}`, message: null },
      ] });
      const { view } = tabsOf([{ id: 1, path: REPO }, { id: 2, path: OTHER }], 1, (p) => p, {
        rev_ancestry: 'diverged',
        commit_note: null,
        repo_notes: [],
        rebase_todo: todo,
        rebase_start: (a: { path: string }) => {
          started.push(a.path);
          return new Promise((r) => { stop = r; });
        },
      });
      const { container } = view;
      await rowsUp(container);
      const mine = await openPicker(container);
      await fireEvent.click([...mine.querySelectorAll<HTMLButtonElement>('button.primary')][0] as HTMLButtonElement);
      await waitFor(() => expect(started).toEqual([REPO]));
      await fireEvent.click(pick(container, 1));
      await waitFor(() => {
        if (opensOf(OTHER) < 1) throw new Error('other not open');
      });
      await rowsUp(container);
      await new Promise((r) => setTimeout(r, 50));
      if (otherPicker) {
        const theirs = await openPicker(container);
        expect(theirs.textContent).toContain('first of /other');
      }
      const before = invoke.mock.calls.filter(([c, a]) => c === 'repo_operation' && (a as { path: string }).path === OTHER).length;
      stop({ what: 'rebase', conflicted: true, stopped: true, message: 'CONFLICT (content): Merge conflict in only-in-REPO.txt' });
      await new Promise((r) => setTimeout(r, 300));
      const pickerUp = document.querySelector('[aria-label="Rebase"]') !== null;
      const toasts = [...document.querySelectorAll('.toast')].map((t) => (t.textContent ?? '').replace(/\s+/gu, ' ').trim());
      const otherReloaded = invoke.mock.calls.filter(([c, a]) => c === 'repo_operation' && (a as { path: string }).path === OTHER).length - before;
      expect({ pickerUp, toldOfStop: toasts.some((t) => /repo/u.test(t) && /rebase/iu.test(t)) }).toEqual({ pickerUp: otherPicker, toldOfStop: true });
    });
  }
});

describe('a push answering after its repository closed beside tabs not yet shown', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  const UNKNOWN_HOST = {
    code: 'unknown_host_key',
    message: 'Host key verification failed.',
    hostKey: { host: 'git.example.invalid', kind: 'ED25519', fingerprint: 'SHA256:abc' },
  };

  for (const third of [false, true]) {
    it(`asks nothing, ${third ? 'with' : 'without'} a third tab of another repository not yet shown`, async () => {
      let fail: (e: unknown) => void = () => undefined;
      let pushes = 0;
      const repo_action = (args: { path: string; action: { kind: string } }) => {
        if (args.action.kind !== 'push') return Promise.resolve({ what: args.action.kind, conflicted: false, stopped: false, message: '' });
        pushes += 1;
        if (pushes === 1) return new Promise((_, reject) => { fail = reject; });
        return Promise.resolve({ what: 'push', conflicted: false, stopped: false, message: 'pushed' });
      };
      const initial = third
        ? [{ id: 1, path: REPO }, { id: 2, path: OTHER }, { id: 3, path: '/third' }]
        : [{ id: 1, path: REPO }, { id: 2, path: OTHER }];
      const { view, active } = tabsOf(initial, 1, (p) => p, { repo_action, ssh_trust_host_key: null });
      const { container } = view;
      await rowsUp(container);
      await pushFromToolbar(container);
      await closeActive('repo');
      await waitFor(() => {
        if (opensOf(OTHER) < 1) throw new Error('other not in front');
      });
      await rowsUp(container);
      await new Promise((r) => setTimeout(r, 100));
      fail(UNKNOWN_HOST);
      await new Promise((r) => setTimeout(r, 150));
      const asked = document.body.textContent?.includes('Trust git.example.invalid?') ? 'asked' : 'not asked';
      if (asked === 'asked') {
        const trust = [...document.querySelectorAll<HTMLButtonElement>('[role="dialog"] button')].find((b) => b.textContent?.trim() === 'Trust');
        if (trust) await fireEvent.click(trust);
        await new Promise((r) => setTimeout(r, 150));
      }
      const pushedAt = invoke.mock.calls.filter(([c, a]) => c === 'repo_action' && (a as { action: { kind: string } }).action.kind === 'push').map(([, a]) => (a as { path: string }).path);
      const trusted = invoke.mock.calls.filter(([c]) => c === 'ssh_trust_host_key').length;
      // Then the third tab is shown: it holds another repository, so REPO was put away all along.
      if (third) {
        await fireEvent.click(pick(container, 1));
        await waitFor(() => {
          if (opensOf('/third') < 1) throw new Error('third not shown');
        });
      }
      expect({ asked, trusted, pushes: pushedAt.length }).toEqual({ asked: 'not asked', trusted: 0, pushes: 1 });
      const told = [...document.querySelectorAll('.toast')].map((t) => t.textContent ?? '');
      // And the run ended, saying so: waited on for ever, every action after it was refused.
      expect(told.some((t) => t.includes('Host key verification failed.')), told.join(' | ')).toBe(true);
    });
  }
});

describe('a push answering after its repository closed beside a tab on a folder gone', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  it('asks nothing once REPO closed beside OTHER and the gone one, both shown before', async () => {
    let fail: (e: unknown) => void = () => undefined;
    let pushes = 0;
    const repo_action = (args: { path: string; action: { kind: string } }) => {
      if (args.action.kind !== 'push') return Promise.resolve({ what: args.action.kind, conflicted: false, stopped: false, message: '' });
      pushes += 1;
      if (pushes === 1) return new Promise((_, reject) => { fail = reject; });
      return Promise.resolve({ what: 'push', conflicted: false, stopped: false, message: 'pushed' });
    };
    const open_repo = (a: { path: string }) => {
      if (a.path === '/gone') throw { code: 'not_a_repository', message: 'not a git repository: /gone' };
      return { path: a.path, gitDir: `${a.path}/.git`, gitVersion: '2.43.0', head: { kind: 'branch', name: 'master' }, state: 'clean', commitGraph: true };
    };
    const { view, active } = tabsOf([{ id: 1, path: REPO }, { id: 2, path: OTHER }, { id: 3, path: '/gone' }], 1, (p) => p, { repo_action, open_repo, ssh_trust_host_key: null });
    const { container } = view;
    await rowsUp(container);
    // Every tab shown once: OTHER, then the gone one, then back to REPO.
    await fireEvent.click(pick(container, 1));
    await waitFor(() => {
      if (opensOf(OTHER) < 1) throw new Error('other not shown');
    });
    await rowsUp(container);
    await fireEvent.click(pick(container, 2));
    await waitFor(() => {
      if (opensOf('/gone') < 1) throw new Error('gone not shown');
    });
    await new Promise((r) => setTimeout(r, 100));
    await fireEvent.click(pick(container, 0));
    await waitFor(() => {
      if (opensOf(REPO) < 2) throw new Error('repo not back');
    });
    await rowsUp(container);
    await pushFromToolbar(container);
    await closeActive('repo');
    await waitFor(() => {
      if (opensOf(OTHER) < 2) throw new Error('other not in front');
    });
    await rowsUp(container);
    await new Promise((r) => setTimeout(r, 100));
    fail({ code: 'unknown_host_key', message: 'Host key verification failed.', hostKey: { host: 'git.example.invalid', kind: 'ED25519', fingerprint: 'SHA256:abc' } });
    await new Promise((r) => setTimeout(r, 150));
    const asked = document.body.textContent?.includes('Trust git.example.invalid?') ? 'asked' : 'not asked';
    if (asked === 'asked') {
      const trust = [...document.querySelectorAll<HTMLButtonElement>('[role="dialog"] button')].find((b) => b.textContent?.trim() === 'Trust');
      if (trust) await fireEvent.click(trust);
      await new Promise((r) => setTimeout(r, 150));
    }
    const pushedAt = invoke.mock.calls.filter(([c, a]) => c === 'repo_action' && (a as { action: { kind: string } }).action.kind === 'push').map(([, a]) => (a as { path: string }).path);
    expect({ asked, pushes: pushedAt.length }).toEqual({ asked: 'not asked', pushes: 1 });
    const told = [...document.querySelectorAll('.toast')].map((t) => t.textContent ?? '');
    // And the run ended, saying so: waited on for ever, every action after it was refused.
    expect(told.some((t) => t.includes('Host key verification failed.')), told.join(' | ')).toBe(true);
  });
});

describe('a push answering while the engine is still asked what a tab not yet shown holds', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  it('asks nothing once the tab turns out to hold another repository', async () => {
    let fail: (e: unknown) => void = () => undefined;
    let pushes = 0;
    const repo_action = (args: { path: string; action: { kind: string } }) => {
      if (args.action.kind !== 'push') return Promise.resolve({ what: args.action.kind, conflicted: false, stopped: false, message: '' });
      pushes += 1;
      if (pushes === 1) return new Promise((_, reject) => { fail = reject; });
      return Promise.resolve({ what: 'push', conflicted: false, stopped: false, message: 'pushed' });
    };
    let answerThird: () => void = () => undefined;
    const open_repo = (a: { path: string }) => {
      const info = { path: a.path, gitDir: `${a.path}/.git`, gitVersion: '2.43.0', head: { kind: 'branch', name: 'master' }, state: 'clean', commitGraph: true };
      if (a.path !== '/third') return info;
      return new Promise((resolve) => (answerThird = () => resolve(info)));
    };
    const initial = [{ id: 1, path: REPO }, { id: 2, path: OTHER }, { id: 3, path: '/third' }];
    const { view } = tabsOf(initial, 1, (p) => p, { repo_action, open_repo, ssh_trust_host_key: null });
    const { container } = view;
    await rowsUp(container);
    await pushFromToolbar(container);
    await closeActive('repo');
    await waitFor(() => {
      if (opensOf(OTHER) < 1) throw new Error('other not in front');
    });
    await rowsUp(container);

    fail({ code: 'unknown_host_key', message: 'Host key verification failed.', hostKey: { host: 'git.example.invalid', kind: 'ED25519', fingerprint: 'SHA256:abc' } });
    await new Promise((r) => setTimeout(r, 100));
    answerThird();
    await new Promise((r) => setTimeout(r, 150));

    expect(document.body.textContent).not.toContain('Trust git.example.invalid?');
    expect(pushes).toBe(1);
    const told = [...document.querySelectorAll('.toast')].map((t) => t.textContent ?? '');
    // And the run ended, saying so: waited on for ever, every action after it was refused.
    expect(told.some((t) => t.includes('Host key verification failed.')), told.join(' | ')).toBe(true);
  });
});

describe('an interactive rebase refused while another tab is in front with its own picker', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  async function openPicker(container: HTMLElement) {
    const row = container.querySelectorAll<HTMLElement>('li.row')[2] as HTMLElement;
    await fireEvent.contextMenu(row);
    const item = await waitFor(() => {
      const found = [...document.querySelectorAll<HTMLButtonElement>('.menu button')].find((b) => /interactively/u.test(b.textContent ?? ''));
      if (!found || found.disabled) throw new Error('no interactive item');
      return found;
    });
    await fireEvent.click(item);
    return waitFor(() => {
      const d = document.querySelector<HTMLElement>('[aria-label="Rebase"]');
      if (!d || d.querySelectorAll('li').length === 0) throw new Error('no picker');
      return d;
    });
  }

  for (const away of [true, false]) {
    it(`says it ${away ? "in a toast naming REPO, not in OTHER's picker" : "in REPO's own picker, left in front"}`, async () => {
      let refuse: (e: unknown) => void = () => undefined;
      const started: string[] = [];
      const todo = (a: { path: string }) => ({ items: [
        { step: 'pick', oid: 'a'.repeat(40), summary: `first of ${a.path}`, message: null },
        { step: 'pick', oid: 'b'.repeat(40), summary: `second of ${a.path}`, message: null },
      ] });
      const { view } = tabsOf([{ id: 1, path: REPO }, { id: 2, path: OTHER }], 1, (p) => p, {
        rev_ancestry: 'diverged',
        commit_note: null,
        repo_notes: [],
        rebase_todo: todo,
        rebase_start: (a: { path: string }) => {
          started.push(a.path);
          return new Promise((_, reject) => { refuse = reject; });
        },
      });
      const { container } = view;
      await rowsUp(container);
      const mine = await openPicker(container);
      await fireEvent.click([...mine.querySelectorAll<HTMLButtonElement>('button.primary')][0] as HTMLButtonElement);
      await waitFor(() => expect(started).toEqual([REPO]));
      if (away) {
        await fireEvent.click(pick(container, 1));
        await waitFor(() => {
          if (opensOf(OTHER) < 1) throw new Error('other not open');
        });
        await rowsUp(container);
        await new Promise((r) => setTimeout(r, 50));
        const theirs = await openPicker(container);
        expect(theirs.textContent).toContain('first of /other');
      }
      refuse({ code: 'git_exit', message: 'error: cannot rebase: You have unstaged changes in only-in-REPO.txt.' });
      await new Promise((r) => setTimeout(r, 300));
      const picker = document.querySelector('[aria-label="Rebase"]');
      const shownError = picker?.querySelector('.error')?.textContent?.trim() ?? null;
      const pickerOf = picker?.textContent?.includes('first of /other') ? 'OTHER' : picker?.textContent?.includes('first of /repo') ? 'REPO' : 'none';
      const toasts = [...document.querySelectorAll('.toast')].map((t) => (t.textContent ?? '').replace(/\s+/gu, ' ').trim());
      if (away) expect({ pickerOf, shownError }).toEqual({ pickerOf: 'OTHER', shownError: null });
      if (away) expect(toasts.some((t) => /\brepo\b/u.test(t) && t.includes('only-in-REPO.txt')), toasts.join(' | ')).toBe(true);
      else expect(shownError).toContain('only-in-REPO.txt');
    });
  }
});

describe('the fold box ticked while an interactive rebase runs', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  for (const toggle of [true, false]) {
    it(`closes the picker once the run ends, ${toggle ? 'the box ticked during it' : 'the box left alone'}`, async () => {
      let finish: (v: unknown) => void = () => undefined;
      const started: string[] = [];
      let reads = 0;
      const todo = () => {
        reads += 1;
        return { items: [
          { step: 'pick', oid: 'a'.repeat(40), summary: 'add parser', message: null },
          { step: 'fixup', oid: 'b'.repeat(40), summary: 'fixup! add parser', message: null },
        ] };
      };
      const { view } = tabsOf([{ id: 1, path: REPO }, { id: 2, path: OTHER }], 1, (p) => p, {
        rev_ancestry: 'diverged',
        commit_note: null,
        repo_notes: [],
        rebase_todo: todo,
        rebase_start: (a: { path: string }) => {
          started.push(a.path);
          return new Promise((r) => { finish = r; });
        },
      });
      const { container } = view;
      await rowsUp(container);
      const row = container.querySelectorAll<HTMLElement>('li.row')[2] as HTMLElement;
      await fireEvent.contextMenu(row);
      const item = await waitFor(() => {
        const found = [...document.querySelectorAll<HTMLButtonElement>('.menu button')].find((b) => /interactively/u.test(b.textContent ?? ''));
        if (!found || found.disabled) throw new Error('no interactive item');
        return found;
      });
      await fireEvent.click(item);
      const picker = await waitFor(() => {
        const d = document.querySelector<HTMLElement>('[aria-label="Rebase"]');
        if (!d || d.querySelectorAll('li').length === 0) throw new Error('no picker');
        return d;
      });
      await fireEvent.click([...picker.querySelectorAll<HTMLButtonElement>('button.primary')][0] as HTMLButtonElement);
      await waitFor(() => expect(started).toEqual([REPO]));
      const box = picker.querySelector<HTMLInputElement>('label.fold input');
      const boxDisabled = box?.disabled ?? null;
      if (toggle && box) {
        box.checked = false;
        await fireEvent.change(box);
        await new Promise((r) => setTimeout(r, 50));
      }
      finish({ what: 'rebase onto x', conflicted: false, stopped: false, message: '' });
      await new Promise((r) => setTimeout(r, 300));
      const after = document.querySelector<HTMLElement>('[aria-label="Rebase"]');
      const startButton = after ? [...after.querySelectorAll<HTMLButtonElement>('button.primary')][0] : null;
      const state = { boxDisabled, reads, pickerUp: after !== null, startEnabled: startButton ? !startButton.disabled : null };
      expect(state.pickerUp).toBe(false);
    });
  }
});

describe('a sign-in answering once its sheet was closed and a new one opened on the same repository', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });
  const GITEA = { host: { kind: 'gitea', origin: 'https://git.example.invalid', owner: 'ada', repo: 'notes' }, detail: null, token: 'none' };
  const GITHUB = { host: { kind: 'github', origin: 'https://github.com', owner: 'bob', repo: 'other' }, detail: null, token: 'none' };

  for (const how of ['closed and reopened', 'switch away and back', 'control: no new sheet'] as const) {
    it(`leaves the new sheet up: ${how}`, async () => {
      let release: (v: unknown) => void = () => undefined;
      const { container } = twoTabs({
        hosting_status: (a: { path: string }) => (a.path === REPO ? GITEA : GITHUB),
        hosting_login: () => new Promise((resolve) => { release = resolve; }),
        hosting_pull_requests: [],
        hosting_checks: { state: 'none', runs: [] },
      });
      await rowsUp(container);
      const openSheet = async () => {
        await fireEvent.click(await waitFor(() => {
          const found = container.querySelector<HTMLElement>('[title="ada/notes at https://git.example.invalid"]');
          if (!found) throw new Error('no host chip');
          return found;
        }));
        return waitFor(() => {
          const f = document.querySelector<HTMLInputElement>('[aria-label="Gitea account"] input[type="password"]');
          if (!f) throw new Error('no sheet');
          return f;
        });
      };
      const field = await openSheet();
      await fireEvent.input(field, { target: { value: 'tok-first' } });
      await fireEvent.click([...document.querySelectorAll<HTMLButtonElement>('[aria-label="Gitea account"] button')].find((b) => b.textContent?.trim() === 'Sign in') as HTMLElement);
      await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'hosting_login')).toBe(true));
      if (how === 'closed and reopened') {
        await fireEvent.click(document.querySelector('[aria-label="Gitea account"]')?.parentElement as HTMLElement);
        await waitFor(() => {
          if (document.querySelector('[aria-label="Gitea account"]')) throw new Error('still up');
        });
      } else if (how === 'switch away and back') {
        await fireEvent.click(pick(container, 1));
        await waitFor(() => {
          if (opensOf(OTHER) < 1) throw new Error('other not open');
        });
        await rowsUp(container);
        await fireEvent.click(pick(container, 0));
        await waitFor(() => {
          if (opensOf(REPO) < 2) throw new Error('repo not back');
        });
        await rowsUp(container);
      }
      if (how !== 'control: no new sheet') {
        const again = await openSheet();
        await fireEvent.input(again, { target: { value: 'half-typed' } });
      }
      release({ ...GITEA, token: 'own' });
      await new Promise((r) => setTimeout(r, 200));
      const up = document.querySelector('[aria-label="Gitea account"]') !== null;
      if (how !== 'control: no new sheet') expect(up).toBe(true);
    });
  }
});

describe('a submodule deleted while another submodule panel is opened on the same repository', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  it('leaves vendor\'s panel, and the URL typed in it, up', async () => {
    let land: (v: unknown) => void = () => undefined;
    const sent: string[] = [];
    const subs = [
      { name: 'lib', path: 'lib', url: '/srv/lib.git', pinned: '0'.repeat(40), initialised: true },
      { name: 'vendor', path: 'vendor', url: '/srv/vendor.git', pinned: '1'.repeat(40), initialised: true },
    ];
    const { container } = twoTabs({
      repo_submodules: (a: { path: string }) => (a.path === REPO ? subs : []),
      submodule_revision: null,
      submodule_ssh: { key: null, fallback: { kind: 'appLevel' } },
      ssh_read_app: { useAgent: true, privateKey: '', publicKey: '', command: null, credentialHelper: '' },
      repo_action: (a: { path: string; action: { kind: string } }) => {
        sent.push(`${a.action.kind} ${a.path}`);
        if (a.action.kind === 'submoduleRemove') return new Promise((r) => { land = r; });
        return { what: a.action.kind, conflicted: false, stopped: false, message: '' };
      },
    });
    await rowsUp(container);
    const menuOn = async (i: number, label: RegExp) => {
      const rows = await waitFor(() => {
        const found = [...container.querySelectorAll('[data-section="submodules"] li .row')];
        if (found.length < 2) throw new Error('no submodules listed');
        return found;
      });
      await fireEvent.click((rows[i] as HTMLElement).querySelector('.dots') as HTMLElement);
      await fireEvent.click(await waitFor(() => {
        const found = [...document.querySelectorAll('.menu button')].find((e) => label.test(e.textContent ?? ''));
        if (!found) throw new Error(`no item ${label}`);
        return found as HTMLElement;
      }));
    };
    await menuOn(0, /Delete this submodule/u);
    const go = await waitFor(() => {
      const b = [...document.querySelectorAll<HTMLButtonElement>('[role="dialog"] button')].find((x) => x.textContent?.trim() === 'Delete it');
      if (!b) throw new Error('no question');
      return b;
    });
    await fireEvent.click(go);
    await waitFor(() => expect(sent).toEqual([`submoduleRemove ${REPO}`]));
    const close = document.querySelector<HTMLElement>('[aria-label="Edit submodule"] [aria-label="Close (Esc)"]');
    if (close) await fireEvent.click(close);
    await waitFor(() => {
      if (document.querySelector('[aria-label="Edit submodule"]')) throw new Error('panel still up');
    });
    await menuOn(1, /Edit this submodule/u);
    const url = await waitFor(() => {
      const i = document.querySelector<HTMLInputElement>('[aria-label="Edit submodule"] input');
      if (!i || i.value !== '/srv/vendor.git') throw new Error('no vendor panel');
      return i;
    });
    await fireEvent.input(url, { target: { value: 'https://example.invalid/vendor-moved.git' } });
    land({ what: 'submoduleRemove', conflicted: false, stopped: false, message: '' });
    await new Promise((r) => setTimeout(r, 200));
    const still = document.querySelector<HTMLInputElement>('[aria-label="Edit submodule"] input');
    expect({ panelUp: still !== null, typed: still?.value ?? null }).toEqual({ panelUp: true, typed: 'https://example.invalid/vendor-moved.git' });
  });
});

describe('a submodule deletion refused while a panel is opened meanwhile', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  for (const which of ['vendor', 'lib', 'none'] as const) {
    it(`${which === 'none' ? 'no panel opened meanwhile: lib\'s own kept up, saying why' : `${which}'s panel opened meanwhile: kept up, its typed URL kept, and no word of lib's refusal in it`}`, async () => {
      let refuse: (e: unknown) => void = () => undefined;
      const subs = [
        { name: 'lib', path: 'lib', url: '/srv/lib.git', pinned: '0'.repeat(40), initialised: true },
        { name: 'vendor', path: 'vendor', url: '/srv/vendor.git', pinned: '1'.repeat(40), initialised: true },
      ];
      const { container } = twoTabs({
        repo_submodules: (a: { path: string }) => (a.path === REPO ? subs : []),
        submodule_revision: null,
        submodule_ssh: { key: null, fallback: { kind: 'appLevel' } },
        ssh_read_app: { useAgent: true, privateKey: '', publicKey: '', command: null, credentialHelper: '' },
        repo_action: (a: { path: string; action: { kind: string } }) => {
          if (a.action.kind === 'submoduleRemove') return new Promise((_, r) => { refuse = r; });
          return { what: a.action.kind, conflicted: false, stopped: false, message: '' };
        },
      });
      await rowsUp(container);
      const menuOn = async (i: number, label: RegExp) => {
        const rows = await waitFor(() => {
          const found = [...container.querySelectorAll('[data-section="submodules"] li .row')];
          if (found.length < 2) throw new Error('no submodules listed');
          return found;
        });
        await fireEvent.click((rows[i] as HTMLElement).querySelector('.dots') as HTMLElement);
        await fireEvent.click(await waitFor(() => {
          const found = [...document.querySelectorAll('.menu button')].find((e) => label.test(e.textContent ?? ''));
          if (!found) throw new Error(`no item ${label}`);
          return found as HTMLElement;
        }));
      };
      await menuOn(0, /Delete this submodule/u);
      const go = await waitFor(() => {
        const b = [...document.querySelectorAll<HTMLButtonElement>('[role="dialog"] button')].find((x) => x.textContent?.trim() === 'Delete it');
        if (!b) throw new Error('no question');
        return b;
      });
      await fireEvent.click(go);
      await waitFor(() => expect(sentActions().map((a) => a.kind)).toContain('submoduleRemove'));
      if (which === 'none') {
        refuse({ code: 'git_failed', message: "fatal: could not remove submodule 'lib': it has a lock" });
        await new Promise((r) => setTimeout(r, 250));
        const own = document.querySelector('[aria-label="Edit submodule"]');
        expect(own?.querySelector('.error')?.textContent ?? '').toContain('it has a lock');
        return;
      }
      const close = document.querySelector<HTMLElement>('[aria-label="Edit submodule"] [aria-label="Close (Esc)"]');
      if (close) await fireEvent.click(close);
      await waitFor(() => {
        if (document.querySelector('[aria-label="Edit submodule"]')) throw new Error('panel still up');
      });
      await menuOn(which === 'vendor' ? 1 : 0, /Edit this submodule/u);
      const want = which === 'vendor' ? '/srv/vendor.git' : '/srv/lib.git';
      const url = await waitFor(() => {
        const i = document.querySelector<HTMLInputElement>('[aria-label="Edit submodule"] input');
        if (!i || i.value !== want) throw new Error(`no ${which} panel`);
        return i;
      });
      await fireEvent.input(url, { target: { value: `https://example.invalid/${which}-moved.git` } });
      refuse({ code: 'git_failed', message: "fatal: could not remove submodule 'lib': it has a lock" });
      await new Promise((r) => setTimeout(r, 250));
      const panel = document.querySelector('[aria-label="Edit submodule"]');
      const still = panel?.querySelector<HTMLInputElement>('input') ?? null;
      const said = panel?.querySelector('.error')?.textContent ?? null;
      const toasts = [...document.querySelectorAll('.toast')].map((t) => t.textContent ?? '');
      expect({ panelUp: panel !== null, typed: still?.value ?? null, errorInPanel: said }).toEqual({
        panelUp: true,
        typed: `https://example.invalid/${which}-moved.git`,
        errorInPanel: null,
      });
    });
  }
});

describe('an interactive rebase whose picker is dismissed while the list runs', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  for (const how of ['Cancel', 'scrim', 'Escape'] as const) {
    it(`stays up through ${how} and closes once the run ends`, async () => {
      let finish: (v: unknown) => void = () => undefined;
      const started: Array<{ path: string; todo: unknown }> = [];
      let reads = 0;
      const todo = () => {
        reads += 1;
        return { items: [
          { step: 'pick', oid: 'a'.repeat(40), summary: 'add parser', message: null },
          { step: 'pick', oid: 'b'.repeat(40), summary: 'debug print', message: null },
        ] };
      };
      const { view } = tabsOf([{ id: 1, path: REPO }, { id: 2, path: OTHER }], 1, (p) => p, {
        rev_ancestry: 'diverged',
        commit_note: null,
        repo_notes: [],
        rebase_todo: todo,
        rebase_start: (a: { path: string; todo: unknown }) => {
          started.push({ path: a.path, todo: a.todo });
          if (started.length === 1) return new Promise((r) => { finish = r; });
          return { what: 'rebase onto x', conflicted: false, stopped: false, message: '' };
        },
      });
      const { container } = view;
      await rowsUp(container);
      const openPicker = async () => {
        const row = container.querySelectorAll<HTMLElement>('li.row')[2] as HTMLElement;
        await fireEvent.contextMenu(row);
        const item = await waitFor(() => {
          const found = [...document.querySelectorAll<HTMLButtonElement>('.menu button')].find((b) => /interactively/u.test(b.textContent ?? ''));
          if (!found || found.disabled) throw new Error('no interactive item');
          return found;
        });
        await fireEvent.click(item);
        return waitFor(() => {
          const d = document.querySelector<HTMLElement>('[aria-label="Rebase"]');
          if (!d || d.querySelectorAll('li').length === 0) throw new Error('no picker');
          return d;
        });
      };
      const picker = await openPicker();
      // The user drops "debug print" and starts.
      const selects = picker.querySelectorAll<HTMLSelectElement>('select');
      (selects[1] as HTMLSelectElement).value = 'drop';
      await fireEvent.change(selects[1] as HTMLSelectElement);
      await fireEvent.click([...picker.querySelectorAll<HTMLButtonElement>('button.primary')][0] as HTMLButtonElement);
      await waitFor(() => expect(started.length).toBe(1));
      if (how === 'Cancel') {
        await fireEvent.click([...picker.querySelectorAll<HTMLButtonElement>('button')].find((b) => b.textContent?.trim() === 'Cancel') as HTMLButtonElement);
      } else if (how === 'scrim') {
        await fireEvent.click(picker.parentElement as HTMLElement);
      } else {
        await fireEvent.keyDown(window, { key: 'Escape' });
      }
      await new Promise((r) => setTimeout(r, 50));
      const closedMidRun = document.querySelector('[aria-label="Rebase"]') === null;
      if (closedMidRun) await openPicker();
      finish({ what: 'rebase onto x', conflicted: false, stopped: false, message: '' });
      await new Promise((r) => setTimeout(r, 300));
      const after = document.querySelector<HTMLElement>('[aria-label="Rebase"]');
      const startButton = after ? [...after.querySelectorAll<HTMLButtonElement>('button.primary')][0] : null;
      const state = { how, closedMidRun, reads, pickerUpAfterRun: after !== null, startEnabled: startButton ? !startButton.disabled : null, listed: after ? [...after.querySelectorAll('li .summary')].map((s) => s.textContent) : null };
      expect(state.pickerUpAfterRun).toBe(false);
    });
  }
});

describe('a remote renamed and re-pointed, another tab chosen while the rename runs', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  for (const how of ['Ctrl+Tab to OTHER', 'REPO tab closed beside OTHER', 'control: REPO left in front'] as const) {
    it(`${how}: the URL change goes only to REPO`, async () => {
      let release: (v: unknown) => void = () => undefined;
      const edits: string[] = [];
      const lists: Record<string, Array<{ name: string; fetchUrl: string; pushUrls: string[]; pushesWhereItFetches: boolean }>> = {
        [REPO]: [{ name: 'github', fetchUrl: '/srv/github.git', pushUrls: ['/srv/github.git'], pushesWhereItFetches: true }],
        [OTHER]: [{ name: 'origin', fetchUrl: '/srv/other.git', pushUrls: ['/srv/other.git'], pushesWhereItFetches: true }],
      };
      const { container } = twoTabs({
        remote_list: (a: { path: string }) => lists[a.path] ?? [],
        repo_refs: (a: { path: string }) =>
          a.path === REPO
            ? [bref('refs/heads/master', 'master', { kind: 'local_branch' }, 0, 'github/master'), bref('refs/remotes/github/master', 'github/master', { kind: 'remote_branch', remote: 'github' }, 1)]
            : [bref('refs/heads/master', 'master', { kind: 'local_branch' }, 0, 'origin/master'), bref('refs/remotes/origin/master', 'origin/master', { kind: 'remote_branch', remote: 'origin' }, 1)],
        remote_edit: (a: { path: string; edit: { kind: string; name: string; to?: string; url?: string } }) => {
          edits.push(`${a.edit.kind} ${a.edit.name}${a.edit.to ? `->${a.edit.to}` : ''}${a.edit.url ? ` url=${a.edit.url}` : ''} @${a.path}`);
          if (a.edit.kind === 'rename') {
            return new Promise((r) => { release = r; }).then(() => {
              lists[REPO] = [{ name: 'origin', fetchUrl: '/srv/github.git', pushUrls: ['/srv/github.git'], pushesWhereItFetches: true }];
              return lists[REPO];
            });
          }
          if (a.edit.kind === 'setUrl') {
            const list = lists[a.path] ?? [];
            lists[a.path] = list.map((r) => (r.name === a.edit.name ? { ...r, fetchUrl: a.edit.url ?? '', pushUrls: [a.edit.url ?? ''] } : r));
            return lists[a.path];
          }
          return lists[a.path] ?? [];
        },
      });
      await rowsUp(container);
      const head = container.querySelector<HTMLElement>('[data-section="remote"] button.head[title="Remotes"]') as HTMLElement;
      if (head.getAttribute('aria-expanded') === 'false') await fireEvent.click(head);
      const dots = await waitFor(() => {
        const found = container.querySelector<HTMLElement>('[title="What can be done with github"]');
        if (!found) throw new Error('no github row: ' + (container.querySelector('[data-section="remote"]')?.textContent ?? 'no section'));
        return found;
      });
      await fireEvent.click(dots);
      await fireEvent.click(await waitFor(() => {
        const found = [...document.querySelectorAll('.menu button')].find((e) => /Edit URL or rename/u.test(e.textContent ?? ''));
        if (!found) throw new Error('no edit item');
        return found as HTMLElement;
      }));
      const sheet = await waitFor(() => {
        const s = document.querySelector<HTMLElement>('[aria-label="Remotes"]');
        const inputs = s?.querySelectorAll<HTMLInputElement>('.form input') ?? [];
        if (!s || inputs.length < 2 || (inputs[0] as HTMLInputElement).value !== 'github') throw new Error('no edit form');
        return s;
      });
      const [nameField, urlField] = [...sheet.querySelectorAll<HTMLInputElement>('.form input')];
      await fireEvent.input(nameField as HTMLInputElement, { target: { value: 'origin' } });
      await fireEvent.input(urlField as HTMLInputElement, { target: { value: 'git@new-home.example.invalid:me/repo.git' } });
      const save = [...sheet.querySelectorAll<HTMLButtonElement>('button')].find((b) => b.textContent?.trim() === 'Save changes') as HTMLButtonElement;
      await fireEvent.click(save);
      await waitFor(() => expect(edits.length).toBe(1));
      if (how === 'Ctrl+Tab to OTHER') {
        await fireEvent.keyDown(window, { key: 'Tab', ctrlKey: true });
        await waitFor(() => {
          if (opensOf(OTHER) < 1) throw new Error('other not open');
        });
        await rowsUp(container);
        await waitFor(() => expect(invoke.mock.calls.some(([c, a]) => c === 'remote_list' && (a as { path: string }).path === OTHER)).toBe(true));
        await new Promise((r) => setTimeout(r, 50));
      }
      if (how === 'REPO tab closed beside OTHER') {
        const close = [...document.querySelectorAll<HTMLElement>('button')].find((b) => b.getAttribute('aria-label') === 'Close repo (Ctrl W)');
        await fireEvent.click(close as HTMLElement);
        await waitFor(() => {
          if (opensOf(OTHER) < 1) throw new Error('other not open');
        });
        await rowsUp(container);
        await waitFor(() => expect(invoke.mock.calls.some(([c, a]) => c === 'remote_list' && (a as { path: string }).path === OTHER)).toBe(true));
        await new Promise((r) => setTimeout(r, 50));
      }
      release(null);
      await new Promise((r) => setTimeout(r, 200));
      expect(edits.filter((e) => e.endsWith(`@${OTHER}`))).toEqual([]);
      expect(edits).toContain(`setUrl origin url=git@new-home.example.invalid:me/repo.git @${REPO}`);
    });
  }
});

describe('an interactive rebase picker closed by a tab switch while its list runs', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  for (const how of ['Ctrl+Tab away and back', 'control: Escape'] as const) {
    it(`${how}: picker reopened mid-run is not left up once the run ends`, async () => {
      let finish: (v: unknown) => void = () => undefined;
      const started: Array<{ path: string; todo: unknown }> = [];
      let reads = 0;
      const todo = () => {
        reads += 1;
        return { items: [
          { step: 'pick', oid: 'a'.repeat(40), summary: 'add parser', message: null },
          { step: 'pick', oid: 'b'.repeat(40), summary: 'debug print', message: null },
        ] };
      };
      const { view } = tabsOf([{ id: 1, path: REPO }, { id: 2, path: OTHER }], 1, (p) => p, {
        rev_ancestry: 'diverged',
        commit_note: null,
        repo_notes: [],
        rebase_todo: todo,
        rebase_start: (a: { path: string; todo: unknown }) => {
          started.push({ path: a.path, todo: a.todo });
          if (started.length === 1) return new Promise((r) => { finish = r; });
          return { what: 'rebase onto x', conflicted: false, stopped: false, message: '' };
        },
      });
      const { container } = view;
      await rowsUp(container);
      const openPicker = async () => {
        const row = container.querySelectorAll<HTMLElement>('li.row')[2] as HTMLElement;
        await fireEvent.contextMenu(row);
        const item = await waitFor(() => {
          const found = [...document.querySelectorAll<HTMLButtonElement>('.menu button')].find((b) => /interactively/u.test(b.textContent ?? ''));
          if (!found || found.disabled) throw new Error('no interactive item');
          return found;
        });
        await fireEvent.click(item);
        return waitFor(() => {
          const d = document.querySelector<HTMLElement>('[aria-label="Rebase"]');
          if (!d || d.querySelectorAll('li').length === 0) throw new Error('no picker');
          return d;
        });
      };
      const picker = await openPicker();
      const selects = picker.querySelectorAll<HTMLSelectElement>('select');
      (selects[1] as HTMLSelectElement).value = 'drop';
      await fireEvent.change(selects[1] as HTMLSelectElement);
      await fireEvent.click([...picker.querySelectorAll<HTMLButtonElement>('button.primary')][0] as HTMLButtonElement);
      await waitFor(() => expect(started.length).toBe(1));
      if (how === 'Ctrl+Tab away and back') {
        await fireEvent.keyDown(window, { key: 'Tab', ctrlKey: true });
        await waitFor(() => {
          if (opensOf(OTHER) < 1) throw new Error('other not open');
        });
        await rowsUp(container);
        await fireEvent.keyDown(window, { key: 'Tab', ctrlKey: true });
        await waitFor(() => {
          if (opensOf(REPO) < 2) throw new Error('repo not back');
        });
        await rowsUp(container);
      } else {
        await fireEvent.keyDown(window, { key: 'Escape' });
      }
      await new Promise((r) => setTimeout(r, 50));
      const closedMidRun = document.querySelector('[aria-label="Rebase"]') === null;
      if (closedMidRun) await openPicker();
      finish({ what: 'rebase onto x', conflicted: false, stopped: false, message: '' });
      await new Promise((r) => setTimeout(r, 300));
      const after = document.querySelector<HTMLElement>('[aria-label="Rebase"]');
      const startButton = after ? [...after.querySelectorAll<HTMLButtonElement>('button.primary')][0] : null;
      const state = { how, closedMidRun, reads, pickerUpAfterRun: after !== null, startEnabled: startButton ? !startButton.disabled : null, listed: after ? [...after.querySelectorAll('li .summary')].map((s) => s.textContent) : null };
      expect(state.pickerUpAfterRun).toBe(false);
      expect(started).toHaveLength(1);
      // The run is over: a picker opened now is the user's to close again.
      const again = await openPicker();
      const cancel = [...again.querySelectorAll<HTMLButtonElement>('button')].find(
        (b) => b.textContent?.trim() === 'Cancel',
      );
      expect(cancel?.disabled).toBe(false);
    });
  }
});

describe('another repository’s rebase picker while a list runs', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  it('can be dismissed while the other repository’s list runs', async () => {
    let finish: (v: unknown) => void = () => undefined;
    const started: string[] = [];
    const todo = (a: { path: string }) => ({ items: [
      { step: 'pick', oid: 'a'.repeat(40), summary: `first of ${a.path}`, message: null },
      { step: 'pick', oid: 'b'.repeat(40), summary: `second of ${a.path}`, message: null },
    ] });
    const { view } = tabsOf([{ id: 1, path: REPO }, { id: 2, path: OTHER }], 1, (p) => p, {
      rev_ancestry: 'diverged', commit_note: null, repo_notes: [], rebase_todo: todo,
      rebase_start: (a: { path: string }) => { started.push(a.path); return new Promise((r) => { finish = r; }); },
    });
    const { container } = view;
    await rowsUp(container);
    const openPicker = async () => {
      const row = container.querySelectorAll<HTMLElement>('li.row')[2] as HTMLElement;
      await fireEvent.contextMenu(row);
      const item = await waitFor(() => {
        const found = [...document.querySelectorAll<HTMLButtonElement>('.menu button')].find((b) => /interactively/u.test(b.textContent ?? ''));
        if (!found || found.disabled) throw new Error('no interactive item');
        return found;
      });
      await fireEvent.click(item);
      return waitFor(() => {
        const d = document.querySelector<HTMLElement>('[aria-label="Rebase"]');
        if (!d || d.querySelectorAll('li').length === 0) throw new Error('no picker');
        return d;
      });
    };
    const mine = await openPicker();
    await fireEvent.click([...mine.querySelectorAll<HTMLButtonElement>('button.primary')][0] as HTMLButtonElement);
    await waitFor(() => expect(started).toEqual([REPO]));
    await fireEvent.keyDown(window, { key: 'Tab', ctrlKey: true });
    await waitFor(() => { if (opensOf(OTHER) < 1) throw new Error('other not open'); });
    await rowsUp(container);
    const theirs = await openPicker();
    const cancel = [...theirs.querySelectorAll<HTMLButtonElement>('button')].find((b) => b.textContent?.trim() === 'Cancel') as HTMLButtonElement;
    const cancelDisabled = cancel.disabled;
    const startDisabled = ([...theirs.querySelectorAll<HTMLButtonElement>('button.primary')][0] as HTMLButtonElement).disabled;
    await fireEvent.keyDown(window, { key: 'Escape' });
    await new Promise((r) => setTimeout(r, 50));
    const upAfterEscape = document.querySelector('[aria-label="Rebase"]') !== null;
    finish({ what: 'rebase onto x', conflicted: false, stopped: false, message: '' });
    await new Promise((r) => setTimeout(r, 200));
    expect(cancelDisabled).toBe(false);
    expect(startDisabled).toBe(false);
    expect(upAfterEscape).toBe(false);
  });
});

describe('a submodule deletion or add answered after its form went', () => {
  const SUBS = [
    { name: 'lib', path: 'lib', url: '/srv/lib.git', pinned: '0'.repeat(40), initialised: true },
    { name: 'vendor', path: 'vendor', url: '/srv/vendor.git', pinned: '1'.repeat(40), initialised: true },
  ];

  async function menuOn(container: HTMLElement, i: number, label: RegExp) {
    const rows = await waitFor(() => {
      const found = [...container.querySelectorAll('[data-section="submodules"] li .row')];
      if (found.length < 2) throw new Error('no submodules listed');
      return found;
    });
    await fireEvent.click((rows[i] as HTMLElement).querySelector('.dots') as HTMLElement);
    await fireEvent.click(await waitFor(() => {
      const found = [...document.querySelectorAll('.menu button')].find((e) => label.test(e.textContent ?? ''));
      if (!found) throw new Error(`no item ${label}`);
      return found as HTMLElement;
    }));
  }

  async function openAddForm(container: HTMLElement) {
    await fireEvent.click(container.querySelector('[title="Add a submodule, or initialise them"]') as HTMLElement);
    await fireEvent.click(await waitFor(() => {
      const found = [...document.querySelectorAll('.menu button')].find((e) => /Add a submodule/u.test(e.textContent ?? ''));
      if (!found) throw new Error('no add item');
      return found as HTMLElement;
    }));
    return waitFor(() => {
      const f = document.querySelector<HTMLElement>('[aria-label="Add a submodule"]');
      if (!f) throw new Error('no add form');
      return f;
    });
  }

  describe('the failure line the submodule panel and the add form share', () => {
    beforeEach(() => {
      invoke.mockReset();
      localStorage.clear();
    });

    it('a deletion refused once its panel was closed and the add form opened says nothing in the add form', async () => {
      let refuse: (e: unknown) => void = () => undefined;
      const { container } = twoTabs({
        repo_submodules: (a: { path: string }) => (a.path === REPO ? SUBS : []),
        submodule_revision: null,
        submodule_ssh: { key: null, fallback: { kind: 'appLevel' } },
        ssh_read_app: { useAgent: true, privateKey: '', publicKey: '', command: null, credentialHelper: '' },
        repo_action: (a: { path: string; action: { kind: string } }) => {
          if (a.action.kind === 'submoduleRemove') return new Promise((_, r) => { refuse = r; });
          return { what: a.action.kind, conflicted: false, stopped: false, message: '' };
        },
      });
      await rowsUp(container);
      await menuOn(container, 0, /Delete this submodule/u);
      const go = await waitFor(() => {
        const b = [...document.querySelectorAll<HTMLButtonElement>('[role="dialog"] button')].find((x) => x.textContent?.trim() === 'Delete it');
        if (!b) throw new Error('no question');
        return b;
      });
      await fireEvent.click(go);
      await waitFor(() => expect(sentActions().map((a) => a.kind)).toContain('submoduleRemove'));
      const close = document.querySelector<HTMLElement>('[aria-label="Edit submodule"] [aria-label="Close (Esc)"]');
      if (close) await fireEvent.click(close);
      await waitFor(() => {
        if (document.querySelector('[aria-label="Edit submodule"]')) throw new Error('panel still up');
      });
      const form = await openAddForm(container);
      const before = form.querySelector('.error')?.textContent ?? null;
      refuse({ code: 'git_failed', message: "fatal: could not remove submodule 'lib': it has a lock" });
      await new Promise((r) => setTimeout(r, 250));
      const after = document.querySelector('[aria-label="Add a submodule"]');
      const said = after?.querySelector('.error')?.textContent ?? null;
      expect(said).toBeNull();
    });

    it('an add refused once its form was closed and a submodule panel opened says nothing in that panel', async () => {
      let refuse: (e: unknown) => void = () => undefined;
      const { container } = twoTabs({
        repo_submodules: (a: { path: string }) => (a.path === REPO ? SUBS : []),
        submodule_revision: null,
        submodule_ssh: { key: null, fallback: { kind: 'appLevel' } },
        ssh_read_app: { useAgent: true, privateKey: '', publicKey: '', command: null, credentialHelper: '' },
        repo_action: (a: { path: string; action: { kind: string } }) => {
          if (a.action.kind === 'submoduleAdd') return new Promise((_, r) => { refuse = r; });
          return { what: a.action.kind, conflicted: false, stopped: false, message: '' };
        },
      });
      await rowsUp(container);
      const form = await openAddForm(container);
      const url = form.querySelector<HTMLInputElement>('input') as HTMLInputElement;
      await fireEvent.input(url, { target: { value: 'https://example.invalid/new.git' } });
      const add = [...form.querySelectorAll<HTMLButtonElement>('button')].find((b) => /Add submodule/u.test(b.textContent ?? '')) as HTMLButtonElement;
      await fireEvent.click(add);
      await waitFor(() => expect(sentActions().map((a) => a.kind)).toContain('submoduleAdd'));
      const close = document.querySelector<HTMLElement>('[aria-label="Add a submodule"] [aria-label="Close (Esc)"]');
      if (close) await fireEvent.click(close);
      await waitFor(() => {
        if (document.querySelector('[aria-label="Add a submodule"]')) throw new Error('form still up');
      });
      await menuOn(container, 1, /Edit this submodule/u);
      await waitFor(() => {
        const i = document.querySelector<HTMLInputElement>('[aria-label="Edit submodule"] input');
        if (!i || i.value !== '/srv/vendor.git') throw new Error('no vendor panel');
      });
      refuse({ code: 'git_failed', message: "fatal: 'new' already exists in the index" });
      await new Promise((r) => setTimeout(r, 250));
      const panel = document.querySelector('[aria-label="Edit submodule"]');
      const said = panel?.querySelector('.error')?.textContent ?? null;
      expect(said).toBeNull();
    });
  });

  describe('a panel put up by the menu\'s Delete while another deletion runs', () => {
    beforeEach(() => {
      invoke.mockReset();
      localStorage.clear();
    });

    for (const [which, outcome] of [['vendor', 'lands'], ['vendor', 'refused'], ['lib', 'lands'], ['lib', 'refused']] as const) {
      it(`lib's deletion ${outcome}: ${which}'s panel, put up by its menu's Delete and the question cancelled, keeps its typed URL and no word of lib`, async () => {
        let land: (v: unknown) => void = () => undefined;
        let refuse: (e: unknown) => void = () => undefined;
        const { container } = twoTabs({
          repo_submodules: (a: { path: string }) => (a.path === REPO ? SUBS : []),
          submodule_revision: null,
          submodule_ssh: { key: null, fallback: { kind: 'appLevel' } },
          ssh_read_app: { useAgent: true, privateKey: '', publicKey: '', command: null, credentialHelper: '' },
          repo_action: (a: { path: string; action: { kind: string; path?: string } }) => {
            if (a.action.kind === 'submoduleRemove' && a.action.path === 'lib') return new Promise((res, rej) => { land = res; refuse = rej; });
            return { what: a.action.kind, conflicted: false, stopped: false, message: '' };
          },
        });
        await rowsUp(container);
        await menuOn(container, 0, /Delete this submodule/u);
        const go = await waitFor(() => {
          const b = [...document.querySelectorAll<HTMLButtonElement>('[role="dialog"] button')].find((x) => x.textContent?.trim() === 'Delete it');
          if (!b) throw new Error('no question');
          return b;
        });
        await fireEvent.click(go);
        await waitFor(() => expect(sentActions().map((a) => a.kind)).toContain('submoduleRemove'));
        const close = document.querySelector<HTMLElement>('[aria-label="Edit submodule"] [aria-label="Close (Esc)"]');
        if (close) await fireEvent.click(close);
        await waitFor(() => {
          if (document.querySelector('[aria-label="Edit submodule"]')) throw new Error('panel still up');
        });
        // The menu's Delete this submodule, then thought better of it.
        await menuOn(container, which === 'vendor' ? 1 : 0, /Delete this submodule/u);
        const asked = `Delete the submodule ${which}?`;
        const q = await waitFor(() => {
          const d = [...document.querySelectorAll<HTMLElement>('[role="dialog"]')].find((x) => x.textContent?.includes(asked));
          if (!d) throw new Error(`no ${which} question`);
          return d;
        });
        await fireEvent.click(q.parentElement as HTMLElement);
        await waitFor(() => {
          if ([...document.querySelectorAll('[role="dialog"]')].some((x) => x.textContent?.includes(asked))) throw new Error('question still up');
        });
        const url = await waitFor(() => {
          const i = document.querySelector<HTMLInputElement>('[aria-label="Edit submodule"] input');
          if (!i || i.value !== `/srv/${which}.git`) throw new Error(`no ${which} panel`);
          return i;
        });
        await fireEvent.input(url, { target: { value: `https://example.invalid/${which}-moved.git` } });
        if (outcome === 'lands') land({ what: 'submoduleRemove', conflicted: false, stopped: false, message: '' });
        else refuse({ code: 'git_failed', message: "fatal: could not remove submodule 'lib': it has a lock" });
        await new Promise((r) => setTimeout(r, 250));
        const panel = document.querySelector('[aria-label="Edit submodule"]');
        const state = { outcome, panelUp: panel !== null, typed: panel?.querySelector<HTMLInputElement>('input')?.value ?? null, errorInPanel: panel?.querySelector('.error')?.textContent ?? null };
        expect({ panelUp: state.panelUp, typed: state.typed, errorInPanel: state.errorInPanel }).toEqual({ panelUp: true, typed: `https://example.invalid/${which}-moved.git`, errorInPanel: null });
      });
    }
  });
});

describe('a diverged pull answered after another branch was checked out', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  for (const seen of [true, false]) {
    it(`pulls into master alone, the checkout ${seen ? 'seen' : 'not yet seen'} by the window`, async () => {
    let head = 'master';
    const pulls: Array<Record<string, unknown>> = [];
    const { container } = await shell({
      open_repo: () => ({ path: REPO, gitDir: `${REPO}/.git`, gitVersion: '2.43.0', head: { kind: 'branch', name: head }, state: 'clean', commitGraph: true }),
      repo_refs: masterFollowsOrigin(),
      unpushed_merges: false,
      watch_repo: { complete: true, detail: null },
      unwatch_repo: null,
      repo_action: (args: { action: Record<string, unknown> }) => {
        pulls.push(args.action);
        if (args.action.mode === 'ffOnly') {
          throw new Error("git pull exited with 128: hint: Diverging branches can't be fast-forwarded, you need to either:\nhint:\nhint:  git merge --no-ff");
        }
        return { what: 'pull', conflicted: false, stopped: false, message: '' };
      },
    });
    await fireEvent.click(container.querySelector('[aria-label="Pull"]') as HTMLButtonElement);
    const dialog = await waitFor(() => {
      const d = [...container.querySelectorAll('[role="dialog"]')].find((x) => x.textContent?.includes('have both moved'));
      if (!d) throw new Error('no question yet');
      return d as HTMLElement;
    });
    // While the question is up, `git switch topic` in a terminal.
    head = 'topic';
    if (seen) {
      listeners.get('repo://changed')?.({ payload: { refs: true, index: false, worktree: false, ops: false, graph: false } });
      await waitFor(() => {
        if (invoke.mock.calls.filter(([c]) => c === 'open_repo').length < 2) throw new Error('not reread');
      });
      await new Promise((r) => setTimeout(r, 100));
    }
    await new Promise((r) => setTimeout(r, 600));
    const rebase = [...dialog.querySelectorAll<HTMLButtonElement>('button')].find((b) => b.textContent?.trim() === 'Pull, rebasing') as HTMLButtonElement;
    await fireEvent.click(rebase);
    await new Promise((r) => setTimeout(r, 200));
    const second = pulls[1];
    // Nothing pulled, or a pull naming master, which the engine refuses with topic out.
    expect(second === undefined || second.into === 'master').toBe(true);
    });
  }
});

describe('a commit landing after a switch to another tab', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  it("leaves the message typed in OTHER's box since", async () => {
    let land: (v: unknown) => void = () => undefined;
    const { container } = twoTabs({
      repo_status: { entries: [{ path: 'a.txt', staged: 'modified', worktree: null, conflict: null }], conflicted: [] },
      commit_staged: (a: { path: string }) => a.path === REPO ? new Promise((r) => { land = r; }) : null,
    });
    await rowsUp(container);
    await waitFor(() => { if (!container.querySelector('button.row.wip')) throw new Error('no wip'); });
    await fireEvent.click(container.querySelector('button.row.wip') as HTMLButtonElement);
    const summary = await waitFor(() => {
      const s = container.querySelector<HTMLInputElement>('input.summary');
      if (!s) throw new Error('no staging panel yet');
      return s;
    });
    summary.value = 'REPO: explain the long change';
    await fireEvent.input(summary);
    await fireEvent.click(container.querySelector('button.commit') as HTMLButtonElement);
    await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'commit_staged')).toBe(true));
    await fireEvent.click([...container.querySelectorAll('nav.bar .tab .pick')][1] as HTMLElement);
    await waitFor(() => { if (opensOf(OTHER) < 1) throw new Error('other not open'); });
    await rowsUp(container);
    await fireEvent.click(await waitFor(() => {
      const w = container.querySelector<HTMLButtonElement>('button.row.wip');
      if (!w) throw new Error('no wip in other');
      return w;
    }));
    const other = await waitFor(() => {
      const s = container.querySelector<HTMLInputElement>('input.summary');
      if (!s) throw new Error('no staging panel in other');
      return s;
    });
    other.value = 'OTHER: a message being written';
    await fireEvent.input(other);
    await new Promise((r) => setTimeout(r, 50));
    land(null);
    await new Promise((r) => setTimeout(r, 300));
    const now = container.querySelector<HTMLInputElement>('input.summary')?.value;
    expect(now).toBe('OTHER: a message being written');
  });
});

describe('a clone begun under one profile, ending under another', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  it('opens the clone in no tab of the profile taken up meanwhile', async () => {
    const BLANK_P = {
      user: { name: null, email: null },
      ssh: { signsIn: { kind: 'inherit' }, publicKey: null, credentialHelper: null },
      signing: { format: null, program: null, key: null, signCommits: null, signTags: null },
    };
    let profile = 'work';
    const reg = () => ({ current: profile, profiles: [
      { id: 'work', name: 'Work', colour: 'lane1', settings: BLANK_P },
      { id: 'personal', name: 'Personal', colour: 'lane3', settings: BLANK_P },
    ] });
    const sessions: Record<string, { tabs: Array<{ id: number; path: string; group: null; submodule: null }>; active: number | null }> = {
      work: { tabs: [], active: null },
      personal: { tabs: [{ id: 5, path: OTHER, group: null, submodule: null }], active: 5 },
    };
    const current = () => sessions[profile] ?? { tabs: [], active: null };
    const sess = () => ({ tabs: current().tabs.map((t) => ({ ...t })), active: current().active, groups: [] });
    let release: (v: unknown) => void = () => undefined;
    const opensIn: string[] = [];
    const table = answers({
      initial_repo: '.',
      profile_list: () => reg(),
      profile_switch: (a: { id: string }) => {
        profile = a.id;
        return { registry: reg(), session: sess(), recents: [] };
      },
      session_get: () => sess(),
      tab_open: (a: { path: string }) => {
        opensIn.push(`${a.path} in ${profile}`);
        const s = current();
        s.tabs = [...s.tabs, { id: 9, path: a.path, group: null, submodule: null }];
        s.active = 9;
        return sess();
      },
      tab_activate: () => sess(),
      start_page: { recent: [], cloneDefault: '/home/me' },
      recent_repos: [],
      lfs_available: false,
      ssh_keys: [],
      ssh_read_app: { useAgent: true, privateKey: '', publicKey: '', command: null, credentialHelper: '' },
      requests_open: [],
      repo_clone: () => new Promise((r) => { release = r; }),
      open_repo: (a: { path: string }) => ({ path: a.path, gitDir: `${a.path}/.git`, gitVersion: '2.43.0', head: { kind: 'branch', name: 'master' }, state: 'clean', commitGraph: true }),
    });
    invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
      if (!(cmd in table)) throw new Error(`unstubbed command ${cmd}`);
      const answer = table[cmd];
      if (answer instanceof Error) throw answer;
      return typeof answer === 'function' ? (answer as (x: unknown) => unknown)(args) : answer;
    });
    vi.mocked(openDialog).mockResolvedValue('/home/me/src' as never);
    const view = render(App);
    const cloneTab = await waitFor(() => view.getByText('Clone'));
    await fireEvent.click(cloneTab);
    await fireEvent.input(view.getByPlaceholderText('https://host/team/thing.git'), { target: { value: 'https://host.example.invalid/team/thing.git' } });
    await fireEvent.click(view.getByText('Choose…'));
    await waitFor(() => { if (!view.container.textContent?.includes('/home/me/src/thing')) throw new Error('no parent yet'); });
    await fireEvent.click(view.getByText('Clone', { selector: '.primary' }));
    await waitFor(() => expect(invoke.mock.calls.some(([c]) => c === 'repo_clone')).toBe(true));
    // While the clone runs, Personal is taken up from the chip.
    await fireEvent.click(view.container.querySelector('.strip .chip') as HTMLElement);
    const personal = await waitFor(() => {
      const found = [...document.querySelectorAll('.menu button.row')].find((b) => b.textContent?.includes('Personal'));
      if (!found) throw new Error('no personal item');
      return found as HTMLElement;
    });
    await fireEvent.click(personal);
    await waitFor(() => { if (profile !== 'personal') throw new Error('not switched'); });
    await rowsUp(view.container);
    release({ at: '/home/me/src/thing', notes: [] });
    await new Promise((r) => setTimeout(r, 300));
    expect(opensIn).toEqual([]);
    expect(document.body.textContent).toContain('/home/me/src/thing was cloned under Work');
  });
});

describe('a repository made under one profile, ending under another', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  it('opens it in no tab of the profile taken up meanwhile', async () => {
    const BLANK_P = {
      user: { name: null, email: null },
      ssh: { signsIn: { kind: 'inherit' }, publicKey: null, credentialHelper: null },
      signing: { format: null, program: null, key: null, signCommits: null, signTags: null },
    };
    let profile = 'work';
    const reg = () => ({ current: profile, profiles: [
      { id: 'work', name: 'Work', colour: 'lane1', settings: BLANK_P },
      { id: 'personal', name: 'Personal', colour: 'lane3', settings: BLANK_P },
    ] });
    const sessions: Record<string, { tabs: Array<{ id: number; path: string; group: null; submodule: null }>; active: number | null }> = {
      work: { tabs: [], active: null },
      personal: { tabs: [{ id: 5, path: OTHER, group: null, submodule: null }], active: 5 },
    };
    const current = () => sessions[profile] ?? { tabs: [], active: null };
    const sess = () => ({ tabs: current().tabs.map((t) => ({ ...t })), active: current().active, groups: [] });
    let release: () => void = () => undefined;
    const opensIn: string[] = [];
    const table = answers({
      initial_repo: '.',
      profile_list: () => reg(),
      profile_switch: (a: { id: string }) => {
        profile = a.id;
        return { registry: reg(), session: sess(), recents: [] };
      },
      session_get: () => sess(),
      tab_open: (a: { path: string }) => {
        opensIn.push(`${a.path} in ${profile}`);
        const s = current();
        s.tabs = [...s.tabs, { id: 9, path: a.path, group: null, submodule: null }];
        s.active = 9;
        return sess();
      },
      tab_activate: () => sess(),
      start_page: { recent: [], cloneDefault: '/home/me' },
      recent_repos: [],
      lfs_available: false,
      ssh_keys: [],
      ssh_read_app: { useAgent: true, privateKey: '', publicKey: '', command: null, credentialHelper: '' },
      requests_open: [],
      // The engine stamps the profile current as the init starts.
      repo_init: (a: { path: string }) => new Promise((r) => { release = () => r(a.path); }),
      open_repo: (a: { path: string }) => ({ path: a.path, gitDir: `${a.path}/.git`, gitVersion: '2.43.0', head: { kind: 'branch', name: 'master' }, state: 'clean', commitGraph: true }),
    });
    invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
      if (!(cmd in table)) throw new Error(`unstubbed command ${cmd}`);
      const answer = table[cmd];
      if (answer instanceof Error) throw answer;
      return typeof answer === 'function' ? (answer as (x: unknown) => unknown)(args) : answer;
    });
    vi.mocked(openDialog).mockResolvedValue('/home/me/src' as never);
    const view = render(App);
    await fireEvent.click(await waitFor(() => view.getByText('Create')));
    await fireEvent.input(view.getByPlaceholderText("the repository's name"), { target: { value: 'fresh' } });
    const chooses = view.getAllByText('Choose…');
    await fireEvent.click(chooses[chooses.length - 1] as HTMLElement);
    await waitFor(() => { if (!view.container.innerHTML.includes('/home/me/src')) throw new Error('no parent yet'); });
    await fireEvent.click(view.getByText('Create', { selector: '.primary' }));
    await waitFor(() => expect(invoke.mock.calls.some(([c]) => c === 'repo_init')).toBe(true));
    await switchProfile(view.container, 'Personal');
    await waitFor(() => { if (profile !== 'personal') throw new Error('not switched'); });
    await rowsUp(view.container);
    release();
    await new Promise((r) => setTimeout(r, 300));

    expect(opensIn).toEqual([]);
    expect(document.body.textContent).toContain('/home/me/src/fresh was created under Work');
  });
});

describe('a step after a checkout, its repository put away during the checkout', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });
  const transfer = { setData: () => undefined, getData: () => '', dropEffect: 'move', effectAllowed: 'all' };
  const pill = (container: HTMLElement, name: string) =>
    waitFor(() => {
      const found = [...container.querySelectorAll('button.pill')].find((b) => b.getAttribute('title')?.endsWith(`\n${name}`));
      if (!found) throw new Error(`no ${name} pill`);
      return found as HTMLElement;
    });
  const heldCheckout = () => {
    let release: () => void = () => undefined;
    const repo_action = (args: { action: { kind: string } }) => {
      if (args.action.kind === 'checkout') return new Promise((r) => { release = () => r({ what: 'checkout', conflicted: false, stopped: false, message: '' }); });
      return { what: args.action.kind, conflicted: false, stopped: false, message: '' };
    };
    return { release: () => release(), repo_action };
  };
  const answer = async (container: HTMLElement, title: string, button: string) => {
    const dialog = await waitFor(() => {
      const d = [...container.querySelectorAll('[role="dialog"]')].find((x) => x.textContent?.includes(title));
      if (!d) throw new Error(`no ${title}`);
      return d as HTMLElement;
    });
    await fireEvent.click([...dialog.querySelectorAll('button')].find((b) => b.textContent?.trim() === button) as HTMLButtonElement);
  };
  const putAwayThenLand = async (container: HTMLElement, release: () => void) => {
    await waitFor(() => expect(sentActions().some((a) => a.kind === 'checkout')).toBe(true));
    await closeActive('repo');
    await waitFor(() => { if (opensOf(OTHER) < 1) throw new Error('other not up'); });
    await rowsUp(container);
    release();
    await new Promise((r) => setTimeout(r, 300));
  };

  for (const choice of ['Merge', 'Rebase'] as const) {
    it(`does not ${choice.toLowerCase()} a branch dropped onto another`, async () => {
      const held = heldCheckout();
      const { container } = twoTabs({
        repo_refs: (a: { path: string }) =>
          a.path === REPO
            ? [bref('refs/heads/master', 'master', { kind: 'local_branch' }, 0), bref('refs/heads/feature', 'feature', { kind: 'local_branch' }, 1), bref('refs/heads/dev', 'dev', { kind: 'local_branch' }, 2)]
            : [],
        repo_action: held.repo_action,
      });
      await rowsUp(container);
      await fireEvent.dragStart(await pill(container, 'refs/heads/feature'), { dataTransfer: transfer });
      const target = await pill(container, 'refs/heads/dev');
      await fireEvent.dragOver(target, { dataTransfer: transfer });
      await fireEvent.drop(target, { dataTransfer: transfer });
      await answer(container, 'Bring feature into dev?', choice);
      await putAwayThenLand(container, held.release);

      expect(sentActions().map((a) => a.kind)).toEqual(['checkout']);
    });
  }

  // Another tab in front puts nothing away: the merge was asked of its own repository.
  it('merges a branch dropped onto another once another tab is chosen', async () => {
    const held = heldCheckout();
    const { container } = twoTabs({
      repo_refs: (a: { path: string }) =>
        a.path === REPO
          ? [bref('refs/heads/master', 'master', { kind: 'local_branch' }, 0), bref('refs/heads/feature', 'feature', { kind: 'local_branch' }, 1), bref('refs/heads/dev', 'dev', { kind: 'local_branch' }, 2)]
          : [],
      repo_action: held.repo_action,
    });
    await rowsUp(container);
    await fireEvent.dragStart(await pill(container, 'refs/heads/feature'), { dataTransfer: transfer });
    const target = await pill(container, 'refs/heads/dev');
    await fireEvent.dragOver(target, { dataTransfer: transfer });
    await fireEvent.drop(target, { dataTransfer: transfer });
    await answer(container, 'Bring feature into dev?', 'Merge');
    await waitFor(() => expect(sentActions().some((a) => a.kind === 'checkout')).toBe(true));
    await fireEvent.click([...container.querySelectorAll('nav.bar .tab .pick')][1] as HTMLElement);
    await waitFor(() => { if (opensOf(OTHER) < 1) throw new Error('other not up'); });
    held.release();

    await waitFor(() => expect(sentActions().map((a) => a.kind)).toEqual(['checkout', 'merge']));
    const merge = invoke.mock.calls.find(([c, a]) => c === 'repo_action' && (a as { action: { kind: string } }).action.kind === 'merge');
    expect((merge?.[1] as { path: string }).path).toBe(REPO);
  });

  it('does not pull a branch its remote one was dropped onto', async () => {
    const held = heldCheckout();
    const { container } = twoTabs({
      repo_refs: (a: { path: string }) =>
        a.path === REPO
          ? [bref('refs/heads/master', 'master', { kind: 'local_branch' }, 0), bref('refs/heads/feature', 'feature', { kind: 'local_branch' }, 2, 'origin/feature'), bref('refs/remotes/origin/feature', 'origin/feature', { kind: 'remote_branch', remote: 'origin' }, 1)]
          : [],
      repo_action: held.repo_action,
    });
    await rowsUp(container);
    await fireEvent.dragStart(await pill(container, 'refs/remotes/origin/feature'), { dataTransfer: transfer });
    const target = await pill(container, 'refs/heads/feature');
    await fireEvent.dragOver(target, { dataTransfer: transfer });
    await fireEvent.drop(target, { dataTransfer: transfer });
    await putAwayThenLand(container, held.release);

    expect(sentActions().map((a) => a.kind)).toEqual(['checkout']);
  });

  it('does not reset a branch to its remote one', async () => {
    const held = heldCheckout();
    const { container } = twoTabs({ repo_action: held.repo_action });
    await rowsUp(container);
    await fireEvent.dblClick(await pill(container, 'refs/remotes/origin/master'));
    await answer(container, 'master is already here', 'Reset master to origin/master');
    await putAwayThenLand(container, held.release);

    expect(sentActions().map((a) => a.kind)).toEqual(['checkout']);
  });
});

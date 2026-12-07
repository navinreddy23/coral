// @vitest-environment happy-dom
import { cleanup, render, waitFor } from '@testing-library/svelte';
import { fireEvent } from '@testing-library/dom';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushSync } from 'svelte';

/**
 * The shell driven through a real encoded frame.
 *
 * The graph rows are decoded by the same reader the window uses, from the same golden fixture
 * the Rust encoder is checked against, so a row's date and hash come out of the typed arrays
 * exactly as they do in the app. That is the part worth testing here: the rows are indexed
 * into a frame that is a window into the graph, and getting that wrong shows another commit's
 * details under the right summary.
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

describe('the shell', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  it('renders a row per visible commit', async () => {
    // The count follows the viewport, which a DOM without layout reports as zero; what has to
    // hold is that rows appear at all and each is a real commit.
    const { container } = await shell();
    const rows = container.querySelectorAll('li.row');
    expect(rows.length).toBeGreaterThan(0);
    expect(rows.length).toBeLessThanOrEqual(frame.rowCount);
  });

  it('shows each row the hash of its own commit', async () => {
    // Rows are absolute and the frame is a window into them, so an off-by-one here puts one
    // commit's date and hash under another's summary.
    const { container } = await shell();
    const shown = [...container.querySelectorAll('li.row .sha')].map((e) => e.textContent);
    const expected = shown.map((_, row) => oidOf(frame, row).slice(0, 8));
    expect(shown).toEqual(expected);
    expect(new Set(shown).size).toBe(shown.length);
  });

  it('tints the message alone when a row is selected, not the whole row', async () => {
    // A full-width tint paints over the lanes and the ref pills, which are the two things you
    // are looking at when you pick a commit.
    const { container } = await shell();
    const row = container.querySelectorAll('li.row')[2] as HTMLElement;
    await fireEvent.click(row.querySelector('button.hit') as HTMLButtonElement);
    await waitFor(() => {
      if (!row.classList.contains('selected')) throw new Error('not selected yet');
    });
    // Svelte scopes every selector, so the rules are matched by shape rather than by text.
    // What matters is the paint: a rule may style the text of a selected row freely, but
    // anything that fills a background has to reach the message cell to do it, or the tint
    // covers the lanes and the ref pills too.
    const rules = [...document.styleSheets]
      .flatMap((sheet) => [...(sheet.cssRules ?? [])])
      .map((rule) => rule.cssText)
      .filter((text) => text.includes('row.selected'));
    expect(rules.length).toBeGreaterThan(0);

    const painting = rules.filter((rule) => /background(-color)?:/u.test(rule));
    expect(painting.length, 'something must paint the selection').toBeGreaterThan(0);
    // The strip counts as reaching it: it is a child of the message cell, drawn in the gap
    // between the node and the text, so it is inside the same column and covers neither the
    // lanes nor the pills.
    for (const rule of painting) {
      expect(rule, rule).toMatch(/cell\.message|lane-strip/u);
    }
  });

  it('carries the lane colour from the node across the message, deeper on the selected row', async () => {
    // A band that stopped at a white message cell read as cut off; the reference client runs
    // it across the text, and tells the selected row apart by strength instead.
    const { container } = await shell();
    const row = container.querySelectorAll('li.row')[1] as HTMLElement;
    const cell = row.querySelector('.cell.message') as HTMLElement;
    expect(cell.querySelector('.lane-strip'), 'every commit row carries a lane strip').not.toBeNull();
    expect(cell.style.getPropertyValue('--row-tint')).toMatch(/lane-\d+-soft/u);

    const rules = [...document.styleSheets]
      .flatMap((sheet) => [...(sheet.cssRules ?? [])])
      .map((rule) => rule.cssText);
    const wears = (selector: RegExp, colour: RegExp) =>
      rules.some((text) => selector.test(text) && colour.test(text));
    expect(wears(/\.row[^{]*\.cell\.message[^{]*\{/u, /--row-tint/u), 'the message cell').toBe(true);
    expect(wears(/\.lane-strip[^{]*\{/u, /--row-tint/u), 'the strip').toBe(true);
    // Selected: the row's own lane colour, stronger, on both.
    expect(wears(/\.row\.selected[^{]*\.cell\.message/u, /--row-strong/u)).toBe(true);
    expect(wears(/\.row\.selected[^{]*\.lane-strip/u, /--row-strong/u)).toBe(true);
    expect(cell.style.getPropertyValue('--row-strong')).toMatch(/lane-\d+-strong/u);
  });

  it('commits from the keyboard, and keeps the message when the panel is not showing', async () => {
    // The message lives in the window, not the panel: selecting a commit unmounts the panel,
    // and a half-written message used to go with it.
    const { container } = await shell({
      repo_status: {
        entries: [{ path: 'a.txt', staged: 'modified', worktree: null, conflict: null }],
        conflicted: [],
      },
      commit_staged: { entries: [], conflicted: [] },
    });

    // The panel opens with the working copy, which is a row of its own at the top of the list.
    await waitFor(() => {
      if (!container.querySelector('button.row.wip')) throw new Error('no working copy row yet');
    });
    await fireEvent.click(container.querySelector('button.row.wip') as HTMLButtonElement);
    await waitFor(() => {
      if (!container.querySelector('input.summary')) throw new Error('no staging panel yet');
    });
    const summary = container.querySelector('input.summary') as HTMLInputElement;
    summary.value = 'a message typed by hand';
    await fireEvent.input(summary);

    invoke.mockClear();
    // On the field, because that is where the key is pressed: the binding is scoped to the
    // message box rather than the whole window, so Enter elsewhere means Enter.
    await fireEvent.keyDown(summary, { key: 'Enter', ctrlKey: true });
    await waitFor(() => {
      const committed = invoke.mock.calls.find((c) => c[0] === 'commit_staged');
      if (!committed) throw new Error('no commit yet');
      expect((committed[1] as { message?: string }).message).toBe('a message typed by hand');
    });
  });

  describe('a key a dialog took on its way out', () => {
    // A real key press runs the microtasks, and with them Svelte's update, between one listener
    // and the next: the dialog that took the key was gone from the stack by the time the
    // window's own listener asked what was on top, and it read the key as its own. A listener
    // on the document runs between the field's and the window's, which is where that is.
    const flush = () => flushSync();
    beforeEach(() => document.addEventListener('keydown', flush));
    afterEach(() => document.removeEventListener('keydown', flush));

    async function stagedWithAMessage() {
      const view = await shell({
        repo_status: {
          entries: [
            { path: 'a.txt', staged: 'modified', worktree: null, conflict: null },
            { path: 'b.txt', staged: null, worktree: 'modified', conflict: null },
          ],
          conflicted: [],
        },
        commit_staged: { entries: [], conflicted: [] },
        stage_paths: { entries: [], conflicted: [] },
      });
      await waitFor(() => {
        if (!view.container.querySelector('button.row.wip')) throw new Error('no working copy row yet');
      });
      await fireEvent.click(view.container.querySelector('button.row.wip') as HTMLButtonElement);
      const summary = await waitFor(() => {
        const found = view.container.querySelector<HTMLInputElement>('input.summary');
        if (!found) throw new Error('no staging panel yet');
        return found;
      });
      summary.value = 'half a thought';
      await fireEvent.input(summary);
      return view;
    }

    async function palette(query: string) {
      await fireEvent.keyDown(window, { key: 'p', ctrlKey: true });
      const field = await waitFor(() => {
        const found = document.querySelector<HTMLInputElement>('[aria-label="Command palette"] input');
        if (!found) throw new Error('no palette');
        return found;
      });
      field.value = query;
      await fireEvent.input(field);
      return field;
    }

    const wrote = () => invoke.mock.calls.map(([cmd]) => cmd).filter((cmd) => /commit|stage/u.test(cmd));

    it('commits nothing when Ctrl+Enter runs a command from the palette', async () => {
      await stagedWithAMessage();
      const field = await palette('theme');
      invoke.mockClear();

      await fireEvent.keyDown(field, { key: 'Enter', ctrlKey: true });

      await new Promise((r) => setTimeout(r, 50));
      expect(document.querySelector('[aria-label="Command palette"]')).toBeNull();
      expect(wrote()).toEqual([]);
    });

    it('stages nothing when Ctrl+Shift+Enter runs a command from the palette', async () => {
      await stagedWithAMessage();
      const field = await palette('theme');
      invoke.mockClear();

      await fireEvent.keyDown(field, { key: 'Enter', ctrlKey: true, shiftKey: true });

      await new Promise((r) => setTimeout(r, 50));
      expect(wrote()).toEqual([]);
    });

    it('commits nothing when Ctrl+Enter picks a tab from the tab search', async () => {
      const { container } = await stagedWithAMessage();
      await fireEvent.click(container.querySelector('button.find') as HTMLButtonElement);
      const field = await waitFor(() => {
        const found = container.querySelector<HTMLInputElement>('.finder input');
        if (!found) throw new Error('no tab search');
        return found;
      });
      invoke.mockClear();

      await fireEvent.keyDown(field, { key: 'Enter', ctrlKey: true });

      await new Promise((r) => setTimeout(r, 50));
      expect(container.querySelector('.finder')).toBeNull();
      expect(wrote()).toEqual([]);
    });

    it('still commits on Ctrl+Enter in the co-author field, with the co-author added', async () => {
      const { container } = await stagedWithAMessage();
      const who = container.querySelector<HTMLInputElement>('input[list="coral-people"]') as HTMLInputElement;
      who.value = 'Bob <bob@example.invalid>';
      await fireEvent.input(who);
      invoke.mockClear();

      await fireEvent.keyDown(who, { key: 'Enter', ctrlKey: true });

      await waitFor(() => {
        const committed = invoke.mock.calls.find(([cmd]) => cmd === 'commit_staged');
        if (!committed) throw new Error('no commit yet');
        expect(JSON.stringify(committed[1])).toContain('Bob <bob@example.invalid>');
      });
    });

    it('commits nothing on Ctrl+Enter typed in a field that is not the message', async () => {
      // Every field read keys as the commit box does: Ctrl+Enter in the code search's paths
      // committed the half-written message.
      const { container } = await stagedWithAMessage();
      await fireEvent.keyDown(document.body, { key: 'F', ctrlKey: true, shiftKey: true });
      const paths = await waitFor(() => {
        const found = container.querySelector<HTMLInputElement>('input[aria-label="Where to search"]');
        if (!found) throw new Error('no code search');
        return found;
      });
      paths.focus();
      invoke.mockClear();

      await fireEvent.keyDown(paths, { key: 'Enter', ctrlKey: true });
      await fireEvent.keyDown(paths, { key: 'Enter', ctrlKey: true, shiftKey: true });

      await new Promise((r) => setTimeout(r, 50));
      expect(wrote()).toEqual([]);
    });

    it('stages nothing on Ctrl+Shift+S or U typed in a field that is not the message', async () => {
      const { container } = await stagedWithAMessage();
      const filter = container.querySelector<HTMLInputElement>(
        'input[placeholder="Filter branches, tags and stashes"]',
      ) as HTMLInputElement;
      filter.focus();
      invoke.mockClear();

      await fireEvent.keyDown(filter, { key: 'S', code: 'KeyS', ctrlKey: true, shiftKey: true });
      await fireEvent.keyDown(filter, { key: 'U', code: 'KeyU', ctrlKey: true, shiftKey: true });

      await new Promise((r) => setTimeout(r, 50));
      expect(wrote()).toEqual([]);
    });

    it('still stages every file on Ctrl+Shift+S typed in the message', async () => {
      const { container } = await stagedWithAMessage();
      const summary = container.querySelector('input.summary') as HTMLInputElement;
      invoke.mockClear();

      await fireEvent.keyDown(summary, { key: 'S', code: 'KeyS', ctrlKey: true, shiftKey: true });

      await waitFor(() => expect(wrote()).toEqual(['stage_paths']));
    });

    const findBar = (container: HTMLElement) => container.querySelector('.find input');

    async function findOpen(container: HTMLElement) {
      await fireEvent.keyDown(window, { key: 'f', ctrlKey: true });
      return waitFor(() => {
        const found = findBar(container);
        if (!found) throw new Error('no find bar');
        return found as HTMLInputElement;
      });
    }

    it('leaves the find bar open when Escape closes the palette over it', async () => {
      const { container } = await shell();
      (await findOpen(container)).focus();
      const field = await palette('');

      await fireEvent.keyDown(field, { key: 'Escape' });

      await new Promise((r) => setTimeout(r, 20));
      expect(document.querySelector('[aria-label="Command palette"]')).toBeNull();
      expect(findBar(container), 'the find bar beneath the palette').not.toBeNull();
    });

    it('leaves the find bar open when Escape closes the code search over it', async () => {
      const { container } = await shell();
      await findOpen(container);
      await fireEvent.keyDown(window, { key: 'F', ctrlKey: true, shiftKey: true });
      const pattern = await waitFor(() => {
        const found = container.querySelector<HTMLInputElement>('input[aria-label="What to search for"]');
        if (!found) throw new Error('no code search');
        return found;
      });
      pattern.focus();

      await fireEvent.keyDown(pattern, { key: 'Escape' });

      await new Promise((r) => setTimeout(r, 20));
      expect(container.querySelector('input[aria-label="What to search for"]')).toBeNull();
      expect(findBar(container), 'the find bar open before the code search').not.toBeNull();
    });
  });

  it('makes the graph labels draggable, except the ones nothing can be done with', async () => {
    const { container } = await shell({
      repo_refs: [
        {
          name: 'refs/heads/spike',
          short: 'spike',
          kind: { kind: 'local_branch' },
          target: frameOids[1],
          peeled: null,
          upstream: null,
          ahead: 0,
          behind: 0,
          row: 1,
        },
        {
          name: 'refs/tags/v1',
          short: 'v1',
          kind: { kind: 'tag', annotated: false },
          target: frameOids[2],
          peeled: null,
          upstream: null,
          ahead: 0,
          behind: 0,
          row: 2,
        },
      ],
    });

    await waitFor(() => {
      const names = [...container.querySelectorAll('.pill-text')].map((n) => n.textContent);
      if (!names.includes('spike')) throw new Error('no pills yet');
    });
    const pills = [...container.querySelectorAll('button.pill')] as HTMLElement[];
    const branch = pills.find((p) => p.textContent?.includes('spike'));
    const tag = pills.find((p) => p.textContent?.includes('v1'));

    // A branch can be dropped onto another to merge, rebase or push. A tag cannot: there is
    // nothing the gesture would mean.
    expect(branch?.getAttribute('draggable')).toBe('true');
    expect(tag?.getAttribute('draggable')).toBe('false');
  });

  it('fetches from the keyboard', async () => {
    await shell({ repo_action: { what: 'fetch', message: '', conflicted: false } });
    invoke.mockClear();
    await fireEvent.keyDown(window, { key: 'l', ctrlKey: true });
    await waitFor(() => {
      const fetched = invoke.mock.calls.find(
        (c) =>
          c[0] === 'repo_action' &&
          (c[1] as { action?: { kind?: string } })?.action?.kind === 'fetch',
      );
      if (!fetched) throw new Error('no fetch yet');
    });
  });

  it('reads the LFS locks again after a fetch', async () => {
    // Locks live on the server, and somebody else taking one was seen only on reopening the
    // repository. A fetch is the moment the window asks the server what is new.
    await shell({ repo_action: { what: 'fetch', message: '', conflicted: false } });
    invoke.mockClear();
    await fireEvent.keyDown(window, { key: 'l', ctrlKey: true });
    await waitFor(() => {
      if (!invoke.mock.calls.some((c) => c[0] === 'lfs_locks')) throw new Error('not read again');
    });
  });

  it('does not read them again after a fetch that failed', async () => {
    await shell({ repo_action: new Error('Could not resolve host') });
    invoke.mockClear();
    await fireEvent.keyDown(window, { key: 'l', ctrlKey: true });
    await waitFor(() => {
      if (!invoke.mock.calls.some((c) => c[0] === 'repo_action')) throw new Error('no fetch yet');
    });
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(invoke.mock.calls.some((c) => c[0] === 'lfs_locks')).toBe(false);
  });

  async function preferencesOpen(container: HTMLElement) {
    await fireEvent.keyDown(window, { key: ',', ctrlKey: true });
    await waitFor(() => {
      if (container.querySelector('.prefs') === null) throw new Error('not open');
    });
  }

  it('opens no shortcuts sheet beneath Preferences', async () => {
    // Drawn beneath the sheet, it took the keys from where nobody could see them.
    const { container } = await shell();
    await preferencesOpen(container);

    const left = await fireEvent.keyDown(document.activeElement ?? window, { key: '/', ctrlKey: true });
    await new Promise((r) => setTimeout(r, 30));

    // Taken all the same: left to the web view, Ctrl+/ selected every word on the page.
    expect(left, 'left to the web view').toBe(false);
    expect(document.querySelectorAll('[role="dialog"]')).toHaveLength(1);
    expect(document.querySelector('.prefs')?.contains(document.activeElement)).toBe(true);
  });

  it('closes the shortcuts sheet on the key that opened it', async () => {
    await shell();
    await fireEvent.keyDown(window, { key: '/', ctrlKey: true });
    const sheet = await waitFor(() => {
      const found = document.querySelector<HTMLElement>('[aria-label="Keyboard shortcuts"]');
      if (!found) throw new Error('no sheet');
      return found;
    });

    await fireEvent.keyDown(document.activeElement ?? sheet, { key: '/', ctrlKey: true });

    await waitFor(() => {
      if (document.querySelector('[aria-label="Keyboard shortcuts"]')) throw new Error('still up');
    });
  });

  it('closes only the palette on Escape over Preferences', async () => {
    const { container } = await shell();
    await preferencesOpen(container);
    await fireEvent.keyDown(document.activeElement ?? window, { key: 'p', ctrlKey: true });
    const palette = await waitFor(() => {
      const found = container.querySelector('input[aria-label="Command palette"]');
      if (!found) throw new Error('no palette');
      return found as HTMLElement;
    });

    await fireEvent.keyDown(palette, { key: 'Escape' });

    await waitFor(() => {
      if (container.querySelector('input[aria-label="Command palette"]')) throw new Error('still open');
    });
    await new Promise((r) => setTimeout(r, 30));
    expect(container.querySelector('.prefs'), 'Preferences stays').not.toBeNull();
  });

  it('opens the clean-up sheet chosen from the palette over Preferences', async () => {
    // Kept from a question that came while the branches were read, it was kept from any dialog,
    // so the palette offered Clean up over Preferences, read the branches and showed nothing.
    const { container } = await shell({ branches_merged: ['old-one'] });
    await preferencesOpen(container);
    await fireEvent.keyDown(document.activeElement ?? window, { key: 'p', ctrlKey: true });
    const box = await waitFor(() => {
      const found = container.querySelector<HTMLInputElement>('input[aria-label="Command palette"]');
      if (!found) throw new Error('no palette');
      return found;
    });
    await fireEvent.input(box, { target: { value: 'clean up branches' } });
    await fireEvent.keyDown(box, { key: 'Enter' });

    await waitFor(() => expect(container.querySelector('[aria-labelledby="cleanup-title"]')).not.toBeNull());
  });

  it('opens Preferences on Ctrl+comma, as every desktop application does', async () => {
    const { container } = await shell();
    expect(container.querySelector('.prefs')).toBeNull();
    await fireEvent.keyDown(window, { key: ',', ctrlKey: true });
    await waitFor(() => {
      if (container.querySelector('.prefs') === null) throw new Error('not open');
    });
  });

  it('opens the palette over Preferences, and closes it on the same key', async () => {
    // A sheet beneath the palette's layer: what the key opens shows above it.
    const { container } = await shell();
    await fireEvent.keyDown(window, { key: ',', ctrlKey: true });
    await waitFor(() => {
      if (container.querySelector('.prefs') === null) throw new Error('not open');
    });

    await fireEvent.keyDown(document.activeElement ?? window, { key: 'p', ctrlKey: true });
    const palette = await waitFor(() => {
      const found = container.querySelector('input[aria-label="Command palette"]');
      if (!found) throw new Error('no palette');
      return found as HTMLElement;
    });
    await fireEvent.keyDown(palette, { key: 'p', ctrlKey: true });

    await waitFor(() => {
      if (container.querySelector('input[aria-label="Command palette"]')) throw new Error('still open');
    });
    expect(container.querySelector('.prefs')).not.toBeNull();
  });

  it('walks the repository again in the order chosen in Preferences', async () => {
    // Every row moves with the order, so the walk held in the old one cannot be shown.
    const { container } = await shell();
    await fireEvent.keyDown(window, { key: ',', ctrlKey: true });
    await waitFor(() => {
      if (container.querySelector('.prefs') === null) throw new Error('not open');
    });
    const appearance = [...container.querySelectorAll('.prefs button.pane')].find(
      (b) => b.textContent?.trim() === 'Appearance',
    );
    expect(appearance).toBeDefined();
    if (appearance) await fireEvent.click(appearance);
    invoke.mockClear();

    const choice = [...container.querySelectorAll('.prefs .choice')].find((b) =>
      b.textContent?.includes('Branch by branch'),
    );
    expect(choice).toBeDefined();
    if (choice) await fireEvent.click(choice);
    await waitFor(() => {
      if (!invoke.mock.calls.some((c) => c[0] === 'graph_rewalk')) throw new Error('no rewalk yet');
    });
    const called = invoke.mock.calls.map(([cmd, args]) =>
      cmd === 'set_graph_order' ? `order ${String((args as { order: string }).order)}` : String(cmd),
    );
    expect(called).toContain('order topological');
    expect(called.indexOf('order topological')).toBeLessThan(called.indexOf('graph_rewalk'));
  });

  it('hides and restores the toolbar from the keyboard', async () => {
    const { container } = await shell();
    const toolbar = () => container.querySelector('.toolbar');
    expect(toolbar(), 'the toolbar starts visible').not.toBeNull();

    await fireEvent.keyDown(window, { key: 'u', ctrlKey: true });
    await waitFor(() => {
      if (toolbar() !== null) throw new Error('still there');
    });
    await fireEvent.keyDown(window, { key: 'u', ctrlKey: true });
    await waitFor(() => {
      if (toolbar() === null) throw new Error('did not come back');
    });
  });

  it('zooms the window in steps from the keyboard and back to actual size', async () => {
    await shell();
    const zooms = () =>
      invoke.mock.calls.filter(([cmd]) => cmd === 'window_zoom').map(([, a]) => (a as { scale: number }).scale);
    await waitFor(() => expect(zooms()).toContain(1));
    await fireEvent.keyDown(window, { key: '=', ctrlKey: true });
    await waitFor(() => expect(zooms().at(-1)).toBe(1.1));
    await fireEvent.keyDown(window, { key: '=', ctrlKey: true });
    await waitFor(() => expect(zooms().at(-1)).toBe(1.25));
    await fireEvent.keyDown(window, { key: '0', ctrlKey: true });
    await waitFor(() => expect(zooms().at(-1)).toBe(1));
  });

  it('puts the caret in the branch filter when / is pressed', async () => {
    const { container } = await shell();
    const filter = container.querySelector('input.filter') as HTMLInputElement;
    expect(filter, 'the panel has a filter box').not.toBeNull();
    expect(document.activeElement).not.toBe(filter);

    await fireEvent.keyDown(window, { key: '/' });
    await waitFor(() => {
      if (document.activeElement !== filter) throw new Error('not focused yet');
    });
  });

  it('offers to apply a patch when nothing is being compared', async () => {
    const { container } = await shell();
    const dialog = vi.mocked(openDialog);
    dialog.mockClear();
    dialog.mockResolvedValue(null);

    const patch = [...container.querySelectorAll('button.action')].find(
        (b) => b.getAttribute('aria-label') === 'Patch',
      ) as HTMLButtonElement;
    expect(patch, 'the toolbar carries a patch button').toBeDefined();
    await fireEvent.click(patch);

    await waitFor(() => {
      if (dialog.mock.calls.length === 0) throw new Error('no dialog yet');
    });
    // Several files, because a series is several files, and not a directory.
    expect(dialog.mock.calls[0]?.[0]).toMatchObject({ multiple: true });
  });

  it('offers to write patches out when two commits are being compared', async () => {
    const { container } = await shell();
    const rows = [...container.querySelectorAll('li.row')] as HTMLElement[];
    await fireEvent.click(rows[2]?.querySelector('button.hit') as HTMLButtonElement);
    await fireEvent.click(rows[0]?.querySelector('button.hit') as HTMLButtonElement, {
      ctrlKey: true,
    });
    // The button says which of its two jobs it will do, so that is what says the pair took.
    const patchButton = () =>
      [...container.querySelectorAll('button.action')].find(
        (b) => b.getAttribute('aria-label') === 'Patch',
      ) as HTMLButtonElement;
    await waitFor(() => {
      if (!patchButton().title.includes('write the commits')) {
        throw new Error('not comparing yet');
      }
    });

    const dialog = vi.mocked(openDialog);
    dialog.mockClear();
    dialog.mockResolvedValue(null);
    invoke.mockClear();
    await fireEvent.click(patchButton());

    // The size of the range is asked first: two commits picked far apart is a file per commit
    // between them, and on a large repository that is a great many files.
    await waitFor(() => {
      const asked = invoke.mock.calls.some((c) => c[0] === 'patch_range_size');
      if (!asked) throw new Error('did not ask how many');
    });
    await waitFor(() => {
      if (dialog.mock.calls.length === 0) throw new Error('no dialog yet');
    });
    expect(dialog.mock.calls[0]?.[0]).toMatchObject({ directory: true });
  });

  it('runs undo and redo from the keyboard, not only from the toolbar', async () => {
    // Both were listed in the shortcut help and rebindable, and both did nothing: the key
    // dispatch had no case for them. For Ctrl+Z of all keys that is worse than not offering it.
    await shell({ repo_action: { what: 'undo', message: '', conflicted: false } });
    invoke.mockClear();

    await fireEvent.keyDown(window, { key: 'z', ctrlKey: true });
    await waitFor(() => {
      const undo = invoke.mock.calls.find(
        (c) => c[0] === 'repo_action' && (c[1] as { action?: { kind?: string } })?.action?.kind === 'undo',
      );
      if (!undo) throw new Error('no undo yet');
    });

    invoke.mockClear();
    await fireEvent.keyDown(window, { key: 'y', ctrlKey: true });
    await waitFor(() => {
      const redo = invoke.mock.calls.find(
        (c) => c[0] === 'repo_action' && (c[1] as { action?: { kind?: string } })?.action?.kind === 'redo',
      );
      if (!redo) throw new Error('no redo yet');
    });
  });

  it('leaves Ctrl+Z in the commit message to the message', async () => {
    // The window's undo fell through to the field, so undoing a typo undid the last commit.
    const { container } = await shell({
      repo_status: {
        entries: [{ path: 'a.txt', staged: 'modified', worktree: null, conflict: null }],
        conflicted: [],
      },
      repo_action: { what: 'undo', message: '', conflicted: false },
    });
    await waitFor(() => {
      if (!container.querySelector('button.row.wip')) throw new Error('no working copy row yet');
    });
    await fireEvent.click(container.querySelector('button.row.wip') as HTMLButtonElement);
    await waitFor(() => {
      if (!container.querySelector('input.summary')) throw new Error('no staging panel yet');
    });
    const summary = container.querySelector('input.summary') as HTMLInputElement;
    const description = container.querySelector('textarea.description') as HTMLTextAreaElement;

    invoke.mockClear();
    const keys = [
      { key: 'z', ctrlKey: true },
      { key: 'y', ctrlKey: true },
      { key: 'z', ctrlKey: true, shiftKey: true },
    ];
    for (const field of [summary, description]) {
      for (const key of keys) {
        const event = new KeyboardEvent('keydown', { ...key, bubbles: true, cancelable: true });
        field.dispatchEvent(event);
        expect(event.defaultPrevented, `${key.key} on ${field.className}`).toBe(false);
      }
    }
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(invoke.mock.calls.some((c) => c[0] === 'repo_action')).toBe(false);
  });

  it('shows a misspelt word\'s menu over everything, and corrects the word from it', async () => {
    // The menu is the window's, not the panel's: drawn inside the sticky message box it would
    // sit under the graph.
    const { container } = await shell({
      repo_status: {
        entries: [{ path: 'a.txt', staged: 'modified', worktree: null, conflict: null }],
        conflicted: [],
      },
      spelling_check: (args: { summary: string }) => ({
        summary: args.summary.includes('teh') ? [{ word: 'teh', start: 4, end: 7 }] : [],
        body: [],
      }),
      spelling_suggest: ['the', 'tech'],
    });
    await waitFor(() => {
      if (!container.querySelector('button.row.wip')) throw new Error('no working copy row yet');
    });
    await fireEvent.click(container.querySelector('button.row.wip') as HTMLButtonElement);
    const summary = await waitFor(() => {
      const found = container.querySelector('input.summary');
      if (!found) throw new Error('no staging panel yet');
      return found as HTMLInputElement;
    });
    await fireEvent.input(summary, { target: { value: 'Fix teh watcher' } });
    await fireEvent.blur(summary);
    const word = await waitFor(() => {
      const found = container.querySelector('.misspellings .miss');
      if (!found) throw new Error('no underline yet');
      return found as HTMLElement;
    });
    expect(word.textContent).toBe('teh');

    // happy-dom lays nothing out, so the word is given a box and the click lands in it.
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockReturnValue(new DOMRect(0, 0, 400, 30));
    vi.spyOn(word, 'getClientRects').mockReturnValue(
      Object.assign([new DOMRect(40, 5, 30, 20)], { item: () => null }) as unknown as DOMRectList,
    );
    summary.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: 50, clientY: 15 }));
    const fix = await waitFor(() => {
      const found = [...document.querySelectorAll('.menu button.row')].find((b) => b.textContent?.trim() === 'the');
      if (!found) throw new Error('no menu yet');
      return found as HTMLElement;
    });
    await fireEvent.click(fix);
    await waitFor(() => expect(summary.value).toBe('Fix the watcher'));
    expect(document.querySelector('.menu')).toBeNull();
    vi.restoreAllMocks();
  });

  it('gives the whole pane to the merge tool while an operation is stopped', async () => {
    // The panel beside it can only offer a commit to select, so it spent half the window
    // saying so while the two sides being merged were squeezed into a column too narrow to
    // read, with the button that takes a side clipped off the end of it.
    const { container } = await shell({
      repo_operation: {
        state: 'merge',
        labels: { ours: 'main', theirs: 'side', swapped: false },
        progress: null,
        headName: 'main',
        stoppedAt: null,
        interactive: false,
        resumable: true,
      },
      repo_conflicts: [{ path: 'shared.txt', kind: 'both_modified' }],
    });

    await waitFor(() => {
      if (!container.textContent?.includes('merge in progress')) throw new Error('not stopped yet');
    });
    expect(container.textContent).not.toContain('Select a commit');
    expect(container.querySelector('aside.wip-panel')).toBeNull();
  });

  it('gives the panel back when a stopped operation has nothing conflicted', async () => {
    // `edit` in an interactive rebase stops precisely so the commit can be changed, and there
    // is nothing for the merge tool to settle. Hidden along with everything else, the panel
    // that does the changing was unreachable: the one step git stops for could not be finished
    // without a terminal.
    const { container } = await shell({
      repo_operation: {
        state: 'rebase',
        labels: { ours: 'main', theirs: 'topic', swapped: true },
        progress: { done: 2, total: 3 },
        headName: null,
        stoppedAt: null,
        interactive: true,
        resumable: true,
      },
      repo_conflicts: [],
    });

    await waitFor(() => {
      if (!container.textContent?.includes('rebase in progress')) throw new Error('not yet');
    });
    await waitFor(() => {
      if (!container.querySelector('aside.wip-panel')) throw new Error('no staging panel');
    });
  });

  it('shows the working copy at once in a repository with nothing committed', async () => {
    // The graph says "the panel on the right makes the first commit", and that was the first
    // sentence a stranger read — pointing at a panel showing "a commit's author, message and
    // files appear here". There is no commit to select, so there is nothing else it could show.
    // A frame with no rows in it: the same golden header, with the two counts set to zero.
    const empty = frameBytes.buffer.slice(
      frameBytes.byteOffset,
      frameBytes.byteOffset + frameBytes.byteLength,
    );
    const header = new DataView(empty);
    header.setUint32(12, 0, true);
    header.setUint32(16, 0, true);

    wire({
      graph_frame: empty,
      repo_status: {
        entries: [{ path: 'README.md', staged: null, worktree: 'untracked', conflict: null }],
        conflicted: [],
      },
    });
    const view = render(App);
    const { container } = view;

    await waitFor(() => {
      if (!container.querySelector('aside.wip-panel')) throw new Error('not showing it yet');
    });
    expect(container.textContent).toContain('makes the first commit');
    expect(container.textContent, 'and not the panel that waits for one').not.toContain(
      "A commit's author",
    );
  });

  it('asks who you are when git refuses the first commit for want of a name', async () => {
    /*
     * On a machine where git has never been told a name it refuses and explains itself in
     * nine lines about `git config --global`, which is a terminal's answer to a question
     * asked in a window. This is the first thing a new user does, so it is asked here.
     */
    const { container } = await shell({
      repo_status: {
        entries: [{ path: 'README.md', staged: 'added', worktree: null, conflict: null }],
        conflicted: [],
      },
      commit_staged: new Error(
        "git commit exited with 128: fatal: unable to auto-detect email address (got 'x@y.(none)')",
      ),
    });

    await waitFor(() => {
      if (!container.querySelector('button.row.wip')) throw new Error('no working copy row yet');
    });
    await fireEvent.click(container.querySelector('button.row.wip') as HTMLButtonElement);
    await waitFor(() => {
      if (!container.querySelector('input.summary')) throw new Error('no staging panel yet');
    });
    const summary = container.querySelector('input.summary') as HTMLInputElement;
    summary.value = 'Start the notebook';
    await fireEvent.input(summary);
    // The button, not the keystroke: the panel used to commit by a path of its own, so a fix
    // in the window only ever ran down one of the two.
    await fireEvent.click(container.querySelector('button.commit') as HTMLButtonElement);

    const dialog = await waitFor(() => {
      const found = container.querySelector('[role="dialog"]');
      if (!found) throw new Error('nothing asked');
      return found as HTMLElement;
    });
    expect(dialog.textContent).toContain('Git does not know who you are');
    // Not git's own advice, which is what was shown before.
    expect(dialog.textContent).not.toContain('git config --global');
  });

  it('takes down the stopped notice once nothing is stopped', async () => {
    /*
     * "merge stopped on conflicts" waits to be dismissed, which is right for a failure nobody
     * was watching and wrong once the window itself has settled it: the notice sat in the
     * corner through resolving that merge, committing it, and everything after.
     */
    const stopped = {
      state: 'merge',
      labels: { ours: 'main', theirs: 'side', swapped: false },
      progress: null,
      headName: 'main',
      stoppedAt: null,
      interactive: false,
      resumable: true,
    };
    const { container } = await shell({
      repo_action: { what: 'merge side', conflicted: true, message: 'CONFLICT (content)' },
      repo_operation: null,
      repo_conflicts: [],
    });

    // Merge something, and have it stop.
    wire({
      repo_action: { what: 'merge side', conflicted: true, message: 'CONFLICT (content)' },
      repo_operation: stopped,
      repo_conflicts: [{ path: 'shared.txt', kind: 'both_modified' }],
    });
    // Any action will do: what makes the notice is the outcome saying it stopped.
    await fireEvent.click(container.querySelector('[aria-label="Fetch"]') as HTMLButtonElement);

    const toast = await waitFor(() => {
      const found = [...container.querySelectorAll('.toast')].find((t) =>
        t.textContent?.includes('stopped on conflicts'),
      );
      if (!found) throw new Error('no notice yet');
      return found;
    });
    expect(toast).toBeTruthy();

    // Now settle it: the operation is over.
    wire({ repo_operation: null, repo_conflicts: [] });
    await fireEvent.keyDown(window, { key: 'r', ctrlKey: true });
    await waitFor(() => {
      const still = [...container.querySelectorAll('.toast')].some((t) =>
        t.textContent?.includes('stopped on conflicts'),
      );
      if (still) throw new Error('the notice is still up');
    });
  });

  it('cycles the left panel from open, to a rail, to gone, and back', async () => {
    // The owner asked for hide or minimise. Three states behind one button, so what matters is
    // that a press always changes something and three of them come back to the start.
    const { container } = await shell();
    const press = async () => {
      const button = container.querySelector('[aria-label="Left panel"]') as HTMLButtonElement;
      await fireEvent.click(button);
    };
    const showing = () => ({
      panel: container.querySelector('aside .viewing') !== null,
      rail: container.querySelector('nav.rail') !== null,
    });

    expect(showing(), 'the window opens with the panel out').toEqual({ panel: true, rail: false });
    await press();
    expect(showing(), 'minimised to the rail').toEqual({ panel: false, rail: true });
    await press();
    expect(showing(), 'gone').toEqual({ panel: false, rail: false });
    await press();
    expect(showing(), 'and back').toEqual({ panel: true, rail: false });
  });

  it('opens the panel at the section a rail icon stands for', async () => {
    // A rail icon that opened the panel onto a collapsed heading would be a click that
    // appeared not to work. Tags ship collapsed, so this is the one that shows it.
    const { container } = await shell();
    await fireEvent.click(container.querySelector('[aria-label="Left panel"]') as HTMLButtonElement);
    await waitFor(() => {
      if (!container.querySelector('nav.rail')) throw new Error('no rail yet');
    });

    await fireEvent.click(container.querySelector('nav.rail [aria-label="Tags"]') as HTMLElement);
    await waitFor(() => {
      if (!container.querySelector('aside')) throw new Error('the panel is not back');
    });
    const tags = container.querySelector('section[data-section="tags"]') as HTMLElement;
    expect(tags, 'the section is in the panel').not.toBeNull();
    expect(tags.querySelector('ul'), 'and open, not still collapsed').not.toBeNull();
  });

  it('sticks the working copy row to the top of the list rather than below it', async () => {
    // Sticky moves the element and nothing else, so an offset here leaves the first commit
    // where it was and drops the working copy row on top of it. It was held 22px clear for a
    // column header the redesign removed, and 22 of the first commit's 28 pixels went under
    // it — its ref pills, its node and the ring on it. happy-dom does not lay out, so this
    // reads the rule.
    await shell();
    const rule = [...document.styleSheets]
      .flatMap((sheet) => [...(sheet.cssRules ?? [])])
      .map((r) => r.cssText)
      .find((text) => /\.wip[^{]*\{/u.test(text) && /position:\s*sticky/u.test(text));
    expect(rule, 'the working copy row is pinned').toBeDefined();
    expect(rule, 'and pinned at the very top').toMatch(/top:\s*0(px)?\s*;/u);
  });

  it('keeps the row click target above the cells that are positioned', async () => {
    // The message cell is a positioned element, because the lane band hangs off it, and it
    // comes after the click overlay in the row. Without a raise on the overlay the cell sat on
    // top of it and clicking a commit's message did nothing at all — only the avatar, drawn on
    // the canvas, still selected the row. happy-dom does not stack, so this reads the rule.
    await shell();
    const rules = [...document.styleSheets]
      .flatMap((sheet) => [...(sheet.cssRules ?? [])])
      .map((r) => r.cssText);

    const hit = rules.find((text) => /\.hit[^{]*\{/u.test(text) && /position:\s*absolute/u.test(text));
    expect(hit, 'the overlay rule').toBeDefined();
    expect(hit, 'the overlay has to be raised above the positioned cells').toMatch(/z-index/u);

    // And the pills stay above the overlay in turn, or a branch name loses its own click.
    const refs = rules.find((text) => /\.cell\.refs[^{]*\{/u.test(text) && /z-index/u.test(text));
    expect(refs, 'the ref column keeps its raise').toBeDefined();
  });

  it('sizes the lane band to the empty part of the lane column', async () => {
    // The band fills the corridor between a row's outermost lane and its message, so its width
    // is per-row and comes from the geometry. It has been silently zero once already: a flex
    // basis of zero beat the width and the colour disappeared with nothing to say so.
    const { container } = await shell();
    const strips = [...container.querySelectorAll('li.row .lane-strip')] as HTMLElement[];
    expect(strips.length, 'every commit row carries one').toBeGreaterThan(0);
    for (const strip of strips) {
      expect(strip.style.getPropertyValue('--lane-gap')).toMatch(/^\d+(\.\d+)?px$/u);
    }

    const rule = [...document.styleSheets]
      .flatMap((sheet) => [...(sheet.cssRules ?? [])])
      .map((r) => r.cssText)
      .find((text) => /\.lane-strip[^{]*\{/u.test(text) && /--lane-gap/u.test(text));
    expect(rule, 'the band is sized from that property').toBeDefined();
    // Out of flow and anchored to the cell's leading edge, or it paints over the padding where
    // the selected row's bar is drawn.
    expect(rule).toMatch(/position:\s*absolute/u);
    expect(rule).toMatch(/right:\s*100%/u);
    // A flex basis would beat the width. There must not be one.
    expect(rule).not.toMatch(/flex:/u);
  });

  /** One local branch sitting on a row the fixture frame actually holds. */
  function aBranchOnRow(row: number) {
    return [
      {
        name: 'refs/heads/spike',
        short: 'spike',
        kind: { kind: 'local_branch' },
        target: frameOids[row],
        peeled: null,
        upstream: null,
        ahead: 0,
        behind: 0,
        row,
      },
    ];
  }

  it('draws a branch pill for a ref that is shown', async () => {
    const { container } = await shell({ repo_refs: aBranchOnRow(1) });
    await waitFor(() => {
      const names = [...container.querySelectorAll('.pill-text')].map((n) => n.textContent);
      if (!names.includes('spike')) throw new Error('no pill yet');
    });
  });

  it('shows the commit a branch is on, not the working copy, when the branch is clicked', async () => {
    // Going to a commit selected its row and left the staging panel up beside it, with the
    // working copy's row still marked as the one being looked at.
    const { container } = await shell({
      repo_refs: aBranchOnRow(1),
      repo_status: {
        entries: [{ path: 'a.txt', staged: null, worktree: 'modified', conflict: null }],
        conflicted: [],
      },
    });
    const wip = await waitFor(() => {
      const found = container.querySelector('button.row.wip');
      if (!found) throw new Error('no working copy row yet');
      return found as HTMLButtonElement;
    });
    await fireEvent.click(wip);
    await waitFor(() => {
      if (!container.querySelector('aside.wip-panel')) throw new Error('no staging panel');
    });
    const spike = await waitFor(() => {
      const found = [...container.querySelectorAll('button.ref')].find((b) => b.textContent?.includes('spike'));
      if (!found) throw new Error('no spike in the sidebar yet');
      return found as HTMLButtonElement;
    });
    await fireEvent.click(spike);
    await waitFor(() => {
      if (container.querySelector('aside.wip-panel')) throw new Error('still the working copy');
    });
  });

  it('searches the code at HEAD from the keyboard, and opens a line it found', async () => {
    const { container } = await shell({
      grep_code: { matches: [{ path: 'src/a.c', line: 2, column: 1, text: 'needle' }], more: false },
      file_blob: new TextEncoder().encode('hay\nneedle\n'),
    });
    await fireEvent.keyDown(window, { key: 'F', ctrlKey: true, shiftKey: true });
    const input = await waitFor(() => {
      const found = container.querySelector('section.grep input.pattern');
      if (!found) throw new Error('no code search yet');
      return found as HTMLInputElement;
    });
    expect(container.querySelector('.plot')?.classList.contains('hidden')).toBe(true);
    await fireEvent.input(input, { target: { value: 'needle' } });
    await fireEvent.keyDown(input, { key: 'Enter' });
    const hit = await waitFor(() => {
      const found = container.querySelector('section.grep .hit');
      if (!found) throw new Error('nothing found yet');
      return found as HTMLElement;
    });
    expect(invoke.mock.calls.find(([cmd]) => cmd === 'grep_code')?.[1]).toMatchObject({
      rev: 'HEAD',
      query: { pattern: 'needle' },
    });
    await fireEvent.click(hit);
    await waitFor(() => {
      const wanted = container.querySelector('.file-sheet .file-line.wanted');
      if (!wanted) throw new Error('no file yet');
      expect(wanted.textContent).toContain('needle');
    });
  });

  it('draws no pill for a ref that is hidden', async () => {
    // Hiding takes a branch out of the walk, but its commits usually stay: another branch
    // still reaches them. The label must not stay with them, or the graph goes on naming a
    // branch the panel beside it is showing as hidden.
    const { container } = await shell({
      repo_refs: aBranchOnRow(1),
      graph_scope: { solo: null, hidden: ['refs/heads/spike'] },
    });
    await waitFor(() => {
      if (container.querySelectorAll('li.row').length === 0) throw new Error('no rows yet');
    });
    const names = [...container.querySelectorAll('.pill-text')].map((n) => n.textContent);
    expect(names).not.toContain('spike');
  });

  it('keeps drawing the other labels while one branch is soloed', async () => {
    // Solo restricts the walk, not the labelling: a tag on a commit the soloed branch reaches
    // is still worth drawing, and only a ref hidden by hand loses its pill.
    const { container } = await shell({
      repo_refs: aBranchOnRow(1),
      graph_scope: { solo: 'refs/heads/other', hidden: [] },
    });
    await waitFor(() => {
      const names = [...container.querySelectorAll('.pill-text')].map((n) => n.textContent);
      if (!names.includes('spike')) throw new Error('no pill yet');
    });
  });

  it('rereads the scope before rewalking when refs move, so a deleted solo cannot strand the graph', async () => {
    // Deleting the soloed branch in a terminal used to leave an empty graph under a banner
    // naming it: the walk was redone against a name the repository no longer had, and nothing
    // asked the engine to prune it. Reading the scope is what prunes, so it has to come first.
    await shell({ graph_scope: { solo: 'refs/heads/gone', hidden: [] } });
    await waitFor(() => {
      if (!listeners.has('repo://changed')) throw new Error('not listening yet');
    });
    invoke.mockClear();

    const deliver = listeners.get('repo://changed');
    expect(deliver).toBeDefined();
    deliver?.({
      payload: { refs: true, index: false, worktree: false, ops: false, graph: false },
    });

    await waitFor(() => {
      const called = invoke.mock.calls.map((c) => c[0] as string);
      if (!called.includes('graph_rewalk')) throw new Error('no rewalk yet');
    });
    const called = invoke.mock.calls.map((c) => c[0] as string);
    expect(called).toContain('graph_scope');
    expect(called.indexOf('graph_scope')).toBeLessThan(called.indexOf('graph_rewalk'));
  });

  it('keeps the lanes in their own column, clear of the branch names', async () => {
    const { container } = await shell();
    const row = container.querySelector('li.row') as HTMLElement;
    const cells = [...row.querySelectorAll('.cell')].map((c) => c.className);
    // Refs, then the lane column, then the message: the canvas is positioned over the middle
    // one, so a missing or reordered cell is what lets it cover the pills.
    expect(cells[0]).toContain('refs');
    expect(cells[1]).toContain('graph-col');
    expect(cells[2]).toContain('message');
  });

  /**
   * The start page is what a new tab is, and the tab strip presents it as one: a selected tab
   * beside the repository's. The status line under it went on naming the other tab's branch
   * and counting its commits, over a page with no repository on it at all.
   */
  it('says nothing about a repository while the new-tab page is up', async () => {
    const { container } = await shell();
    await waitFor(() => {
      if (!container.querySelector('footer.status')) throw new Error('no status bar yet');
    });

    await fireEvent.keyDown(window, { key: 't', ctrlKey: true });
    await waitFor(() => {
      if (!container.querySelector('.start')) throw new Error('no start page');
    });
    expect(container.querySelector('footer.status')).toBeNull();
  });

  it('opens the palette on its shortcut and closes it again', async () => {
    const { container } = await shell();
    await fireEvent.keyDown(window, { key: 'p', ctrlKey: true });
    await waitFor(() => {
      if (!container.querySelector('.panel input')) throw new Error('no palette');
    });
    await fireEvent.keyDown(container.querySelector('.panel input') as HTMLInputElement, {
      key: 'Escape',
    });
    await waitFor(() => {
      if (container.querySelector('.panel input')) throw new Error('palette still open');
    });
  });

  /**
   * The list already leaves out a theme entry that would change nothing. These two were the
   * exception: "Pop the latest stash" with nothing stashed answered "stash@{0} is not a valid
   * reference", and "Stash changes" with a clean working copy did nothing at all.
   */
  it('leaves out the stash commands that have nothing to act on', async () => {
    const { container } = await shell();
    await fireEvent.keyDown(window, { key: 'p', ctrlKey: true });
    const input = await waitFor(() => {
      const found = container.querySelector('.panel input') as HTMLInputElement | null;
      if (!found) throw new Error('no palette');
      return found;
    });
    await fireEvent.input(input, { target: { value: 'stash' } });
    const offered = [...container.querySelectorAll('.panel li')].map((r) => r.textContent ?? '');
    expect(offered.some((t) => t.includes('Pop the latest stash'))).toBe(false);
    expect(offered.some((t) => t.includes('Stash changes'))).toBe(false);
  });

  it('checks for an update from the palette, and installs one only once it has been found', async () => {
    const found = {
      current: '1.2.3',
      latest: '1.2.4',
      newer: true,
      url: 'https://github.com/navinreddy23/coral/releases/tag/v1.2.4',
      installable: true,
    };
    const { container } = await shell({ check_for_update: found, install_update: null });
    const offered = async (query: string) => {
      await fireEvent.keyDown(window, { key: 'p', ctrlKey: true });
      const input = await waitFor(() => {
        const field = container.querySelector('.panel input') as HTMLInputElement | null;
        if (!field) throw new Error('no palette');
        return field;
      });
      await fireEvent.input(input, { target: { value: query } });
      return { input, rows: [...container.querySelectorAll('.panel li')].map((r) => r.textContent ?? '') };
    };

    // Nothing has been asked of GitHub yet, so there is nothing to install.
    const before = await offered('update');
    expect(before.rows.some((t) => t.includes('Check for updates'))).toBe(true);
    expect(before.rows.some((t) => t.includes('Install Coral'))).toBe(false);
    await fireEvent.keyDown(before.input, { key: 'Enter' });
    await waitFor(() => expect(invoke).toHaveBeenCalledWith('check_for_update'));
    // The answer is shown where the install button is.
    await waitFor(() => expect(container.textContent).toContain('Coral 1.2.4 is out'));

    await fireEvent.keyDown(window, { key: 'Escape' });
    const after = await offered('install');
    expect(after.rows.some((t) => t.includes('Install Coral 1.2.4 and restart'))).toBe(true);
    await fireEvent.keyDown(after.input, { key: 'Enter' });
    await waitFor(() => expect(invoke).toHaveBeenCalledWith('install_update'));
  });

  it('keeps the commit list on screen while a bisect is running', async () => {
    // A bisect stops nothing, but it is an operation git reports, and the merge tool took the
    // main pane for it: the list the commits are judged from vanished the moment one started.
    const operation = {
      state: 'bisect',
      labels: { ours: 'ours', theirs: 'theirs', swapped: false },
      progress: null,
      headName: null,
      stoppedAt: null,
      interactive: false,
      resumable: true,
      applying: false,
      prepared: null,
    };
    const bisecting = {
      terms: { bad: 'bad', good: 'good' },
      bad: frameOids[0],
      good: [frameOids[4]],
      skipped: [],
      testing: frameOids[2],
      suspects: 4,
      steps: 2,
      found: null,
      onlySkippedLeft: false,
      verdicts: [],
    };
    const { container } = await shell({ repo_operation: operation, repo_bisection: bisecting });
    await waitFor(() => {
      if (!container.querySelector('.bisect')) throw new Error('no bisect bar yet');
    });
    expect(container.querySelector('.plot')?.classList.contains('hidden')).toBe(false);
    expect(container.querySelectorAll('li.row').length).toBeGreaterThan(0);
  });

  it('turns a pull it cannot fast-forward into the choice it actually is', async () => {
    // The button pulls fast-forward only, which is the safe reading of "bring me up to date".
    // When both sides have moved git refuses, and refusing is right — but it said so by
    // dumping four lines of advice about `git config pull.rebase` into a toast.
    const { container } = await shell({
      repo_action: new Error(
        "git pull exited with 128: hint: Diverging branches can't be fast-forwarded, you need " +
          'to either:\nhint:\nhint:  git merge --no-ff',
      ),
    });

    const pull = container.querySelector('[aria-label="Pull"]') as HTMLButtonElement;
    await fireEvent.click(pull);

    const dialog = await waitFor(() => {
      const found = container.querySelector('[role="dialog"]');
      if (!found) throw new Error('no question yet');
      return found as HTMLElement;
    });
    expect(dialog.textContent, 'and it says which two things they are').toContain('Pull, merging');
    expect(dialog.textContent).toContain('Pull, rebasing');
    // Not the raw advice, which is what was there before.
    expect(dialog.textContent).not.toContain('pull.rebase');
  });

  /** The question that is up, once it is. */
  async function question(container: HTMLElement): Promise<HTMLElement> {
    return waitFor(() => {
      const found = container.querySelector('[role="dialog"]');
      if (!found) throw new Error('no question yet');
      return found as HTMLElement;
    });
  }

  /** Every repo_action sent, in order. */
  function sent(): Record<string, unknown>[] {
    return invoke.mock.calls
      .filter(([cmd]) => cmd === 'repo_action')
      .map(([, args]) => (args as { action: Record<string, unknown> }).action);
  }

  const DIVERGED = new Error(
    "git pull exited with 128: hint: Diverging branches can't be fast-forwarded, you need " +
      'to either:\nhint:\nhint:  git merge --no-ff',
  );

  it('recommends merging a diverged pull when the branch has a merge the remote lacks', async () => {
    // Rebasing replays what the merge brought in as new commits and asks its conflicts again.
    const { container } = await shell({ repo_action: DIVERGED, unpushed_merges: true });
    await fireEvent.click(container.querySelector('[aria-label="Pull"]') as HTMLButtonElement);

    const dialog = await question(container);
    expect(dialog.textContent).toContain('has a merge the remote has not seen');
    expect(dialog.querySelector('button.primary')?.textContent?.trim()).toBe('Pull, merging');
  });

  it('recommends neither when there is no merge to keep', async () => {
    const { container } = await shell({ repo_action: DIVERGED, unpushed_merges: false });
    await fireEvent.click(container.querySelector('[aria-label="Pull"]') as HTMLButtonElement);

    const dialog = await question(container);
    expect(dialog.textContent).not.toContain('has a merge the remote has not seen');
    expect(dialog.querySelector('button.primary')).toBeNull();
  });

  it('offers to stash around uncommitted work that is in the way of a pull', async () => {
    // It ended in git's message, with the three steps past it left for the reader to find.
    const { container } = await shell({
      repo_action: (args: { action: { autostash?: boolean } }) => {
        if (args.action.autostash === true) return { what: 'pull', conflicted: false, message: '' };
        throw new Error(
          'git pull exited with 1: error: Your local changes to the following files would be ' +
            'overwritten by merge:\n\tREADME.md\nPlease commit your changes or stash them ' +
            'before you merge.\nAborting',
        );
      },
    });
    await fireEvent.click(container.querySelector('[aria-label="Pull"]') as HTMLButtonElement);

    const dialog = await question(container);
    expect(dialog.textContent).toContain('Uncommitted changes to README.md are in the way');
    const stash = [...dialog.querySelectorAll('button')].find(
      (b) => b.textContent?.trim() === 'Stash, pull and put back',
    ) as HTMLButtonElement;
    await fireEvent.click(stash);

    await waitFor(() => {
      expect(sent().at(-1)).toEqual({ kind: 'pull', remote: null, mode: 'ffOnly', autostash: true, into: 'master' });
    });
  });

  it('takes no Enter typed elsewhere as the offer to stash around arrives', async () => {
    // git turns the pull away only after fetching, so the offer came long after the click and
    // started on "Stash, pull and put back": a space typed in the terminal pulled with
    // --autostash, which leaves a clash marked in the files and the changes in the stash.
    const { container } = await shell({
      repo_action: (args: { action: { autostash?: boolean } }) => {
        if (args.action.autostash === true) return { what: 'pull', conflicted: false, message: '' };
        throw new Error(
          'git pull exited with 1: error: Your local changes to the following files would be ' +
            'overwritten by merge:\n\tREADME.md\nAborting',
        );
      },
    });
    await fireEvent.click(container.querySelector('[aria-label="Pull"]') as HTMLButtonElement);

    const dialog = await question(container);
    expect(document.activeElement, 'none of its buttons').toBe(dialog);
    await fireEvent.keyDown(dialog, { key: 'Enter' });
    await new Promise((r) => setTimeout(r, 30));
    expect(sent().some((a) => a.kind === 'pull' && a.autostash === true)).toBe(false);
  });

  it('offers to stash around uncommitted work when the pull is to rebase', async () => {
    // git refuses to rebase over any uncommitted work, in words that name no file, so the
    // offer above never came and the pull ended in git's message.
    const { container } = await shell({
      repo_action: (args: { action: { mode?: string; autostash?: boolean } }) => {
        if (args.action.autostash === true) return { what: 'pull', conflicted: false, message: '' };
        if (args.action.mode === 'ffOnly') throw DIVERGED;
        throw new Error(
          'git pull exited with 128: error: cannot pull with rebase: You have unstaged ' +
            'changes.\nerror: Please commit or stash them.',
        );
      },
    });
    await fireEvent.click(container.querySelector('[aria-label="Pull"]') as HTMLButtonElement);
    const diverged = await question(container);
    await fireEvent.click(
      [...diverged.querySelectorAll('button')].find(
        (b) => b.textContent?.trim() === 'Pull, rebasing',
      ) as HTMLButtonElement,
    );

    const dialog = await waitFor(() => {
      const found = container.querySelector('[role="dialog"]');
      if (!found?.textContent?.includes('in the way')) throw new Error('no offer yet');
      return found as HTMLElement;
    });
    expect(dialog.textContent).toContain('Uncommitted changes are in the way');
    const stash = [...dialog.querySelectorAll('button')].find(
      (b) => b.textContent?.trim() === 'Stash, pull and put back',
    ) as HTMLButtonElement;
    await fireEvent.click(stash);

    await waitFor(() => {
      expect(sent().at(-1)).toEqual({ kind: 'pull', remote: null, mode: 'rebase', autostash: true, into: 'master' });
    });
  });

  it('pulls by merging first when a refused push leaves a merge on the branch', async () => {
    const { container } = await shell({
      repo_action: (args: { action: { kind: string } }) =>
        args.action.kind === 'push'
          ? {
              what: 'push',
              conflicted: true,
              message: 'refs/heads/master -> refs/heads/master [rejected] (fetch first)',
            }
          : { what: 'pull', conflicted: false, message: '' },
      unpushed_merges: true,
      repo_refs: masterFollowsOrigin(),
      force_plan: MASTER_PLAN,
    });
    await fireEvent.click(container.querySelector('[aria-label="Push"]') as HTMLButtonElement);

    const dialog = await question(container);
    const buttons = [...dialog.querySelectorAll('button')].map((b) => b.textContent?.trim());
    expect(buttons.indexOf('Pull and merge')).toBeLessThan(buttons.indexOf('Pull and rebase'));
    expect(dialog.querySelector('button.primary')?.textContent?.trim()).toBe('Pull and merge');
    await fireEvent.click(dialog.querySelector('button.primary') as HTMLButtonElement);

    await waitFor(() => {
      expect(sent().at(-1)).toMatchObject({ kind: 'pull', mode: 'merge' });
    });
  });

  /** A checkout that git refuses over the given file, and that goes through once stashed. */
  function refusedCheckout() {
    let stashed = false;
    return (args: { action: { kind: string } }) => {
      if (args.action.kind === 'stashPush') stashed = true;
      if (args.action.kind === 'checkout' && !stashed) {
        throw new Error(
          'git checkout exited with 1: error: Your local changes to the following files would ' +
            'be overwritten by checkout:\n\tCHANGES.md\nPlease commit your changes or stash ' +
            'them before you switch branches.\nAborting',
        );
      }
      return { what: args.action.kind, conflicted: false, message: '' };
    };
  }

  /** Answers the question that is up with the button of that name. */
  async function answer(container: HTMLElement, label: string) {
    const dialog = await question(container);
    const button = [...dialog.querySelectorAll('button')].find(
      (b) => b.textContent?.trim() === label,
    );
    if (!button) throw new Error(`no ${label} in ${dialog.textContent}`);
    await fireEvent.click(button);
  }

  it('takes uncommitted work along to a branch git would not check out over it', async () => {
    // It ended in git's message: the changes were in the way, and the window had nothing to
    // offer but the terminal.
    const { container } = await shell({
      repo_action: refusedCheckout(),
      repo_refs: [
        {
          name: 'refs/heads/topic',
          short: 'topic',
          kind: { kind: 'local_branch' },
          target: frameOids[0] ?? 'a'.repeat(40),
          peeled: null,
          upstream: null,
          ahead: 0,
          behind: 0,
          row: 0,
        },
      ],
    });
    const dots = await waitFor(() => {
      const found = container.querySelector('[title="What can be done with topic"]');
      if (!found) throw new Error('no topic yet');
      return found as HTMLElement;
    });
    await fireEvent.click(dots);
    const checkout = await waitFor(() => {
      const found = [...container.querySelectorAll('.menu .label')].find(
        (e) => e.textContent?.trim() === 'Checkout topic',
      );
      if (!found) throw new Error('no checkout yet');
      return found.closest('button') as HTMLButtonElement;
    });
    await fireEvent.click(checkout);

    expect((await question(container)).textContent).toContain('CHANGES.md');
    await answer(container, 'Take them along');

    await waitFor(() => {
      expect(sent().map((a) => a.kind)).toEqual(['checkout', 'stashPush', 'checkout', 'stashApply']);
    });
    expect(sent().at(-1)).toEqual({ kind: 'stashApply', index: 0, pop: true });
  });

  it('can leave the work in a stash and check out without it', async () => {
    const { container } = await shell({
      repo_action: refusedCheckout(),
      repo_refs: [
        {
          name: 'refs/heads/topic',
          short: 'topic',
          kind: { kind: 'local_branch' },
          target: frameOids[0] ?? 'a'.repeat(40),
          peeled: null,
          upstream: null,
          ahead: 0,
          behind: 0,
          row: 0,
        },
      ],
    });
    const dots = await waitFor(() => {
      const found = container.querySelector('[title="What can be done with topic"]');
      if (!found) throw new Error('no topic yet');
      return found as HTMLElement;
    });
    await fireEvent.click(dots);
    const checkout = await waitFor(() => {
      const found = [...container.querySelectorAll('.menu .label')].find(
        (e) => e.textContent?.trim() === 'Checkout topic',
      );
      if (!found) throw new Error('no checkout yet');
      return found.closest('button') as HTMLButtonElement;
    });
    await fireEvent.click(checkout);

    expect((await question(container)).textContent).toContain('CHANGES.md');
    await answer(container, 'Leave them in a stash');

    await waitFor(() => {
      expect(sent().map((a) => a.kind)).toEqual(['checkout', 'stashPush', 'checkout']);
    });
    await new Promise((r) => setTimeout(r, 20));
    expect(sent().map((a) => a.kind)).not.toContain('stashApply');
  });

  it('offers to send the tags with a push, since git sends none by itself', async () => {
    const { container } = await shell({
      repo_action: { what: 'push', conflicted: false, message: '' },
      repo_refs: [
        {
          name: 'refs/tags/v1.0',
          short: 'v1.0',
          kind: { kind: 'tag', annotated: false },
          target: frameOids[0] ?? 'a'.repeat(40),
          peeled: null,
          upstream: null,
          ahead: 0,
          behind: 0,
          row: 0,
        },
      ],
    });

    // The refs are a second read; a menu built before they land knows of no tags and offers
    // the item disabled.
    await waitFor(() => {
      if (!container.querySelector('.pill-text')) throw new Error('no refs yet');
    });

    const caret = [...container.querySelectorAll('button.caret')].find(
      (b) => b.getAttribute('title') === 'Choose what to push',
    ) as HTMLButtonElement;
    expect(caret, 'the push button has a caret of its own').toBeTruthy();
    await fireEvent.click(caret);

    const labels = await waitFor(() => {
      const found = [...container.querySelectorAll('.menu .label')].map((e) => e.textContent?.trim());
      if (found.length === 0) throw new Error('no menu');
      return found;
    });
    expect(labels).toEqual([
      'Push this branch',
      'Force push this branch',
      'Push this branch and every tag',
    ]);

    const withTags = [...container.querySelectorAll('.menu .label')].find(
      (e) => e.textContent?.trim() === 'Push this branch and every tag',
    );
    await fireEvent.click(withTags?.closest('button') as HTMLButtonElement);

    await waitFor(() => {
      const call = invoke.mock.calls.filter(([cmd]) => cmd === 'repo_action').at(-1);
      expect((call?.[1] as { action: unknown }).action).toEqual({
        kind: 'push',
        remote: null,
        setUpstream: true,
        refspec: null,
        tags: true,
        forceWithLease: false,
        delete: false,
      });
    });
  });

  describe('a branch forced after the push was refused', () => {
    const BEHIND = 'refs/heads/feature -> refs/heads/feature [rejected] (non-fast-forward)';
    const lease = { remote: 'origin', branch: 'feature', expect: 'a'.repeat(40), tip: 'b'.repeat(40), urls: ['/srv/origin.git'] };

    /** `feature` checked out, following `follows` on origin. */
    function onFeature(follows = 'origin/feature') {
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
      return {
        open_repo: {
          path: REPO,
          gitDir: `${REPO}/.git`,
          gitVersion: '2.43.0',
          head: { kind: 'branch', name: 'feature' },
          state: 'clean',
          commitGraph: true,
        },
        repo_refs: [
          { ...ref('refs/heads/feature', 'feature', { kind: 'local_branch' }, 0), upstream: follows },
          ref(`refs/remotes/${follows}`, follows, { kind: 'remote_branch', remote: follows.split('/')[0] ?? '' }, 1),
        ],
      };
    }

    /** A push refused as behind, a force that goes through, and the plan both stand on. */
    function refusedThenForced(replaces: { kind: 'ownOnly'; commits: number } | { kind: 'unproven' }) {
      return {
        ...onFeature(),
        force_plan: { lease, replaces },
        unpushed_merges: false,
        repo_action: (args: { action: { kind: string } }) =>
          args.action.kind === 'push'
            ? { what: 'push', conflicted: true, stopped: false, message: BEHIND }
            : { what: 'force push feature', conflicted: false, stopped: false, message: '' },
      };
    }

    const sent = () =>
      invoke.mock.calls
        .filter(([cmd]) => cmd === 'repo_action')
        .map(([, args]) => (args as { action: { kind: string } }).action);

    async function refusal(container: HTMLElement) {
      const push = [...container.querySelectorAll('.actions button')].find(
        (b) => b.textContent?.trim() === 'Push',
      ) as HTMLButtonElement;
      await fireEvent.click(push);
      return waitFor(() => {
        const dialog = container.querySelector('[role="dialog"]');
        if (!dialog?.textContent?.includes('The remote refused it')) throw new Error('no question');
        return dialog as HTMLElement;
      });
    }

    const labels = (dialog: HTMLElement) =>
      [...dialog.querySelectorAll('button')].map((b) => b.textContent?.trim()).filter((l) => l !== 'Cancel');

    it('keeps the focus in the question when a file staged under it lands', async () => {
      // S pressed on a file while the push ran: the staging landed after the question came and
      // put the focus on the next file behind the scrim, where the arrows walked the list
      // unseen and an Enter answered Pull and rebase.
      const entry = (path: string, staged: boolean) => ({
        path,
        origPath: null,
        index: staged ? 'modified' : 'unmodified',
        worktree: staged ? 'unmodified' : 'modified',
        conflict: null,
        score: null,
        submodule: false,
        modeChanged: false,
      });
      let entries = ['a.txt', 'b.txt', 'c.txt'].map((path) => entry(path, false));
      const { container } = await shell({
        ...refusedThenForced({ kind: 'unproven' }),
        repo_status: () => ({ entries, conflicted: [] }),
        stage_paths: (args: { paths: string[]; stage: boolean }) =>
          new Promise((resolve) =>
            setTimeout(() => {
              entries = entries.map((e) => (args.paths.includes(e.path) ? entry(e.path, args.stage) : e));
              resolve({ entries, conflicted: [] });
            }, 150),
          ),
        worktree_diff: (args: { file: string }) => ({
          path: args.file, oldPath: null, change: 'modified', binary: false, added: 1, removed: 0, tooLarge: false, hunks: [],
        }),
        repo_action: (args: { action: { kind: string } }) =>
          args.action.kind === 'push'
            ? new Promise((resolve) =>
                setTimeout(() => resolve({ what: 'push', conflicted: true, stopped: false, message: BEHIND }), 30),
              )
            : { what: args.action.kind, conflicted: false, stopped: false, message: '' },
      });
      await waitFor(() => {
        if (!container.querySelector('button.row.wip')) throw new Error('no working copy row yet');
      });
      await fireEvent.click(container.querySelector('button.row.wip') as HTMLButtonElement);
      const file = await waitFor(() => {
        const found = container.querySelector<HTMLButtonElement>('[data-panel="files"] [data-path="a.txt"]');
        if (!found) throw new Error('no file yet');
        return found;
      });
      await fireEvent.click(file);
      const push = [...container.querySelectorAll('.actions button')].find(
        (b) => b.textContent?.trim() === 'Push',
      ) as HTMLButtonElement;
      await fireEvent.click(push);
      file.focus();
      await fireEvent.keyDown(file, { key: 's' });
      const dialog = await waitFor(() => {
        const found = container.querySelector<HTMLElement>('[role="dialog"]');
        if (!found?.textContent?.includes('The remote refused it')) throw new Error('no question');
        return found;
      });

      await waitFor(() => expect(entries[0]?.index).toBe('modified'));
      await new Promise((r) => setTimeout(r, 100));

      expect(dialog.isConnected).toBe(true);
      expect(dialog.contains(document.activeElement)).toBe(true);
    });

    it('leads with forcing a branch rebased after pushing, and Enter forces nothing', async () => {
      const { container } = await shell(refusedThenForced({ kind: 'ownOnly', commits: 2 }));
      const dialog = await refusal(container);

      expect(labels(dialog)).toEqual(['Force push', 'Pull and rebase', 'Pull and merge']);
      expect(dialog.textContent).toContain('rebased, amended or reset');
      await fireEvent.keyDown(window, { key: 'Enter' });
      expect(sent().map((a) => a.kind)).toEqual(['push']);

      const force = [...dialog.querySelectorAll('button')].find((b) => b.textContent?.trim() === 'Force push');
      await fireEvent.click(force as HTMLButtonElement);
      await waitFor(() => expect(sent().at(-1)).toEqual({ kind: 'forcePush', lease }));
      expect(invoke.mock.calls.find(([cmd]) => cmd === 'force_plan')?.[1]).toEqual({
        path: expect.any(String),
        remote: null,
        branch: null,
      });
    });

    it('leaves the history alone when Ctrl+Z is pressed with the question open', async () => {
      const { container } = await shell(refusedThenForced({ kind: 'ownOnly', commits: 2 }));
      const dialog = await refusal(container);
      const focused = document.activeElement ?? dialog;
      expect(dialog.contains(focused), 'the question has the focus').toBe(true);

      await fireEvent.keyDown(focused, { key: 'z', ctrlKey: true });
      await fireEvent.keyDown(focused, { key: 'ArrowDown' });

      await new Promise((r) => setTimeout(r, 50));
      expect(sent().map((a) => a.kind)).toEqual(['push']);
      expect(container.querySelector('[role="dialog"]')).toBe(dialog);
    });

    it('leaves the history alone when the focus has fallen out of the open question', async () => {
      // The guard asked where the key was pressed. A control removed under the focus, as
      // Remotes' "Remove" becoming "Really remove", drops it to the page, and Ctrl+Z then
      // undid behind the sheet.
      const { container } = await shell(refusedThenForced({ kind: 'ownOnly', commits: 2 }));
      const dialog = await refusal(container);
      (document.activeElement as HTMLElement | null)?.blur();

      await fireEvent.keyDown(document.body, { key: 'z', ctrlKey: true });

      await new Promise((r) => setTimeout(r, 50));
      expect(sent().map((a) => a.kind)).toEqual(['push']);
      expect(container.querySelector('[role="dialog"]')).toBe(dialog);
    });

    it('opens no palette beneath the question', async () => {
      // The palette sits under a question's scrim and took the focus there: a command chosen
      // from it ran behind the question, the undo among them.
      const { container } = await shell(refusedThenForced({ kind: 'ownOnly', commits: 2 }));
      const dialog = await refusal(container);

      await fireEvent.keyDown(document.activeElement ?? dialog, { key: 'p', ctrlKey: true });

      await new Promise((r) => setTimeout(r, 50));
      expect(container.querySelector('[aria-label="Command palette"]')).toBeNull();
    });

    it('leads with pulling when the commits it would replace are not shown to be this clones own', async () => {
      const { container } = await shell(refusedThenForced({ kind: 'unproven' }));
      const dialog = await refusal(container);

      expect(labels(dialog)).toEqual(['Pull and rebase', 'Pull and merge', 'Force push']);
    });

    it('asks nothing when the plan cannot be read', async () => {
      // The plan is also what says where the push went, so without it a pull could come from
      // anywhere.
      const { container } = await shell({
        ...refusedThenForced({ kind: 'unproven' }),
        force_plan: new Error('not a branch'),
      });
      const push = [...container.querySelectorAll('.actions button')].find(
        (b) => b.textContent?.trim() === 'Push',
      ) as HTMLButtonElement;
      await fireEvent.click(push);

      await toastSaying(container, 'push was rejected');
      await new Promise((r) => setTimeout(r, 30));
      expect(container.querySelector('[role="dialog"]')).toBeNull();
    });

    it('forces from the push menu on the plan it showed', async () => {
      const { container } = await shell(refusedThenForced({ kind: 'ownOnly', commits: 1 }));
      const caret = [...container.querySelectorAll('button.caret')].find(
        (b) => b.getAttribute('title') === 'Choose what to push',
      ) as HTMLButtonElement;
      await fireEvent.click(caret);
      const item = await waitFor(() => {
        const found = [...container.querySelectorAll('.menu .label')].find(
          (e) => e.textContent?.trim() === 'Force push this branch',
        );
        if (!found) throw new Error('no menu');
        return found;
      });
      await fireEvent.click(item.closest('button') as HTMLButtonElement);
      const dialog = await waitFor(() => {
        const d = container.querySelector('[role="dialog"]');
        if (!d?.textContent?.includes('Force push feature to origin?')) throw new Error('no question');
        return d as HTMLElement;
      });
      expect(dialog.textContent).toContain('the commit this branch no longer has');

      const force = [...dialog.querySelectorAll('button')].find((b) => b.textContent?.trim() === 'Force push');
      await fireEvent.click(force as HTMLButtonElement);
      await waitFor(() => expect(sent()).toEqual([{ kind: 'forcePush', lease }]));
    });

    /** Opens the push menu and picks its force. */
    async function forceFromTheMenu(container: HTMLElement) {
      const caret = [...container.querySelectorAll('button.caret')].find(
        (b) => b.getAttribute('title') === 'Choose what to push',
      ) as HTMLButtonElement;
      await fireEvent.click(caret);
      const item = await waitFor(() => {
        const found = [...container.querySelectorAll('.menu .label')].find(
          (e) => e.textContent?.trim() === 'Force push this branch',
        );
        if (!found) throw new Error('no menu');
        return found;
      });
      await fireEvent.click(item.closest('button') as HTMLButtonElement);
    }

    const toastSaying = (container: HTMLElement, text: string) =>
      waitFor(() => {
        const found = [...container.querySelectorAll('.toast')].find((t) => t.textContent?.includes(text));
        if (!found) throw new Error(`no toast saying ${text}`);
        return found as HTMLElement;
      });

    it('says why there is nothing to force from the menu', async () => {
      // Planned only where git's own push of the branch goes to the same name, once fetched:
      // "needs a branch checked out and a remote" was said with both in place.
      const { container } = await shell({ ...refusedThenForced({ kind: 'unproven' }), force_plan: null });
      await forceFromTheMenu(container);

      const toast = await toastSaying(container, 'Nothing to force push');
      expect(toast.textContent).toContain('branch of the same name');
      expect(sent()).toEqual([]);
    });

    const TOPIC_BEHIND = 'refs/heads/topic -> refs/heads/topic [rejected] (non-fast-forward)';
    /** `topic`, not checked out, and its tracking branch, on the first two rows. */
    const topicAndItsRemote = [
      {
        name: 'refs/heads/topic',
        short: 'topic',
        kind: { kind: 'local_branch' },
        target: frameOids[0] ?? 'a'.repeat(40),
        peeled: null,
        upstream: 'origin/topic',
        ahead: 1,
        behind: 1,
        row: 0,
      },
      {
        name: 'refs/remotes/origin/topic',
        short: 'origin/topic',
        kind: { kind: 'remote_branch', remote: 'origin' },
        target: frameOids[1] ?? 'c'.repeat(40),
        peeled: null,
        upstream: null,
        ahead: 0,
        behind: 0,
        row: 1,
      },
    ];
    const topicRefused = {
      repo_refs: topicAndItsRemote,
      force_plan: { lease: { ...lease, branch: 'topic' }, replaces: { kind: 'unproven' } },
      unpushed_merges: false,
      repo_action: (args: { action: { kind: string } }) =>
        args.action.kind === 'push'
          ? { what: 'push', conflicted: true, stopped: false, message: TOPIC_BEHIND }
          : { what: args.action.kind, conflicted: false, stopped: false, message: '' },
    };

    const pill = (container: HTMLElement, short: string) =>
      waitFor(() => {
        const found = [...container.querySelectorAll('button.pill')].find((b) =>
          b.getAttribute('title')?.startsWith(`${short}\n`),
        );
        if (!found) throw new Error(`no ${short} pill`);
        return found as HTMLElement;
      });

    it('pushes the branch dragged onto its own tracking branch, not the one checked out', async () => {
      const { container } = await shell(topicRefused);
      const transfer = { setData: () => undefined, getData: () => '', dropEffect: 'move', effectAllowed: 'all' };
      await fireEvent.dragStart(await pill(container, 'topic'), { dataTransfer: transfer });
      const target = await pill(container, 'origin/topic');
      await fireEvent.dragOver(target, { dataTransfer: transfer });
      await fireEvent.drop(target, { dataTransfer: transfer });

      await waitFor(() =>
        expect(sent()[0]).toEqual({
          kind: 'push',
          remote: 'origin',
          setUpstream: true,
          refspec: 'refs/heads/topic:refs/heads/topic',
          tags: false,
          forceWithLease: false,
          delete: false,
        }),
      );
    });

    it('offers no pull into the branch checked out when another branch was refused', async () => {
      // "Pull and rebase" was the Enter answer, and pulled origin's master into master while
      // topic stayed refused; its success took the notice down.
      const { container } = await shell(topicRefused);
      // The branch's push is offered once the remotes are read, which is last.
      await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'remote_list')).toBe(true));
      await new Promise((r) => setTimeout(r, 20));
      const dots = await waitFor(() => {
        const found = container.querySelector('[title="What can be done with topic"]');
        if (!found) throw new Error('no topic yet');
        return found as HTMLElement;
      });
      await fireEvent.click(dots);
      const item = await waitFor(() => {
        const found = [...container.querySelectorAll('.menu .label')].find(
          (e) => e.textContent?.trim() === 'Push topic to origin',
        );
        if (!found) throw new Error('no push item');
        return found.closest('button') as HTMLButtonElement;
      });
      await fireEvent.click(item);
      const dialog = await waitFor(() => {
        const d = container.querySelector('[role="dialog"]');
        if (!d?.textContent?.includes('The remote refused it')) throw new Error('no question');
        return d as HTMLElement;
      });

      expect(labels(dialog)).toEqual(['Force push']);
      await fireEvent.keyDown(window, { key: 'Enter' });
      await new Promise((r) => setTimeout(r, 30));
      expect(sent().map((a) => a.kind)).toEqual(['push']);
      // The branch the push named, not the refspec naming both its ends.
      expect(invoke.mock.calls.find(([cmd]) => cmd === 'force_plan')?.[1]).toEqual({
        path: expect.any(String),
        remote: 'origin',
        branch: 'topic',
      });
    });

    it("pushes the branch checked out to a remote's branch of its own name from the remote's menu", async () => {
      const { container } = await shell(topicRefused);
      await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'remote_list')).toBe(true));
      await fireEvent.click(container.querySelector('[title="Remotes"]') as HTMLElement);
      const dots = await waitFor(() => {
        const found = container.querySelector('[title="What can be done with origin"]');
        if (!found) throw new Error('no origin yet');
        return found as HTMLElement;
      });
      await fireEvent.click(dots);
      const item = await waitFor(() => {
        const found = [...container.querySelectorAll('.menu .label')].find(
          (e) => e.textContent?.trim() === 'Push master to origin',
        );
        if (!found) throw new Error('no push item');
        return found.closest('button') as HTMLButtonElement;
      });
      await fireEvent.click(item);

      await waitFor(() =>
        expect(sent()[0]).toEqual({
          kind: 'push',
          remote: 'origin',
          setUpstream: false,
          refspec: 'refs/heads/master:refs/heads/master',
          tags: false,
          forceWithLease: false,
          delete: false,
        }),
      );
    });

    it('asks nothing about the branch when only a tag sent with it was refused', async () => {
      const { container } = await shell({
        ...refusedThenForced({ kind: 'unproven' }),
        repo_action: {
          what: 'push',
          conflicted: true,
          stopped: false,
          message:
            'refs/heads/master -> refs/heads/master [up to date]\n' +
            'refs/tags/v1.0 -> refs/tags/v1.0 [rejected] (already exists)',
        },
      });
      const push = [...container.querySelectorAll('.actions button')].find(
        (b) => b.textContent?.trim() === 'Push',
      ) as HTMLButtonElement;
      await fireEvent.click(push);

      await toastSaying(container, 'push was rejected');
      await new Promise((r) => setTimeout(r, 30));
      expect(container.querySelector('[role="dialog"]')).toBeNull();
    });

    it('keeps the rejection up through a merge started and ended somewhere else', async () => {
      // A refused push comes back marked as conflicted, and was kept as the notice to take
      // down when a merge ends: one begun and aborted in the terminal took it with it.
      const { container } = await shell(refusedThenForced({ kind: 'unproven' }));
      const dialog = await refusal(container);
      await fireEvent.click(dialog.querySelector('button.cancel') as HTMLButtonElement);
      await toastSaying(container, 'push was rejected');
      await new Promise((r) => setTimeout(r, 30));
      const fetch = container.querySelector('[aria-label="Fetch"]') as HTMLButtonElement;

      wire({
        ...refusedThenForced({ kind: 'unproven' }),
        repo_operation: {
          state: 'merge',
          labels: { ours: 'master', theirs: 'side', swapped: false },
          progress: null,
          headName: 'master',
          stoppedAt: null,
          interactive: false,
          resumable: true,
        },
      });
      await fireEvent.click(fetch);
      await waitFor(() => expect(container.textContent).toContain('merge in progress'));
      wire({ ...refusedThenForced({ kind: 'unproven' }), repo_operation: null });
      await fireEvent.click(fetch);
      await waitFor(() => expect(container.textContent).not.toContain('merge in progress'));
      await new Promise((r) => setTimeout(r, 30));

      const rejected = [...container.querySelectorAll('.toast')].some((t) =>
        t.textContent?.includes('push was rejected'),
      );
      expect(rejected, 'the rejection is still up').toBe(true);
    });

    const choose = async (dialog: HTMLElement, label: string) => {
      const button = [...dialog.querySelectorAll('button')].find((b) => b.textContent?.trim() === label);
      await fireEvent.click(button as HTMLButtonElement);
    };

    it('pulls the branch it was pushed to, not the one it follows, and only into it', async () => {
      // feature follows origin/main and was pushed to origin/feature: the pull rebased it
      // onto main, and its success took the notice down. Named, the pull is refused where
      // a checkout the window has not seen yet put another branch under it.
      const { container } = await shell({ ...refusedThenForced({ kind: 'unproven' }), ...onFeature('origin/main') });
      await choose(await refusal(container), 'Pull and rebase');

      await waitFor(() =>
        expect(sent().at(-1)).toEqual({ kind: 'pull', remote: 'origin', mode: 'rebase', into: 'feature' }),
      );
    });

    it('asks nothing when the branch turned away is not the one checked out', async () => {
      // push.default=matching sent main too, and only main was refused.
      const { container } = await shell({
        ...refusedThenForced({ kind: 'unproven' }),
        repo_action: {
          what: 'push',
          conflicted: true,
          stopped: false,
          message:
            'refs/heads/feature -> refs/heads/feature [up to date]\n' +
            'refs/heads/main -> refs/heads/main [rejected] (non-fast-forward)',
        },
      });
      const push = [...container.querySelectorAll('.actions button')].find(
        (b) => b.textContent?.trim() === 'Push',
      ) as HTMLButtonElement;
      await fireEvent.click(push);

      await toastSaying(container, 'push was rejected');
      await new Promise((r) => setTimeout(r, 30));
      expect(container.querySelector('[role="dialog"]')).toBeNull();
    });

    it('keeps the rejection up when the pull from the question stops on conflicts', async () => {
      let pulled = false;
      const clean = answers().repo_operation as Record<string, unknown>;
      const { container } = await shell({
        ...refusedThenForced({ kind: 'unproven' }),
        repo_action: (args: { action: { kind: string } }) => {
          if (args.action.kind === 'push') {
            return { what: 'push', conflicted: true, stopped: false, message: BEHIND };
          }
          pulled = true;
          return { what: 'pull', conflicted: true, stopped: true, message: 'CONFLICT (content): Merge conflict in a.txt' };
        },
        repo_operation: () => (pulled ? { ...clean, state: 'rebase' } : clean),
      });
      await choose(await refusal(container), 'Pull and rebase');

      await waitFor(() => expect(sent().at(-1)).toMatchObject({ kind: 'pull' }));
      await new Promise((r) => setTimeout(r, 50));
      const rejected = [...container.querySelectorAll('.toast')].some((t) =>
        t.textContent?.includes('push was rejected'),
      );
      expect(rejected, 'the rejection is still up').toBe(true);
    });

    it('opens no request from a branch whose push was refused, though the remote has its name', async () => {
      // The question's pull fetched origin/topic, and the request opened from the remote's
      // branch without the commits it was meant to carry.
      let pushed = false;
      const branch = (name: string, short: string, kind: Record<string, string>, row: number) => ({
        name,
        short,
        kind,
        target: frameOids[row] ?? 'd'.repeat(40),
        peeled: null,
        upstream: null,
        ahead: 0,
        behind: 0,
        row,
      });
      const topic = branch('refs/heads/topic', 'topic', { kind: 'local_branch' }, 2);
      const theirs = branch('refs/remotes/origin/topic', 'origin/topic', { kind: 'remote_branch', remote: 'origin' }, 3);
      const { container } = await shell({
        hosting_status: {
          host: { kind: 'github', origin: 'https://github.com', owner: 'ada', repo: 'notes' },
          detail: null,
          token: 'shared',
        },
        repo_refs: () => [...masterFollowsOrigin(), topic, ...(pushed ? [theirs] : [])],
        repo_action: () => {
          pushed = true;
          return {
            what: 'push',
            conflicted: true,
            stopped: false,
            message: 'refs/heads/topic -> refs/heads/topic [rejected] (fetch first)',
          };
        },
        force_plan: null,
        unpushed_merges: false,
        hosting_create: { number: 1, title: 'topic', url: '', state: 'open', author: '', draft: false },
      });
      await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'remote_list')).toBe(true));
      await new Promise((r) => setTimeout(r, 20));
      const dots = await waitFor(() => {
        const found = container.querySelector('[title="What can be done with topic"]');
        if (!found) throw new Error('no topic yet');
        return found as HTMLElement;
      });
      await fireEvent.click(dots);
      const open = await waitFor(() => {
        const found = [...container.querySelectorAll('.menu .label')].find(
          (e) => e.textContent?.trim() === 'Open a pull request from topic',
        );
        if (!found) throw new Error('no request item');
        return found.closest('button') as HTMLButtonElement;
      });
      await fireEvent.click(open);
      const go = await waitFor(() => {
        const found = container.querySelector('button.go');
        if (!found) throw new Error('no form');
        return found as HTMLButtonElement;
      });
      await fireEvent.click(go);

      await waitFor(() => expect(container.textContent).toContain('topic was not pushed to origin'));
      expect(invoke.mock.calls.some(([cmd]) => cmd === 'hosting_create')).toBe(false);
    });

    it('opens no request from a branch the host refused and another push URL took', async () => {
      // git pushes to every push URL, and files the remote branch as the branch here once any
      // of them takes it: the host turned it away, and the request opened from the host's own.
      let pushed = false;
      const branch = (name: string, short: string, kind: Record<string, string>, row: number) => ({
        name,
        short,
        kind,
        target: frameOids[row] ?? 'd'.repeat(40),
        peeled: null,
        upstream: null,
        ahead: 0,
        behind: 0,
        row,
      });
      const { container } = await shell({
        hosting_status: {
          host: { kind: 'github', origin: 'https://github.com', owner: 'ada', repo: 'notes' },
          detail: null,
          token: 'shared',
        },
        remote_list: [
          {
            name: 'origin',
            fetchUrl: '/srv/origin.git',
            pushUrls: ['/srv/origin.git', '/srv/backup.git'],
            pushesWhereItFetches: false,
          },
        ],
        repo_refs: () => [
          ...masterFollowsOrigin(),
          branch('refs/heads/topic', 'topic', { kind: 'local_branch' }, 2),
          branch('refs/remotes/origin/topic', 'origin/topic', { kind: 'remote_branch', remote: 'origin' }, pushed ? 2 : 4),
        ],
        repo_action: () => {
          pushed = true;
          return {
            what: 'push',
            conflicted: true,
            stopped: false,
            message:
              'refs/heads/topic -> refs/heads/topic [rejected] (fetch first)\n' +
              'refs/heads/topic -> refs/heads/topic [new branch]',
          };
        },
        force_plan: null,
        unpushed_merges: false,
        hosting_create: { number: 1, title: 'topic', url: '', state: 'open', author: '', draft: false },
      });
      await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'remote_list')).toBe(true));
      await new Promise((r) => setTimeout(r, 20));
      const dots = await waitFor(() => {
        const found = container.querySelector('[title="What can be done with topic"]');
        if (!found) throw new Error('no topic yet');
        return found as HTMLElement;
      });
      await fireEvent.click(dots);
      const open = await waitFor(() => {
        const found = [...container.querySelectorAll('.menu .label')].find(
          (e) => e.textContent?.trim() === 'Open a pull request from topic',
        );
        if (!found) throw new Error('no request item');
        return found.closest('button') as HTMLButtonElement;
      });
      await fireEvent.click(open);
      const go = await waitFor(() => {
        const found = container.querySelector('button.go');
        if (!found) throw new Error('no form');
        return found as HTMLButtonElement;
      });
      await fireEvent.click(go);

      await waitFor(() => expect(container.textContent).toContain('topic was not pushed to origin'));
      expect(invoke.mock.calls.some(([cmd]) => cmd === 'hosting_create')).toBe(false);
      // Asked again, it pushes again, rather than reading the remote branch as the host's.
      await fireEvent.click(go);
      await waitFor(() => expect(invoke.mock.calls.filter(([cmd]) => cmd === 'repo_action')).toHaveLength(2));
      await new Promise((r) => setTimeout(r, 50));
      expect(invoke.mock.calls.some(([cmd]) => cmd === 'hosting_create')).toBe(false);
    });

    it('opens a request from a branch the one push URL took, though it is not the fetch URL', async () => {
      // Fetched over https and pushed over ssh: git files the branch as pushed only once that
      // one URL takes it. Taken for holding nothing, the request pushed again each time, and a
      // teammate's commit on the branch since turned it away as not pushed.
      const branch = (name: string, short: string, kind: Record<string, string>) => ({
        name,
        short,
        kind,
        target: frameOids[2] ?? 'd'.repeat(40),
        peeled: null,
        upstream: null,
        ahead: 0,
        behind: 0,
        row: 2,
      });
      const { container } = await shell({
        hosting_status: {
          host: { kind: 'github', origin: 'https://github.com', owner: 'ada', repo: 'notes' },
          detail: null,
          token: 'shared',
        },
        remote_list: [
          {
            name: 'origin',
            fetchUrl: 'https://github.com/ada/notes.git',
            pushUrls: ['git@github.com:ada/notes.git'],
            pushesWhereItFetches: false,
          },
        ],
        repo_refs: () => [
          ...masterFollowsOrigin(),
          branch('refs/heads/topic', 'topic', { kind: 'local_branch' }),
          branch('refs/remotes/origin/topic', 'origin/topic', { kind: 'remote_branch', remote: 'origin' }),
        ],
        repo_action: { what: 'push', conflicted: false, stopped: false, message: '' },
        force_plan: null,
        unpushed_merges: false,
        hosting_create: { number: 1, title: 'topic', url: '', state: 'open', author: '', draft: false },
      });
      await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'remote_list')).toBe(true));
      await new Promise((r) => setTimeout(r, 20));
      const dots = await waitFor(() => {
        const found = container.querySelector('[title="What can be done with topic"]');
        if (!found) throw new Error('no topic yet');
        return found as HTMLElement;
      });
      await fireEvent.click(dots);
      const open = await waitFor(() => {
        const found = [...container.querySelectorAll('.menu .label')].find(
          (e) => e.textContent?.trim() === 'Open a pull request from topic',
        );
        if (!found) throw new Error('no request item');
        return found.closest('button') as HTMLButtonElement;
      });
      await fireEvent.click(open);
      const go = await waitFor(() => {
        const found = container.querySelector('button.go');
        if (!found) throw new Error('no form');
        return found as HTMLButtonElement;
      });
      await fireEvent.click(go);

      await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'hosting_create')).toBe(true));
      expect(invoke.mock.calls.filter(([cmd]) => cmd === 'repo_action')).toEqual([]);
    });

    it('pushes first where a push URL was added in a terminal since the tab opened', async () => {
      // Read once, as the tab opened: a backup push URL added since took the push the host
      // turned away, git filed the branch as pushed, and the request opened from the host's
      // own branch of that name, a teammate's.
      const branch = (name: string, short: string, kind: Record<string, string>) => ({
        name,
        short,
        kind,
        target: frameOids[2] ?? 'd'.repeat(40),
        peeled: null,
        upstream: null,
        ahead: 0,
        behind: 0,
        row: 2,
      });
      const origin = (pushUrls: string[]) => ({
        name: 'origin',
        fetchUrl: 'git@github.com:ada/notes.git',
        pushUrls,
        pushesWhereItFetches: pushUrls.length === 0,
      });
      let reads = 0;
      const { container } = await shell({
        hosting_status: {
          host: { kind: 'github', origin: 'https://github.com', owner: 'ada', repo: 'notes' },
          detail: null,
          token: 'shared',
        },
        remote_list: () => {
          reads += 1;
          return reads === 1 ? [origin([])] : [origin(['git@github.com:ada/notes.git', '/backup/notes.git'])];
        },
        repo_refs: () => [
          ...masterFollowsOrigin(),
          branch('refs/heads/topic', 'topic', { kind: 'local_branch' }),
          branch('refs/remotes/origin/topic', 'origin/topic', { kind: 'remote_branch', remote: 'origin' }),
        ],
        repo_action: { what: 'push', conflicted: false, stopped: false, message: '' },
        force_plan: null,
        unpushed_merges: false,
        hosting_create: { number: 1, title: 'topic', url: '', state: 'open', author: '', draft: false },
      });
      await waitFor(() => expect(reads).toBe(1));
      await new Promise((r) => setTimeout(r, 20));
      const dots = await waitFor(() => {
        const found = container.querySelector('[title="What can be done with topic"]');
        if (!found) throw new Error('no topic yet');
        return found as HTMLElement;
      });
      await fireEvent.click(dots);
      const open = await waitFor(() => {
        const found = [...container.querySelectorAll('.menu .label')].find(
          (e) => e.textContent?.trim() === 'Open a pull request from topic',
        );
        if (!found) throw new Error('no request item');
        return found.closest('button') as HTMLButtonElement;
      });
      await fireEvent.click(open);
      const go = await waitFor(() => {
        const found = container.querySelector('button.go');
        if (!found) throw new Error('no form');
        return found as HTMLButtonElement;
      });
      await fireEvent.click(go);

      await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'hosting_create')).toBe(true));
      const pushed = invoke.mock.calls.filter(([cmd]) => cmd === 'repo_action').map(([, args]) => args as { action: { kind: string } });
      expect(pushed.map((args) => args.action.kind)).toEqual(['push']);
    });

    it('opens the request once its push lands, though no remote branch is filed for it', async () => {
      // A shallow or single-branch clone fetches main alone: the pushed topic gets no
      // origin/topic, and the form said it was not pushed, every time.
      const topic = {
        name: 'refs/heads/topic',
        short: 'topic',
        kind: { kind: 'local_branch' },
        target: frameOids[2] ?? 'd'.repeat(40),
        peeled: null,
        upstream: null,
        ahead: 0,
        behind: 0,
        row: 2,
      };
      const { container } = await shell({
        hosting_status: {
          host: { kind: 'github', origin: 'https://github.com', owner: 'ada', repo: 'notes' },
          detail: null,
          token: 'shared',
        },
        repo_refs: () => [...masterFollowsOrigin(), topic],
        repo_action: {
          what: 'push',
          conflicted: false,
          stopped: false,
          message: 'refs/heads/topic -> refs/heads/topic [new branch]',
        },
        hosting_create: { number: 1, title: 'topic', url: '', state: 'open', author: '', draft: false },
      });
      await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'remote_list')).toBe(true));
      await new Promise((r) => setTimeout(r, 20));
      const dots = await waitFor(() => {
        const found = container.querySelector('[title="What can be done with topic"]');
        if (!found) throw new Error('no topic yet');
        return found as HTMLElement;
      });
      await fireEvent.click(dots);
      const open = await waitFor(() => {
        const found = [...container.querySelectorAll('.menu .label')].find(
          (e) => e.textContent?.trim() === 'Open a pull request from topic',
        );
        if (!found) throw new Error('no request item');
        return found.closest('button') as HTMLButtonElement;
      });
      await fireEvent.click(open);
      const go = await waitFor(() => {
        const found = container.querySelector('button.go');
        if (!found) throw new Error('no form');
        return found as HTMLButtonElement;
      });
      await fireEvent.click(go);

      await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'hosting_create')).toBe(true));
      expect(container.textContent).not.toContain('topic was not pushed to origin');
      // Named at one end, git sent it where its mappings said, `master` under
      // `push.default=upstream`, and the request opened from a `topic` it never reached.
      const push = invoke.mock.calls.find(
        ([cmd, args]) => cmd === 'repo_action' && (args as { action: { kind: string } }).action.kind === 'push',
      );
      expect((push?.[1] as { action: { refspec: string } }).action.refspec).toBe('refs/heads/topic:refs/heads/topic');
    });

    it('says what went wrong when the force cannot be read', async () => {
      const { container } = await shell({
        ...refusedThenForced({ kind: 'unproven' }),
        force_plan: new Error('fatal: bad object'),
      });
      await forceFromTheMenu(container);

      const toast = await toastSaying(container, 'Could not read what a force would replace');
      expect(toast.textContent).toContain('bad object');
      expect(sent()).toEqual([]);
    });
    const rejectionUp = (container: HTMLElement) =>
      [...container.querySelectorAll('.toast')].some((t) => t.textContent?.includes('push was rejected'));

    it('pulls nothing into a branch checked out while the question was open', async () => {
      // main was checked out in the terminal with the question up; Enter rebased main onto
      // origin/main and took feature's notice down.
      let head = 'feature';
      const base = onFeature();
      const { container } = await shell({
        ...refusedThenForced({ kind: 'unproven' }),
        open_repo: () => ({ ...base.open_repo, head: { kind: 'branch', name: head } }),
      });
      const dialog = await refusal(container);
      head = 'main';
      listeners.get('repo://changed')?.({
        payload: { refs: true, index: false, worktree: false, ops: false, graph: false },
      });
      await waitFor(() => expect(invoke.mock.calls.filter(([cmd]) => cmd === 'open_repo').length).toBeGreaterThan(1));
      await new Promise((r) => setTimeout(r, 30));

      await choose(dialog, 'Pull and rebase');

      await new Promise((r) => setTimeout(r, 50));
      expect(sent().map((a) => a.kind)).toEqual(['push']);
      expect(rejectionUp(container), 'the rejection is still up').toBe(true);
    });

    it('asks nothing when the push went where no plan could be made', async () => {
      // A fork: main follows upstream/main and the push went to origin. The pull came from
      // upstream, brought nothing, and took the notice down.
      const { container } = await shell({
        ...refusedThenForced({ kind: 'unproven' }),
        ...onFeature('upstream/feature'),
        force_plan: null,
      });
      const push = [...container.querySelectorAll('.actions button')].find(
        (b) => b.textContent?.trim() === 'Push',
      ) as HTMLButtonElement;
      await fireEvent.click(push);

      await toastSaying(container, 'push was rejected');
      await new Promise((r) => setTimeout(r, 30));
      expect(container.querySelector('[role="dialog"]')).toBeNull();
    });

    it('asks nothing about a branch a hook turned away', async () => {
      // "The remote has commits this branch does not", with a pull on Enter, for a branch the
      // remote declined for its own reasons.
      const { container } = await shell({
        ...refusedThenForced({ kind: 'unproven' }),
        repo_action: {
          what: 'push',
          conflicted: true,
          stopped: false,
          message:
            'refs/heads/feature -> refs/heads/feature [remote rejected] (pre-receive hook declined)\n' +
            'refs/tags/v1 -> refs/tags/v1 [rejected] (already exists)',
        },
      });
      const push = [...container.querySelectorAll('.actions button')].find(
        (b) => b.textContent?.trim() === 'Push',
      ) as HTMLButtonElement;
      await fireEvent.click(push);

      await toastSaying(container, 'push was rejected');
      await new Promise((r) => setTimeout(r, 30));
      expect(container.querySelector('[role="dialog"]')).toBeNull();
    });

    /** The question's force answered with `forced`, and the refs as they are after it. */
    function forcedFromTheQuestion(landed: boolean) {
      let forced = false;
      const base = onFeature();
      const [local, tracking] = base.repo_refs;
      if (local === undefined || tracking === undefined) throw new Error('feature and its tracking branch');
      return {
        ...refusedThenForced({ kind: 'ownOnly', commits: 1 }),
        repo_refs: () => [local, forced && landed ? { ...tracking, target: local.target } : tracking],
        repo_action: (args: { action: { kind: string } }) => {
          if (args.action.kind === 'push') return { what: 'push', conflicted: true, stopped: false, message: BEHIND };
          forced = true;
          return landed
            ? { what: 'force push feature', conflicted: false, stopped: false, message: '' }
            : {
                what: 'force push feature',
                conflicted: true,
                stopped: false,
                message: 'refs/heads/feature -> refs/heads/feature [rejected] (stale info)',
              };
        },
      };
    }

    it('closes a menu left open when the refusal is asked', async () => {
      // The menu drew over the question and took its keys: Escape there put the question away
      // unseen, and Enter on the menu's item answered the question too.
      const { container } = await shell({
        ...refusedThenForced({ kind: 'unproven' }),
        repo_action: () =>
          new Promise((resolve) =>
            setTimeout(() => resolve({ what: 'push', conflicted: true, stopped: false, message: BEHIND }), 60),
          ),
      });
      const push = [...container.querySelectorAll('.actions button')].find(
        (b) => b.textContent?.trim() === 'Push',
      ) as HTMLButtonElement;
      await fireEvent.click(push);
      const pill = await waitFor(() => {
        const found = container.querySelector('button.pill');
        if (!found) throw new Error('no pill');
        return found as HTMLElement;
      });
      await fireEvent.contextMenu(pill);
      await waitFor(() => expect(container.querySelector('.menu')).not.toBeNull());

      await waitFor(() => {
        const d = container.querySelector('[role="dialog"]');
        if (!d?.textContent?.includes('The remote refused it')) throw new Error('no question');
      });
      expect(container.querySelector('.menu')).toBeNull();
    });

    it('takes no space typed into the window as the refusal arrives', async () => {
      // The question took the focus from wherever the typing was going, onto "Pull and
      // rebase", and the next space pressed it: a pull nobody asked for.
      const { container } = await shell({
        ...refusedThenForced({ kind: 'unproven' }),
        repo_action: () =>
          new Promise((resolve) =>
            setTimeout(() => resolve({ what: 'push', conflicted: true, stopped: false, message: BEHIND }), 60),
          ),
      });
      const push = [...container.querySelectorAll('.actions button')].find(
        (b) => b.textContent?.trim() === 'Push',
      ) as HTMLButtonElement;
      await fireEvent.click(push);
      await new Promise((r) => setTimeout(r, 40));
      await fireEvent.keyDown(document.body, { key: 'Shift' });

      const dialog = await waitFor(() => {
        const d = container.querySelector('[role="dialog"]');
        if (!d?.textContent?.includes('The remote refused it')) throw new Error('no question');
        return d as HTMLElement;
      });
      expect(document.activeElement, 'no button of its own takes the typing').toBe(dialog);
      await fireEvent.keyDown(dialog, { key: ' ' });
      await fireEvent.keyDown(dialog, { key: 'Enter' });
      await new Promise((r) => setTimeout(r, 30));

      expect(sent().some((a) => a.kind === 'pull')).toBe(false);
      expect(container.querySelector('[role="dialog"]')?.textContent).toContain('The remote refused it');
    });

    it('starts a question asked over another on its own Enter answer', async () => {
      // The first question's dialog stayed, focus and all: Enter on the second, which leads
      // with merging, rebased.
      let merges = false;
      const { container } = await shell({
        ...refusedThenForced({ kind: 'unproven' }),
        unpushed_merges: () => merges,
      });
      const first = await refusal(container);
      expect(labels(first)[0]).toBe('Pull and rebase');
      merges = true;
      await refusal(container);

      const second = await waitFor(() => {
        const d = container.querySelector('[role="dialog"]') as HTMLElement;
        expect(labels(d)[0]).toBe('Pull and merge');
        return d;
      });
      expect(document.activeElement, 'on the new question, none of its buttons').toBe(second);
      await new Promise((r) => setTimeout(r, 600));
      await fireEvent.keyDown(second, { key: 'Enter' });
      await waitFor(() => expect(sent()).toContainEqual(expect.objectContaining({ kind: 'pull', mode: 'merge' })));
    });

    it('keeps the rejection up when the force from the question is refused as stale', async () => {
      const { container } = await shell(forcedFromTheQuestion(false));
      await choose(await refusal(container), 'Force push');

      await waitFor(() => expect(sent().at(-1)).toEqual({ kind: 'forcePush', lease }));
      await new Promise((r) => setTimeout(r, 50));
      expect(rejectionUp(container), 'the rejection is still up').toBe(true);
    });

    // "Replace v1" turned away again, by a hook or as stale, took the first notice down while
    // the remote kept its own v1.
    for (const landed of [true, false]) {
      it(`${landed ? 'takes down' : 'keeps'} a tag's rejection when replacing it ${landed ? 'lands' : 'is turned away'}`, async () => {
        const { container } = await shell({
          repo_refs: [
            {
              name: 'refs/tags/v1',
              short: 'v1',
              kind: { kind: 'tag' },
              target: frameOids[0] ?? 'e'.repeat(40),
              peeled: null,
              upstream: null,
              ahead: 0,
              behind: 0,
              row: 0,
            },
          ],
          repo_action: (args: { action: { kind: string; forceWithLease?: boolean } }) => {
            if (args.action.forceWithLease !== true) {
              return {
                what: 'push',
                conflicted: true,
                stopped: false,
                message: 'refs/tags/v1 -> refs/tags/v1 [rejected] (already exists)',
              };
            }
            return landed
              ? { what: 'push', conflicted: false, stopped: false, message: '' }
              : {
                  what: 'push',
                  conflicted: true,
                  stopped: false,
                  message: 'refs/tags/v1 -> refs/tags/v1 [remote rejected] (pre-receive hook declined)',
                };
          },
        });
        await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'remote_list')).toBe(true));
        const pill = await waitFor(() => {
          const found = [...container.querySelectorAll('button.pill')].find((b) =>
            b.getAttribute('title')?.startsWith('v1\n'),
          );
          if (!found) throw new Error('no v1 pill');
          return found as HTMLElement;
        });
        await fireEvent.contextMenu(pill);
        const item = await waitFor(() => {
          const found = [...container.querySelectorAll('.menu .label')].find(
            (e) => e.textContent?.trim() === 'Push v1 to origin',
          );
          if (!found) throw new Error('no push item');
          return found.closest('button') as HTMLButtonElement;
        });
        await fireEvent.click(item);
        const question = await waitFor(() => {
          const d = container.querySelector('[role="dialog"]');
          if (!d?.textContent?.includes('The remote refused it')) throw new Error('no question');
          return d as HTMLElement;
        });
        await choose(question, 'Replace v1 on the remote');

        await waitFor(() => expect(sent()).toHaveLength(2));
        await new Promise((r) => setTimeout(r, 50));
        const first = [...container.querySelectorAll('.toast')].some((t) =>
          t.textContent?.includes('already exists'),
        );
        expect(first).toBe(!landed);
      });
    }

    it('takes the rejection down once the force from the question lands', async () => {
      const { container } = await shell(forcedFromTheQuestion(true));
      await choose(await refusal(container), 'Force push');

      await waitFor(() => expect(rejectionUp(container), 'the rejection is down').toBe(false));
    });

    it('pushes again from the request form when the remote has its name but not its commits', async () => {
      // The question's pull fetched origin/topic, the teammate's, and rebased topic onto it;
      // the second Create sent no push and opened the request from the teammate's branch.
      let pulled = false;
      const branch = (name: string, short: string, kind: Record<string, string>, row: number) => ({
        name,
        short,
        kind,
        target: frameOids[row] ?? 'd'.repeat(40),
        peeled: null,
        upstream: null,
        ahead: 0,
        behind: 0,
        row,
      });
      const topic = (row: number) => branch('refs/heads/topic', 'topic', { kind: 'local_branch' }, row);
      const theirs = branch('refs/remotes/origin/topic', 'origin/topic', { kind: 'remote_branch', remote: 'origin' }, 1);
      const base = onFeature();
      const { container } = await shell({
        open_repo: { ...base.open_repo, head: { kind: 'branch', name: 'topic' } },
        hosting_status: {
          host: { kind: 'github', origin: 'https://github.com', owner: 'ada', repo: 'notes' },
          detail: null,
          token: 'shared',
        },
        repo_refs: () => [...masterFollowsOrigin(), topic(pulled ? 0 : 2), ...(pulled ? [theirs] : [])],
        repo_action: (args: { action: { kind: string } }) => {
          if (args.action.kind === 'push') {
            return {
              what: 'push',
              conflicted: true,
              stopped: false,
              message: 'refs/heads/topic -> refs/heads/topic [rejected] (fetch first)',
            };
          }
          pulled = true;
          return { what: 'pull', conflicted: false, stopped: false, message: '' };
        },
        force_plan: { lease: { ...lease, branch: 'topic', expect: null }, replaces: { kind: 'unproven' } },
        unpushed_merges: false,
        hosting_create: { number: 1, title: 'topic', url: '', state: 'open', author: '', draft: false },
      });
      await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'remote_list')).toBe(true));
      await new Promise((r) => setTimeout(r, 20));
      const dots = await waitFor(() => {
        const found = container.querySelector('[title="What can be done with topic"]');
        if (!found) throw new Error('no topic yet');
        return found as HTMLElement;
      });
      await fireEvent.click(dots);
      const open = await waitFor(() => {
        const found = [...container.querySelectorAll('.menu .label')].find(
          (e) => e.textContent?.trim() === 'Open a pull request from topic',
        );
        if (!found) throw new Error('no request item');
        return found.closest('button') as HTMLButtonElement;
      });
      await fireEvent.click(open);
      const go = await waitFor(() => {
        const found = container.querySelector('button.go');
        if (!found) throw new Error('no form');
        return found as HTMLButtonElement;
      });
      await fireEvent.click(go);
      const question = await waitFor(() => {
        const d = [...container.querySelectorAll('[role="dialog"]')].find((x) =>
          x.textContent?.includes('The remote refused it'),
        );
        if (!d) throw new Error('no question');
        return d as HTMLElement;
      });
      await choose(question, 'Pull and rebase');
      await waitFor(() => expect(container.textContent).toContain('topic was not pushed to origin'));
      await new Promise((r) => setTimeout(r, 30));

      await fireEvent.click(container.querySelector('button.go') as HTMLButtonElement);

      await waitFor(() => expect(sent().filter((a) => a.kind === 'push')).toHaveLength(2));
      await new Promise((r) => setTimeout(r, 30));
      expect(invoke.mock.calls.some(([cmd]) => cmd === 'hosting_create')).toBe(false);
    });

    /** Branches on the first rows, which are the ones laid out; master, checked out, below. */
    function pills(...more: [string, string, string | null][]) {
      const at = (name: string, short: string, kind: Record<string, string>, row: number) => ({
        name,
        short,
        kind,
        target: frameOids[row] ?? 'e'.repeat(40),
        peeled: null,
        upstream: null,
        ahead: 0,
        behind: 0,
        row,
      });
      return {
        repo_refs: [
          ...more.map(([name, short, remote], i) =>
            at(name, short, remote === null ? { kind: 'local_branch' } : { kind: 'remote_branch', remote }, i),
          ),
          at('refs/heads/master', 'master', { kind: 'local_branch' }, 4),
        ],
        repo_action: { what: 'push', conflicted: false, stopped: false, message: '' },
      };
    }

    async function drag(container: HTMLElement, from: string, to: string) {
      const pill = (short: string) =>
        waitFor(() => {
          const found = [...container.querySelectorAll('button.pill')].find((b) =>
            b.getAttribute('title')?.startsWith(`${short}\n`),
          );
          if (!found) throw new Error(`no ${short} pill`);
          return found as HTMLElement;
        });
      const transfer = { setData: () => undefined, getData: () => '', dropEffect: 'move', effectAllowed: 'all' };
      const source = await pill(from);
      await pill(to);
      await fireEvent.dragStart(source, { dataTransfer: transfer });
      const target = await pill(to);
      await fireEvent.dragOver(target, { dataTransfer: transfer });
      await fireEvent.drop(target, { dataTransfer: transfer });
    }

    // origin fetches upstream's repository and pushes to a fork: the pull read upstream, brought
    // nothing the fork had, and took the notice down.
    // Pushing to the fork and to origin as well, git pushes to both, and the fork turned it
    // away: only the last push URL was read, and that one was origin's. Its one URL rewritten
    // for pushing, ssh for https, is where it fetches from, and was read as a fork.
    for (const [pushUrls, asked] of [
      [['/srv/origin.git'], true],
      [['/srv/fork.git'], false],
      [['/srv/fork.git', '/srv/origin.git'], false],
      [['ssh://git@example.com/origin.git'], true],
    ] as const) {
      it(`${asked ? 'offers' : 'offers no'} pull for a dropped branch refused pushing to ${pushUrls.join(' and ')}`, async () => {
        const { container } = await shell({
          ...onFeature(),
          ...pills(
            ['refs/heads/feature', 'feature', null],
            ['refs/remotes/origin/feature', 'origin/feature', 'origin'],
          ),
          remote_list: [
            { name: 'origin', fetchUrl: '/srv/origin.git', pushUrls, pushesWhereItFetches: asked },
          ],
          force_plan: null,
          unpushed_merges: false,
          repo_action: {
            what: 'push',
            conflicted: true,
            stopped: false,
            message: 'refs/heads/feature -> refs/heads/feature [rejected] (fetch first)',
          },
        });
        await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'remote_list')).toBe(true));
        await drag(container, 'feature', 'origin/feature');

        await waitFor(() => expect(sent().map((a) => a.kind)).toEqual(['push']));
        await new Promise((r) => setTimeout(r, 50));
        const question = [...container.querySelectorAll('[role="dialog"]')].some((d) =>
          d.textContent?.includes('The remote refused it'),
        );
        expect(question).toBe(asked);
      });
    }

    it('reads where the remote pushes when the push is refused, not when the window opened', async () => {
      // `git remote set-url --push` in the terminal since: the list read at open said the
      // remote pushed where it fetched from, and a pull was offered from where it no longer did.
      let [pushUrls, pushesWhereItFetches] = [['/srv/origin.git'], true];
      const { container } = await shell({
        ...onFeature(),
        ...pills(
          ['refs/heads/feature', 'feature', null],
          ['refs/remotes/origin/feature', 'origin/feature', 'origin'],
        ),
        remote_list: () => [
          { name: 'origin', fetchUrl: '/srv/origin.git', pushUrls, pushesWhereItFetches },
        ],
        force_plan: null,
        unpushed_merges: false,
        repo_action: {
          what: 'push',
          conflicted: true,
          stopped: false,
          message: 'refs/heads/feature -> refs/heads/feature [rejected] (fetch first)',
        },
      });
      await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'remote_list')).toBe(true));
      [pushUrls, pushesWhereItFetches] = [['/srv/fork.git'], false];

      await drag(container, 'feature', 'origin/feature');
      await waitFor(() => expect(sent().map((a) => a.kind)).toEqual(['push']));
      await new Promise((r) => setTimeout(r, 50));

      const question = [...container.querySelectorAll('[role="dialog"]')].some((d) =>
        d.textContent?.includes('The remote refused it'),
      );
      expect(question).toBe(false);
    });

    it('pushes a branch with a slash dropped onto its own remote branch', async () => {
      const { container } = await shell(
        pills(
          ['refs/heads/fix/login', 'fix/login', null],
          ['refs/remotes/origin/fix/login', 'origin/fix/login', 'origin'],
        ),
      );
      await drag(container, 'fix/login', 'origin/fix/login');

      await waitFor(() =>
        expect(sent()).toEqual([
          expect.objectContaining({
            kind: 'push',
            remote: 'origin',
            refspec: 'refs/heads/fix/login:refs/heads/fix/login',
          }),
        ]),
      );
    });

    it('pulls from the remote branch dropped onto its own branch, not from what that follows', async () => {
      const { container } = await shell(
        pills(['refs/heads/feature', 'feature', null], ['refs/remotes/origin/feature', 'origin/feature', 'origin']),
      );
      await drag(container, 'origin/feature', 'feature');

      // Named, so a branch checked out in the terminal before the window saw it is not the
      // one pulled into: the app refuses a pull whose branch is not checked out.
      await waitFor(() =>
        expect(sent().at(-1)).toEqual({ kind: 'pull', remote: 'origin', mode: 'ffOnly', into: 'feature' }),
      );
    });

    it('pushes nothing when a branch is dropped onto a remote branch of its last part', async () => {
      // wip/login onto origin/login made origin/wip/login, a branch nobody dropped it on.
      const { container } = await shell(
        pills(['refs/heads/wip/login', 'wip/login', null], ['refs/remotes/origin/login', 'origin/login', 'origin']),
      );
      await drag(container, 'wip/login', 'origin/login');

      await waitFor(() => expect(container.textContent).toContain('Nothing brought into origin/login'));
      expect(sent()).toEqual([]);
    });

  });

  it('closes the search bar on Escape, wherever the focus went', async () => {
    // Escape was bound to the search field alone, so clicking a result — which is the whole
    // point of the bar — left no way to dismiss it but finding the small button.
    const { container } = await shell();
    await fireEvent.keyDown(window, { key: 'f', ctrlKey: true });
    await waitFor(() => {
      if (!container.querySelector('.find input')) throw new Error('no search bar');
    });

    (container.querySelector('li.row button.hit') as HTMLButtonElement | null)?.click();
    await fireEvent.keyDown(window, { key: 'Escape' });
    await waitFor(() => {
      if (container.querySelector('.find input')) throw new Error('the bar is still up');
    });
  });

  it('asks about the host when a repository opens', async () => {
    // Not awaited during open — a slow or unreachable host must not hold up the window — so
    // the only thing that says it happened is that the call was made at all.
    await shell();
    await waitFor(() => {
      const asked = invoke.mock.calls.some(([cmd]) => cmd === 'hosting_status');
      if (!asked) throw new Error('never asked about the host');
    });
  });

  it('shows the merge tool instead of the graph when a merge has stopped', async () => {
    const { container } = await shell({
      repo_operation: {
        state: 'merge',
        labels: { ours: 'master', theirs: 'side', swapped: false },
        progress: null,
        headName: null,
        stoppedAt: null,
        interactive: false,
        resumable: true,
      },
      repo_conflicts: [
        { path: 'f.txt', kind: 'both_modified', binary: false, deleteModify: false },
      ],
    });
    await waitFor(() => {
      if (!container.querySelector('section.merge')) throw new Error('no merge tool');
    });
    // The list and the two handles that size its columns go together, so what is hidden is
    // the wrapper around both rather than the scroller alone.
    expect((container.querySelector('.plot') as HTMLElement).className).toContain('hidden');
    expect(container.querySelector('.plot .graph'), 'still mounted, so it keeps its scroll')
      .not.toBeNull();
  });
});

describe('a git too old to open anything', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  /** What the engine answers when the machine's git is below the floor. */
  function tooOld() {
    return {
      open_repo: Object.assign(new Error('git 2.20.1 is too old; coral needs 2.40.0 or newer'), {
        code: 'git_too_old',
      }),
      experimental_git: {
        chosen: { kind: 'system' },
        candidates: [
          { choice: { kind: 'system' }, path: 'git', version: null, problem: 'too old' },
          {
            choice: { kind: 'custom', path: '/usr/bin/git' },
            path: '/usr/bin/git',
            version: '2.43.0',
            problem: null,
          },
        ],
        inUse: 'git',
        inUseVersion: null,
      },
    };
  }

  it('still opens the page that can point Coral at a different git', async () => {
    // The whole reason that page exists. It used to be rendered inside the branch that needs a
    // loaded graph, so the one machine that needed it was the one machine that could not
    // reach it.
    wire(tooOld());
    const view = render(App);
    await waitFor(() => {
      if (!view.container.textContent?.includes('too old')) throw new Error('no error yet');
    });

    await openSettings(view);

    // The page arrives before its answer does, so wait for the answer: what matters is that a
    // usable git is offered, not that the heading rendered.
    await waitFor(() => {
      if (!view.container.textContent?.includes('2.43.0: /usr/bin/git')) {
        throw new Error('no git offered yet');
      }
    });
  });

  it('offers only the settings that mean anything without a repository', async () => {
    // SSH keys and commit signing are per-repository and have nothing to read. Listing them
    // would be offering two dead ends beside the one thing that works.
    wire(tooOld());
    const view = render(App);
    await waitFor(() => {
      if (!view.container.textContent?.includes('too old')) throw new Error('no error yet');
    });

    await openSettings(view);
    await waitFor(() => {
      if (!view.container.textContent?.includes('Experimental')) throw new Error('not yet');
    });

    const panes = [...view.container.querySelectorAll('nav .pane')].map((b) => b.textContent);
    expect(panes.join(' ')).toContain('Experimental');
    expect(panes.join(' ')).not.toContain('SSH');
  });
});

describe('the settings page and the tab strip', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  it('follows the tab, rather than showing the repository you have left', async () => {
    /**
     * Two of the four panes are about one repository. Nothing reloaded them, so clicking a tab
     * with settings open left the ssh key and the signing configuration of the repository you
     * had just navigated away from on screen, with the tab strip underneath already showing
     * the other one. There is no way to tell from the page which of the two it is describing,
     * which is why the pane also names the repository now.
     */
    const other = '/srv/other';
    const both = {
      tabs: [
        { id: 1, path: REPO, group: null },
        { id: 2, path: other, group: null },
      ],
      groups: [],
    };
    const asked: string[] = [];
    const table = answers({
      session_get: { ...both, active: 1 },
      // The window opens the repository it was started on, which answers with the session
      // again; without this the default single-tab answer would replace both.
      tab_open: { ...both, active: 1 },
      tab_activate: { ...both, active: 2 },
      ssh_read: sshScopes(),
      ssh_keys: [],
      signing_read: signingScopes(),
      experimental_git: { chosen: { kind: 'system' }, candidates: [], effective: '/usr/bin/git' },
    });
    invoke.mockImplementation(async (cmd: string, args: { path?: string } = {}) => {
      if (cmd === 'ssh_read') asked.push(args.path ?? '');
      if (!(cmd in table)) throw new Error(`unstubbed command ${cmd}`);
      return table[cmd];
    });

    const view = render(App);
    await waitFor(() => {
      if (view.container.querySelectorAll('li.row').length === 0) throw new Error('no rows yet');
    });
    await openSettings(view);
    await waitFor(() => {
      if (asked.length === 0) throw new Error('the ssh pane has not loaded');
    });
    expect(asked.at(-1), 'the repository it was opened on').toBe(REPO);

    const tabs = [...view.container.querySelectorAll('nav.bar .tab .pick')];
    await fireEvent.click(tabs[1] as HTMLElement);

    await waitFor(() => {
      if (asked.at(-1) !== other) throw new Error('still on the first repository');
    });
    // And it says which, so nobody has to infer it from the tab strip behind the page.
    await waitFor(() => {
      if (!view.container.querySelector('.prefs')?.textContent?.includes('other')) {
        throw new Error('the pane does not name the repository');
      }
    });
  });
});

describe('changing profile', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  const BLANK = {
    user: { name: null, email: null },
    ssh: { signsIn: { kind: 'inherit' }, publicKey: null, credentialHelper: null },
    signing: { format: null, program: null, key: null, signCommits: null, signTags: null },
  };

  function registry(current: string) {
    return {
      current,
      profiles: [
        { id: 'personal', name: 'Personal', colour: 'lane1', settings: BLANK },
        { id: 'work', name: 'Work', colour: 'lane3', settings: BLANK },
      ],
    };
  }

  /**
   * A profile's colour is how it is recognised: it is the dot on the chip in the title strip
   * and the dot beside its name in the settings list. The one list it was missing from was the
   * menu that chip opens — the list you choose a profile from.
   */
  it('marks each profile in the switcher with its own colour', async () => {
    const view = await shell({ profile_list: registry('personal') });
    const chip = await waitFor(() => {
      const found = view.container.querySelector('.strip .chip') as HTMLElement | null;
      if (!found) throw new Error('no chip yet');
      return found;
    });
    await fireEvent.click(chip);

    const named = [...view.container.querySelectorAll('.menu button')].filter((b) =>
      /Personal|Work/u.test(b.textContent ?? ''),
    );
    expect(named.length).toBe(2);
    for (const row of named) {
      const swatch = row.querySelector('.swatch') as HTMLElement | null;
      expect(swatch, `${row.textContent?.trim()} has a swatch`).not.toBeNull();
      expect(swatch?.style.background).toMatch(/^var\(--lane-\d\)$/u);
    }
  });

  it('names the profile in the title strip', async () => {
    const view = await shell({ profile_list: registry('work') });
    await waitFor(() => {
      if (!view.container.querySelector('.strip .chip')?.textContent?.includes('Work')) {
        throw new Error('the chip does not name it yet');
      }
    });
  });

  it('walks the graph again even when both profiles were left on the same repository', async () => {
    /**
     * The trap this test exists for. The window loads a repository when the tab's path differs
     * from the one already loaded, so two profiles left on the same path would swap every tab
     * and never load anything: the sidebar, the graph and the watcher would all still belong
     * to the tab that had just been closed, while the strip showed the other profile's.
     */
    const other = { tabs: [{ id: 9, path: REPO, group: null }], groups: [], active: 9 };
    const table = answers({
      profile_list: registry('personal'),
      profile_switch: { registry: registry('work'), session: other, recents: [] },
    });
    let walks = 0;
    invoke.mockImplementation(async (cmd: string) => {
      if (cmd === 'open_repo') walks += 1;
      if (!(cmd in table)) throw new Error(`unstubbed command ${cmd}`);
      return table[cmd];
    });

    const view = render(App);
    await waitFor(() => {
      if (view.container.querySelectorAll('li.row').length === 0) throw new Error('no rows yet');
    });
    const opened = walks;

    await fireEvent.click(view.container.querySelector('.strip .chip') as HTMLElement);
    const entries = [...view.container.querySelectorAll('.menu button')];
    const work = entries.find((b) => b.textContent?.includes('Work'));
    expect(work, 'the menu lists the other profile').not.toBeUndefined();
    await fireEvent.click(work as HTMLElement);

    await waitFor(() => {
      if (!view.container.querySelector('.strip .chip')?.textContent?.includes('Work')) {
        throw new Error('still in the old profile');
      }
    });
    await waitFor(() => {
      if (walks <= opened) throw new Error('the repository was never opened again');
    });
  });
});

describe('another repository being left while it is still read', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  const BLANK = {
    user: { name: null, email: null },
    ssh: { signsIn: { kind: 'inherit' }, publicKey: null, credentialHelper: null },
    signing: { format: null, program: null, key: null, signCommits: null, signTags: null },
  };
  const WORK = '/srv/work-big';
  const PERSONAL = '/srv/personal-small';

  function registry(current: string) {
    return {
      current,
      profiles: [
        { id: 'work', name: 'Work', colour: 'lane1', settings: BLANK },
        { id: 'personal', name: 'Personal', colour: 'lane3', settings: BLANK },
      ],
    };
  }

  function tag(short: string) {
    return {
      name: `refs/tags/${short}`,
      short,
      kind: { kind: 'tag', annotated: false },
      target: frameOids[0],
      peeled: null,
      upstream: null,
      ahead: 0,
      behind: 0,
      gone: false,
      row: 0,
    };
  }

  function opened(path: string) {
    return {
      path,
      gitDir: `${path}/.git`,
      gitVersion: '2.43.0',
      head: { kind: 'branch', name: 'main' },
      state: 'clean',
      commitGraph: true,
    };
  }

  /**
   * The owner's report, replayed: a profile changed while its large repository was still being
   * walked, and once that walk ended the other profile's repository listed the large one's
   * tags. The rest of the first load went on asking about the repository being left after the
   * new one had been read, and every store took the last answer it was given.
   */
  it("lists only the repository in front's tags once the walk it left behind ends", async () => {
    let releaseWork: () => void = () => {};
    const workWalk = new Promise<void>((resolve) => {
      releaseWork = resolve;
    });
    const asked: { cmd: string; path: unknown }[] = [];
    const table = answers({
      initial_repo: WORK,
      profile_list: registry('work'),
      session_get: { tabs: [{ id: 1, path: WORK, group: null }], active: 1, groups: [] },
      tab_open: { tabs: [{ id: 1, path: WORK, group: null }], active: 1, groups: [] },
      profile_switch: {
        registry: registry('personal'),
        session: { tabs: [{ id: 2, path: PERSONAL, group: null }], active: 2, groups: [] },
        recents: [],
      },
      open_repo: (a: { path: string }) => opened(a.path),
      repo_refs: (a: { path: string }) =>
        a.path === WORK ? [tag('work-v1'), tag('work-v2')] : [tag('personal-1')],
      remote_list: (a: { path: string }) => [
        { name: a.path === WORK ? 'work-origin' : 'origin', fetchUrl: '', pushUrls: [''], pushesWhereItFetches: true },
      ],
    });
    invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
      asked.push({ cmd, path: args.path });
      // The large repository's walk, held until the other profile is up and fully read.
      if (cmd === 'graph_rewalk' && args.path === WORK) await workWalk;
      if (!(cmd in table)) throw new Error(`unstubbed command ${cmd}`);
      const answer = table[cmd];
      if (answer instanceof Error) throw answer;
      return typeof answer === 'function' ? answer(args) : answer;
    });

    const view = render(App);
    await waitFor(() => {
      if (!asked.some((a) => a.cmd === 'graph_rewalk' && a.path === WORK)) {
        throw new Error('the walk has not started');
      }
    });

    await fireEvent.click(view.container.querySelector('.strip .chip') as HTMLElement);
    const entry = [...view.container.querySelectorAll('.menu button')].find((b) =>
      b.textContent?.includes('Personal'),
    );
    await fireEvent.click(entry as HTMLElement);
    await waitFor(() => {
      if (!view.container.textContent?.includes('personal-1')) {
        throw new Error("personal's tags are not listed yet");
      }
    });
    const switched = asked.length;

    releaseWork();
    // Long enough for the rest of the first load to have run to the end, had it gone on.
    await new Promise((r) => setTimeout(r, 200));

    const text = view.container.textContent ?? '';
    expect(text, "the other profile's tags").not.toContain('work-v1');
    expect(text, "the other profile's remotes").not.toContain('work-origin');
    expect(text).toContain('personal-1');
    const late = asked.slice(switched).filter((a) => a.path === WORK).map((a) => a.cmd);
    expect(late, 'nothing more is asked about the repository that was left').toEqual([]);
  });

  it('does the same when it is a tab that changes, not the profile', async () => {
    let releaseWork: () => void = () => {};
    const workWalk = new Promise<void>((resolve) => {
      releaseWork = resolve;
    });
    const asked: { cmd: string; path: unknown }[] = [];
    const both = [
      { id: 1, path: WORK, group: null },
      { id: 2, path: PERSONAL, group: null },
    ];
    const table = answers({
      initial_repo: WORK,
      profile_list: registry('work'),
      session_get: { tabs: both, active: 1, groups: [] },
      tab_open: { tabs: both, active: 1, groups: [] },
      tab_activate: { tabs: both, active: 2, groups: [] },
      open_repo: (a: { path: string }) => opened(a.path),
      repo_refs: (a: { path: string }) =>
        a.path === WORK ? [tag('work-v1'), tag('work-v2')] : [tag('personal-1')],
      remote_list: (a: { path: string }) => [
        { name: a.path === WORK ? 'work-origin' : 'origin', fetchUrl: '', pushUrls: [''], pushesWhereItFetches: true },
      ],
    });
    invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
      asked.push({ cmd, path: args.path });
      if (cmd === 'graph_rewalk' && args.path === WORK) await workWalk;
      if (!(cmd in table)) throw new Error(`unstubbed command ${cmd}`);
      const answer = table[cmd];
      if (answer instanceof Error) throw answer;
      return typeof answer === 'function' ? answer(args) : answer;
    });

    const view = render(App);
    await waitFor(() => {
      if (!asked.some((a) => a.cmd === 'graph_rewalk' && a.path === WORK)) {
        throw new Error('the walk has not started');
      }
    });
    const personal = [...view.container.querySelectorAll('.tab')].find((t) =>
      t.querySelector('.pick')?.textContent?.includes('personal-small'),
    );
    await fireEvent.click(personal?.querySelector('.pick') as HTMLElement);
    await waitFor(() => {
      if (!view.container.textContent?.includes('personal-1')) {
        throw new Error("personal's tags are not listed yet");
      }
    });

    releaseWork();
    await new Promise((r) => setTimeout(r, 200));

    const text = view.container.textContent ?? '';
    expect(text, "the other tab's tags").not.toContain('work-v1');
    expect(text, "the other tab's remotes").not.toContain('work-origin');
    expect(text).toContain('personal-1');
  });
});

describe('resetting a branch to its remote', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  function branch(short: string, row: number, over: Record<string, unknown> = {}) {
    return {
      name: `refs/heads/${short}`,
      short,
      kind: { kind: 'local_branch' },
      target: frameOids[row],
      peeled: null,
      upstream: null,
      ahead: 0,
      behind: 0,
      gone: false,
      row,
      ...over,
    };
  }

  /**
   * The owner's report: from `origin/master`, "Reset master to origin/master" checked master
   * out, which put the view on master's commit, and then reset it — and the view stayed there,
   * on a commit master no longer had, with its details beside it.
   */
  it('puts the view on the commit the branch was reset to', async () => {
    let reset = false;
    const remote = {
      ...branch('origin/master', 0),
      name: 'refs/remotes/origin/master',
      kind: { kind: 'remote_branch', remote: 'origin' },
    };
    const view = await shell({
      repo_refs: () => [
        reset
          ? branch('master', 0, { upstream: 'origin/master' })
          : branch('master', 2, { upstream: 'origin/master', ahead: 1, behind: 2 }),
        remote,
      ],
      repo_action: (a: { action: { kind: string } }) => {
        if (a.action.kind === 'reset') reset = true;
        return { what: a.action.kind, message: '', conflicted: false };
      },
    });

    const pill = await waitFor(() => {
      const found = [...view.container.querySelectorAll('button.pill')].find((b) =>
        b.getAttribute('title')?.startsWith('origin/master'),
      );
      if (!found) throw new Error('no origin/master pill yet');
      return found as HTMLElement;
    });
    await fireEvent.dblClick(pill);
    const choice = await waitFor(() => {
      const found = [...document.querySelectorAll('button')].find(
        (b) => b.textContent?.trim() === 'Reset master to origin/master',
      );
      if (!found) throw new Error('not asked yet');
      return found as HTMLElement;
    });
    await fireEvent.click(choice);

    await waitFor(() => {
      if (!reset) throw new Error('not reset yet');
      const selected = view.container.querySelector('li.row.selected .sha')?.textContent;
      expect(selected, 'the row the view is on').toBe((frameOids[0] ?? '').slice(0, 8));
    });
  });
});

describe('a repository that will not open', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  /**
   * The loading screen shows while there are no rows yet, which is nearly always because the
   * walk is running. It must not show when the walk is never going to start: a window saying
   * "reading the repository" under a banner explaining that it could not be read has hung, as
   * far as anyone looking at it is concerned.
   */
  it('says why instead of loading forever', async () => {
    wire({ open_repo: new Error('not a git repository') });
    const { container } = render(App);

    await waitFor(() => {
      const banner = container.querySelector('.banner.error');
      if (!banner) throw new Error('no banner yet');
      expect(banner.textContent).toContain('not a git repository');
    });
    expect(container.querySelector('.splash')).toBeNull();
  });

  /**
   * Opening a path that turns out not to be a repository used to leave the last one on screen:
   * its rows in the list, its branch in the crumb and its commit count along the bottom, all
   * under a tab named for the path that failed.
   */
  it('takes the last repository off the screen rather than leaving it under the new name', async () => {
    const other = '/srv/nowhere';
    const both = {
      tabs: [
        { id: 1, path: REPO, group: null },
        { id: 2, path: other, group: null },
      ],
      groups: [],
    };
    const table = answers({
      session_get: { ...both, active: 1 },
      tab_open: { ...both, active: 1 },
      tab_activate: { ...both, active: 2 },
    });
    invoke.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
      if (cmd === 'open_repo' && (args as { path?: string })?.path === other) {
        throw new Error('not a git repository: /srv/nowhere');
      }
      if (!(cmd in table)) throw new Error(`unstubbed command ${cmd}`);
      const answer = table[cmd];
      if (answer instanceof Error) throw answer;
      return answer;
    });

    const { container } = render(App);
    await waitFor(() => {
      if (container.querySelectorAll('li.row').length === 0) throw new Error('no rows yet');
    });

    const tabs = [...container.querySelectorAll('.tab .pick')] as HTMLButtonElement[];
    expect(tabs.length).toBeGreaterThan(1);
    await fireEvent.click(tabs[1] as HTMLButtonElement);

    await waitFor(() => {
      const banner = container.querySelector('.banner.error');
      if (!banner) throw new Error('no banner yet');
      expect(banner.textContent).toContain('not a git repository');
    });
    expect(container.querySelectorAll('li.row').length, 'no rows of the other one').toBe(0);
    expect(container.querySelector('footer.status'), 'and nothing counting them').toBeNull();
  });
});

describe('what an action leaves behind', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  /** The same branch, on a different commit, so a fetch counts as a real change. */
  function spikeOn(row: number) {
    return [
      {
        name: 'refs/heads/spike',
        short: 'spike',
        kind: { kind: 'local_branch' },
        target: frameOids[row],
        peeled: null,
        upstream: null,
        ahead: 0,
        behind: 0,
        row,
      },
    ];
  }

  const fetched = { repo_action: { what: 'fetch', message: '', conflicted: false } };

  /**
   * The row a ref carries belongs to the walk it was read from. An action reads the refs
   * before the walk, because that is the only way to tell whether anything moved and a rewalk
   * is needed at all — and if it stops there, one commit fetched in shifts every row and
   * leaves every label a commit behind. Which is what the window did.
   */
  it('reads the refs again after the walk, not only before it', async () => {
    const { container } = await shell({ ...fetched, repo_refs: spikeOn(1) });
    wire({ ...fetched, repo_refs: spikeOn(2) });
    invoke.mockClear();

    const fetch = [...container.querySelectorAll('button.action')].find(
        (b) => b.getAttribute('aria-label') === 'Fetch',
      ) as HTMLButtonElement;
    expect(fetch, 'the toolbar carries a fetch button').toBeDefined();
    await fireEvent.click(fetch);

    await waitFor(() => {
      const order = invoke.mock.calls.map(([cmd]) => cmd as string);
      const walked = order.lastIndexOf('graph_rewalk');
      const read = order.lastIndexOf('repo_refs');
      if (walked === -1) throw new Error(`no rewalk: ${order.join(',')}`);
      expect(read).toBeGreaterThan(walked);
    });
  });

  /**
   * After a fetch that moved a ref, the rows on screen are a different set of commits, not a
   * stale copy of this one — so the graph takes the arriving path, which paints the fast
   * commit-time frame first.
   *
   * Kept, it took the reloading path: no first paint, and the exact walk repaints only when it
   * is done. Pulling four months of the kernel therefore left the old tip on screen saying
   * nothing for the fifty seconds that took, and closing the tab was the only way anyone found
   * to see the new commits.
   */
  it('paints the fast frame first when a fetch moved something', async () => {
    const { container } = await shell({ ...fetched, repo_refs: spikeOn(1) });
    wire({ ...fetched, repo_refs: spikeOn(2) });
    invoke.mockClear();

    await fireEvent.click(
      [...container.querySelectorAll('button.action')].find(
        (b) => b.getAttribute('aria-label') === 'Fetch',
      ) as HTMLButtonElement,
    );

    await waitFor(() => {
      const frames = invoke.mock.calls
        .filter(([cmd]) => cmd === 'graph_frame')
        .map(([, args]) => (args as { firstPaint?: boolean }).firstPaint);
      if (frames.length === 0) throw new Error('no frame asked for yet');
      expect(frames, 'the fast frame, then the exact one').toContain(true);
      expect(frames).toContain(false);
    });
  });

  /**
   * The stash stack is a reflog, not a ref. Dropping or applying anything but the top leaves
   * `refs/stash` exactly where it was, so the "did a ref move" test says no and nothing was
   * re-read — and the panel went on listing an entry that had been dropped, whose index now
   * names nothing. Reading it costs one reflog, kernel or not.
   */
  it('reads the stash stack again even when no ref moved', async () => {
    const { container } = await shell({ ...fetched, repo_refs: spikeOn(1) });
    wire({ ...fetched, repo_refs: spikeOn(1) });
    invoke.mockClear();

    await fireEvent.click(
      [...container.querySelectorAll('button.action')].find(
        (b) => b.getAttribute('aria-label') === 'Fetch',
      ) as HTMLButtonElement,
    );

    await waitFor(() => {
      if (!invoke.mock.calls.some(([cmd]) => cmd === 'repo_stashes')) {
        throw new Error('the stash stack was never read again');
      }
    });
  });

  /** A ref that has not moved must not cost a walk of the whole repository. */
  it('does not rewalk when nothing moved', async () => {
    const { container } = await shell({ ...fetched, repo_refs: spikeOn(1) });
    wire({ ...fetched, repo_refs: spikeOn(1) });
    invoke.mockClear();

    await fireEvent.click(
      [...container.querySelectorAll('button.action')].find(
        (b) => b.getAttribute('aria-label') === 'Fetch',
      ) as HTMLButtonElement,
    );

    await waitFor(() => {
      if (!invoke.mock.calls.some(([cmd]) => cmd === 'repo_action')) throw new Error('not yet');
    });
    expect(invoke.mock.calls.some(([cmd]) => cmd === 'graph_rewalk')).toBe(false);
  });

  /**
   * The graph draws every stash on the stack, and dropping one below the top moves no ref.
   * Left at "did a ref move", the dropped stash stayed drawn.
   */
  it('rewalks when the stash stack changed, though no ref moved', async () => {
    const stash = (index: number, oid: string) => ({
      index,
      oid,
      branch: 'master',
      message: `stash ${index}`,
      time: 1_756_000_000,
      automatic: false,
      name: `stash ${index}`,
      row: null,
    });
    const two = [stash(0, 'a'.repeat(40)), stash(1, 'b'.repeat(40))];
    const { container } = await shell({ ...fetched, repo_refs: spikeOn(1), repo_stashes: two });
    wire({ ...fetched, repo_refs: spikeOn(1), repo_stashes: [two[0]] });
    invoke.mockClear();

    await fireEvent.click(
      [...container.querySelectorAll('button.action')].find(
        (b) => b.getAttribute('aria-label') === 'Fetch',
      ) as HTMLButtonElement,
    );

    await waitFor(() => {
      if (!invoke.mock.calls.some(([cmd]) => cmd === 'graph_rewalk')) throw new Error('no rewalk');
    });
  });
});

describe('the labels a row cannot fit', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  /** `n` refs all on the same commit: one local branch and the rest tracking branches. */
  function crowded(n: number) {
    const remotes = ['origin', 'github', 'gitlab', 'mirror', 'backup'];
    const refs = [
      {
        name: 'refs/heads/main',
        short: 'main',
        kind: { kind: 'local_branch' },
        target: frameOids[1],
        peeled: null,
        upstream: null,
        ahead: 0,
        behind: 0,
        row: 1,
      },
    ];
    for (let i = 0; i < n - 1; i += 1) {
      const remote = remotes[i % remotes.length];
      refs.push({
        name: `refs/remotes/${remote}/main`,
        short: `${remote}/main`,
        kind: { kind: 'remote_branch' },
        target: frameOids[1],
        peeled: null,
        upstream: null,
        ahead: 0,
        behind: 0,
        row: 1,
      });
    }
    return refs;
  }

  /**
   * A row holding a branch and its tracking branches is one branch in several places. A count
   * says how many and not which, so up to three the chip carries their marks instead.
   */
  it('shows a mark for each label it hides, while there are few enough to read', async () => {
    const { container } = await shell({ repo_refs: crowded(3) });
    const chip = await waitFor(() => {
      const found = container.querySelector('button.more');
      if (!found) throw new Error('no chip yet');
      return found;
    });
    expect(chip.querySelectorAll('svg')).toHaveLength(2);
    expect(chip.textContent?.trim()).toBe('');
    // The marks are decorative, so the name has to come from somewhere a reader can use.
    expect(chip.getAttribute('aria-label')).toContain('origin/main');
    expect(chip.getAttribute('aria-label')).toContain('github/main');
  });

  /** Past three, marks stop being read at a glance and the count says more than they do. */
  it('counts instead once there are more marks than can be taken in', async () => {
    const { container } = await shell({ repo_refs: crowded(6) });
    const chip = await waitFor(() => {
      const found = container.querySelector('button.more');
      if (!found) throw new Error('no chip yet');
      return found;
    });
    expect(chip.querySelectorAll('svg')).toHaveLength(0);
    expect(chip.textContent?.trim()).toBe('+5');
  });

  it('opens the rest of them when it is clicked', async () => {
    const { container } = await shell({ repo_refs: crowded(3) });
    const chip = (await waitFor(() => {
      const found = container.querySelector('button.more');
      if (!found) throw new Error('no chip yet');
      return found;
    })) as HTMLElement;

    await fireEvent.click(chip);
    const labels = [...container.querySelectorAll('.menu .label')].map((e) =>
      e.textContent?.trim(),
    );
    expect(labels.some((l) => l?.includes('origin/main'))).toBe(true);
  });
});

describe("the webview's own context menu", () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  /**
   * Right-clicking where this window has no menu of its own used to bring up the webview's:
   * Back, Forward, Reload, and Inspect Element in a debug build. Reload restarts the
   * interface and takes a half-written commit message with it.
   */
  it('is refused where Coral has nothing of its own to show', async () => {
    const { container } = await shell();
    const body = container.querySelector('main') as HTMLElement;

    const event = new MouseEvent('contextmenu', { bubbles: true, cancelable: true });
    body.dispatchEvent(event);
    expect(event.defaultPrevented).toBe(true);
  });

  /** Except in a field, where it is the only way to reach the clipboard. */
  it('is left alone inside a text field', async () => {
    const { container } = await shell();
    const field = container.querySelector('input') as HTMLInputElement;
    expect(field, 'the window has a field to test with').toBeTruthy();

    const event = new MouseEvent('contextmenu', { bubbles: true, cancelable: true });
    field.dispatchEvent(event);
    expect(event.defaultPrevented).toBe(false);
  });
});

describe('moving down the list with the keyboard', () => {
  /**
   * The row overlay is a click target, not a place to arrive at.
   *
   * Left in the tab order it put a focus ring on whichever row was last clicked, and `j` and
   * `k` then moved the highlight away from it — two rows claiming to be the current one, the
   * ring drawn as a rule right across the pane because the overlay is wider than the pane is.
   * It was also a million tab stops, every one of them announced as "Select commit".
   *
   * Nothing is lost: the list is walked with j, k, the arrows, Home and End, all bound on the
   * window rather than on anything focused, and the selected row is what says where you are.
   */
  it('leaves no ring behind on the row the pointer last used', async () => {
    const { container } = await shell();
    const hit = container.querySelector('li.row button.hit') as HTMLButtonElement;
    expect(hit.getAttribute('tabindex')).toBe('-1');

    const rules = [...document.styleSheets]
      .flatMap((sheet) => [...(sheet.cssRules ?? [])])
      .map((r) => r.cssText);
    const quiet = rules.find((text) => /\.hit[^{]*:focus-visible/u.test(text));
    expect(quiet).toMatch(/outline[^;]*none/u);
  });

  it('still selects the row it is clicked on', async () => {
    const { container } = await shell();
    const rows = [...container.querySelectorAll('li.row')];
    await fireEvent.click(rows[1]?.querySelector('button.hit') as HTMLButtonElement);
    expect(rows[1]?.classList.contains('selected')).toBe(true);
  });
  it('closes the file panel when the selection walks off the commit it came from', async () => {
    // The arrow keys move the selection while the panel covers the commit list, and the panel
    // kept showing the file it was opened on: a diff of "huge.txt +200000" beside a commit
    // whose own file list said none, with nothing on screen naming the commit it is from.
    const { container } = await shell({
      commit_detail: (args: { rev: string }) => ({
        commit: {
          oid: args.rev,
          parents: [],
          author: { name: 'Ada', email: 'ada@example.com', time: 0, offset: 0 },
          committer: { name: 'Ada', email: 'ada@example.com', time: 0, offset: 0 },
          summary: 'core: the summary',
          body: '',
        },
        files: [{ path: 'huge.txt', oldPath: null, change: 'added' }],
      }),
      file_diff: {
        path: 'huge.txt',
        oldPath: null,
        change: 'added',
        binary: false,
        added: 200_000,
        removed: 0,
        tooLarge: true,
        hunks: [],
      },
    });

    const rows = [...container.querySelectorAll('li.row')];
    await fireEvent.click(rows[0]?.querySelector('button.hit') as HTMLButtonElement);
    const file = await waitFor(() => {
      const found = container.querySelector('button.file');
      if (!found) throw new Error('no file list yet');
      return found;
    });
    await fireEvent.click(file);
    await waitFor(() => {
      if (!container.querySelector('section.diff')) throw new Error('no file panel yet');
    });

    await fireEvent.keyDown(window, { key: 'ArrowDown' });
    await waitFor(() => {
      if (container.querySelector('section.diff')) throw new Error('the panel is still up');
    });
  });
  it('goes back from a new tab to the repository on Escape', async () => {
    const { container } = await shell();
    await fireEvent.keyDown(window, { key: 't', ctrlKey: true });
    await waitFor(() => {
      if (!container.querySelector('.tab.new')) throw new Error('no new tab yet');
    });
    await fireEvent.keyDown(document.body, { key: 'Escape' });
    await waitFor(() => {
      if (container.querySelector('.tab.new')) throw new Error('the start page is still up');
    });
  });

  describe('the keys in a commit\'s files', () => {
    /** A window whose every commit changed two files, with a small diff for each. */
    const twoFiles = {
      commit_detail: (args: { rev: string }) => ({
        commit: {
          oid: args.rev,
          parents: [],
          author: { name: 'Ada', email: 'ada@example.com', time: 0, offset: 0 },
          committer: { name: 'Ada', email: 'ada@example.com', time: 0, offset: 0 },
          summary: 'core: the summary',
          body: '',
        },
        files: [
          { path: 'one.txt', oldPath: null, change: 'modified' },
          { path: 'two.txt', oldPath: null, change: 'modified' },
        ],
      }),
      file_diff: (args: { path: string }) => ({
        path: args.path,
        oldPath: null,
        change: 'modified',
        binary: false,
        added: 1,
        removed: 0,
        tooLarge: false,
        hunks: [],
      }),
    };

    /** Selects the first commit and opens its first file, as a click would. */
    async function openFirstFile(container: HTMLElement) {
      const rows = [...container.querySelectorAll('li.row')];
      await fireEvent.click(rows[0]?.querySelector('button.hit') as HTMLButtonElement);
      const file = await waitFor(() => {
        const found = container.querySelector<HTMLButtonElement>('[data-panel="files"] button.file');
        if (!found) throw new Error('no file list yet');
        return found;
      });
      await fireEvent.click(file);
      await waitFor(() => {
        if (!container.querySelector('section.diff')) throw new Error('no file panel yet');
      });
      return file;
    }

    const selectedIndex = (container: HTMLElement) =>
      [...container.querySelectorAll('li.row')].findIndex((r) => r.classList.contains('selected'));
    const openName = (container: HTMLElement) =>
      container.querySelector('[data-panel="files"] button.file.open')?.getAttribute('data-path');

    it('walks the files with the arrows and leaves the commit where it is', async () => {
      // The arrows went to the graph whatever had the focus, so the next file was reached by
      // moving to the next commit, which closed the file and showed another commit's list.
      const { container } = await shell(twoFiles);
      const file = await openFirstFile(container);
      const selected = selectedIndex(container);
      expect(document.activeElement).toBe(file);

      await fireEvent.keyDown(file, { key: 'ArrowDown' });
      await waitFor(() => {
        if (openName(container) !== 'two.txt') throw new Error('the second file is not open');
      });
      expect(selectedIndex(container)).toBe(selected);
      expect(container.querySelector('section.diff')).not.toBeNull();

      await fireEvent.keyDown(document.activeElement as HTMLElement, { key: 'k' });
      await waitFor(() => {
        if (openName(container) !== 'one.txt') throw new Error('the first file is not open again');
      });
      expect(selectedIndex(container)).toBe(selected);
    });

    it('closes the file on Escape and gives the arrows back to the graph', async () => {
      const { container } = await shell(twoFiles);
      const file = await openFirstFile(container);
      const selected = selectedIndex(container);

      await fireEvent.keyDown(file, { key: 'Escape' });
      await waitFor(() => {
        if (container.querySelector('section.diff')) throw new Error('the file is still open');
      });
      expect(document.activeElement).toBe(document.body);

      await fireEvent.keyDown(document.body, { key: 'ArrowDown' });
      await waitFor(() => {
        if (selectedIndex(container) !== selected + 1) throw new Error('the graph did not move');
      });
    });

    it('leaves Escape to whatever is open over the file', async () => {
      // The palette, the help sheet and the menus close on Escape themselves; the file under
      // them must still be there afterwards.
      const { container } = await shell(twoFiles);
      await openFirstFile(container);
      await fireEvent.keyDown(window, { key: '/', ctrlKey: true });
      await waitFor(() => {
        if (!document.querySelector('[role="dialog"]')) throw new Error('no help sheet yet');
      });
      await fireEvent.keyDown(document.body, { key: 'Escape' });
      await waitFor(() => {
        if (document.querySelector('[role="dialog"]')) throw new Error('the sheet is still up');
      });
      expect(container.querySelector('section.diff')).not.toBeNull();
    });

    it('goes from the graph into the files on Enter, opening the first', async () => {
      const { container } = await shell(twoFiles);
      const rows = [...container.querySelectorAll('li.row')];
      await fireEvent.click(rows[0]?.querySelector('button.hit') as HTMLButtonElement);
      await waitFor(() => {
        if (!container.querySelector('[data-panel="files"] button.file')) throw new Error('no files');
      });
      (document.activeElement as HTMLElement | null)?.blur();

      await fireEvent.keyDown(document.body, { key: 'Enter' });
      await waitFor(() => {
        if (openName(container) !== 'one.txt') throw new Error('the first file is not open');
      });
      expect(document.activeElement?.getAttribute('data-path')).toBe('one.txt');
    });

    it('moves between the panes on F6, and back to the graph', async () => {
      const { container } = await shell(twoFiles);
      const rows = [...container.querySelectorAll('li.row')];
      await fireEvent.click(rows[0]?.querySelector('button.hit') as HTMLButtonElement);
      await waitFor(() => {
        if (!container.querySelector('[data-panel="files"] button.file')) throw new Error('no files');
      });
      (document.activeElement as HTMLElement | null)?.blur();
      await fireEvent.keyDown(document.body, { key: 'F6' });
      expect(document.activeElement?.closest('[data-panel]')?.getAttribute('data-panel')).toBe('files');
      await fireEvent.keyDown(document.activeElement as HTMLElement, { key: 'F6', shiftKey: true });
      expect(document.activeElement).toBe(document.body);
    });

    it('leaves F6 to a dialog that is open, so the focus stays in it', async () => {
      const { container } = await shell(twoFiles);
      const rows = [...container.querySelectorAll('li.row')];
      await fireEvent.click(rows[0]?.querySelector('button.hit') as HTMLButtonElement);
      await fireEvent.keyDown(window, { key: '/', ctrlKey: true });
      const sheet = await waitFor(() => {
        const found = document.querySelector<HTMLElement>('[role="dialog"]');
        if (!found) throw new Error('no help sheet yet');
        return found;
      });
      await fireEvent.keyDown(document.activeElement as HTMLElement, { key: 'F6' });
      expect(sheet.contains(document.activeElement)).toBe(true);
    });

    it('leaves Enter on a focused control to the control', async () => {
      const { container } = await shell(twoFiles);
      const rows = [...container.querySelectorAll('li.row')];
      await fireEvent.click(rows[0]?.querySelector('button.hit') as HTMLButtonElement);
      const tree = await waitFor(() => {
        const found = [...container.querySelectorAll<HTMLButtonElement>('[data-panel="files"] .toggle button')]
          .find((b) => b.textContent?.trim() === 'Tree');
        if (!found) throw new Error('no toggle yet');
        return found;
      });
      tree.focus();
      const event = new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true });
      tree.dispatchEvent(event);
      expect(event.defaultPrevented).toBe(false);
      expect(container.querySelector('section.diff')).toBeNull();
    });
  });

  describe('the keys in the working copy\'s files', () => {
    /** Three files changed and one staged, with staging done the way git would do it. */
    function workingCopy(changed = ['a.txt', 'b.txt', 'c.txt']) {
      const entry = (path: string, staged: boolean) => ({
        path,
        origPath: null,
        index: staged ? 'modified' : 'unmodified',
        worktree: staged ? 'unmodified' : 'modified',
        conflict: null,
        score: null,
        submodule: false,
        modeChanged: false,
      });
      let entries = [...changed.map((path) => entry(path, false)), entry('d.txt', true)];
      const status = () => ({ entries, conflicted: [] });
      return {
        repo_status: () => status(),
        stage_paths: (args: { paths: string[]; stage: boolean }) => {
          entries = entries.map((e) => (args.paths.includes(e.path) ? entry(e.path, args.stage) : e));
          return status();
        },
        worktree_diff: (args: { file: string }) => ({
          path: args.file,
          oldPath: null,
          change: 'modified',
          binary: false,
          added: 1,
          removed: 0,
          tooLarge: false,
          hunks: [],
        }),
      };
    }

    async function openWorkingFile(container: HTMLElement, path: string) {
      await waitFor(() => {
        if (!container.querySelector('button.row.wip')) throw new Error('no working copy row yet');
      });
      await fireEvent.click(container.querySelector('button.row.wip') as HTMLButtonElement);
      const file = await waitFor(() => {
        const found = container.querySelector<HTMLButtonElement>(`[data-panel="files"] [data-path="${path}"]`);
        if (!found) throw new Error('no staging panel yet');
        return found;
      });
      await fireEvent.click(file);
      await waitFor(() => {
        if (!container.querySelector('section.diff')) throw new Error('no file panel yet');
      });
      return file;
    }

    const focusedPath = () => document.activeElement?.getAttribute('data-path');
    const openIn = (container: HTMLElement, side: string) =>
      container.querySelector(`[data-list="${side}"] button.file.open`)?.getAttribute('data-path');

    it('walks down the changed files and on into the staged ones', async () => {
      const { container } = await shell(workingCopy());
      await openWorkingFile(container, 'b.txt');
      await fireEvent.keyDown(document.activeElement as HTMLElement, { key: 'ArrowDown' });
      await waitFor(() => {
        if (openIn(container, 'unstaged') !== 'c.txt') throw new Error('c.txt is not open');
      });
      await fireEvent.keyDown(document.activeElement as HTMLElement, { key: 'ArrowDown' });
      await waitFor(() => {
        if (openIn(container, 'staged') !== 'd.txt') throw new Error('d.txt is not open');
      });
      expect(focusedPath()).toBe('d.txt');
    });

    it('stages file after file when S is pressed down the list', async () => {
      // The row stood on went to the other list with its file, the focus with it, and the
      // next key walked the graph instead of the next file.
      const { container } = await shell(workingCopy());
      await openWorkingFile(container, 'a.txt');

      await fireEvent.keyDown(document.activeElement as HTMLElement, { key: 's' });
      await waitFor(() => {
        if (focusedPath() !== 'b.txt' || openIn(container, 'unstaged') !== 'b.txt') {
          throw new Error('the focus did not move on to b.txt');
        }
      });
      await fireEvent.keyDown(document.activeElement as HTMLElement, { key: 's' });
      await waitFor(() => {
        if (focusedPath() !== 'c.txt') throw new Error('the focus did not move on to c.txt');
      });
      const staged = invoke.mock.calls
        .filter((c) => c[0] === 'stage_paths')
        .map((c) => (c[1] as { paths: string[] }).paths.join());
      expect(staged).toEqual(['a.txt', 'b.txt']);
    });

    it('moves on to a file, not a folder, and stages a whole folder from its row', async () => {
      // In the tree the place a staged file left was often a folder's, and standing on it
      // showed nothing while the file that had just gone stayed open; S pressed there then
      // staged that file again rather than the folder.
      const fixture = workingCopy(['lib/a.txt', 'lib/b.txt', 'lib/c.txt', 'z.txt']);
      const { container } = await shell(fixture);
      await openWorkingFile(container, 'lib/a.txt');
      await fireEvent.keyDown(document.activeElement as HTMLElement, { key: 's' });
      await waitFor(() => {
        if (focusedPath() !== 'lib/b.txt') throw new Error('the focus did not move on to lib/b.txt');
      });
      const folder = container.querySelector<HTMLElement>('[data-list="unstaged"] [data-row="dir"]');
      folder?.focus();
      invoke.mockClear();
      await fireEvent.keyDown(folder as HTMLElement, { key: 's' });
      await waitFor(() => {
        const call = invoke.mock.calls.find((c) => c[0] === 'stage_paths');
        if (!call) throw new Error('nothing staged');
        expect((call[1] as { paths: string[] }).paths).toEqual(['lib/b.txt', 'lib/c.txt']);
      });
    });

    it('follows the last file over to the staged list when nothing is left to move on to', async () => {
      const { container } = await shell(workingCopy());
      await openWorkingFile(container, 'c.txt');
      await fireEvent.keyDown(document.activeElement as HTMLElement, { key: 'End' });
      // The staged list's only row: U sends it back, and the focus goes with it.
      await waitFor(() => {
        if (focusedPath() !== 'd.txt') throw new Error('not on d.txt');
      });
      await fireEvent.keyDown(document.activeElement as HTMLElement, { key: 'u' });
      await waitFor(() => {
        if (openIn(container, 'unstaged') !== 'd.txt') throw new Error('d.txt was not followed');
        if (focusedPath() !== 'd.txt') throw new Error('the focus did not follow it');
      });
    });
  });

  it('stashes one file from its menu, and the staged changes when there are some', async () => {
    const { container } = await shell({
      repo_status: {
        entries: [
          { path: 'one.txt', index: 'unmodified', worktree: 'modified' },
          { path: 'two.txt', index: 'modified', worktree: 'unmodified' },
        ],
        conflicted: [],
      },
      repo_action: { what: 'stash one.txt', conflicted: false, message: '' },
    });
    const wip = await waitFor(() => {
      const found = container.querySelector('button.row.wip');
      if (!found) throw new Error('no WIP row yet');
      return found as HTMLButtonElement;
    });
    await fireEvent.click(wip);

    const open = async (file: string) => {
      const row = await waitFor(() => {
        const found = [...container.querySelectorAll('aside li')].find(
          (li) => li.querySelector('div.row') !== null && li.textContent?.includes(file),
        );
        if (!found) throw new Error('no staging row yet');
        return found as HTMLElement;
      });
      await fireEvent.contextMenu(row.querySelector('div.row') as HTMLElement);
      return waitFor(() => {
        const found = [...document.querySelectorAll('.menu .label')];
        if (found.length === 0) throw new Error('no menu yet');
        return found;
      });
    };
    const click = async (labels: Element[], name: string) => {
      const item = labels.find((e) => e.textContent?.trim() === name);
      expect(item, name).toBeDefined();
      const button = item?.closest('button') as HTMLButtonElement;
      expect(button.disabled, `${name} is offered`).toBe(false);
      await fireEvent.click(button);
    };
    const sent = () =>
      invoke.mock.calls.filter(([cmd]) => cmd === 'repo_action').map(([, a]) => a.action);

    await click(await open('one.txt'), 'Stash this file');
    await waitFor(() =>
      expect(sent()).toContainEqual({ kind: 'stashPush', message: null, paths: ['one.txt'] }),
    );

    // The window holds its menus disabled until it has reloaded after the first stash, so the
    // menu is opened again until the item is on offer, as a person would.
    await waitFor(async () => {
      await fireEvent.keyDown(window, { key: 'Escape' });
      const labels = await open('one.txt');
      const item = labels.find((e) => e.textContent?.trim() === 'Stash the staged changes');
      if ((item?.closest('button') as HTMLButtonElement | null)?.disabled !== false) {
        throw new Error('not offered yet');
      }
    });
    await click(
      [...document.querySelectorAll('.menu .label')],
      'Stash the staged changes',
    );
    await waitFor(() =>
      expect(sent()).toContainEqual({ kind: 'stashPush', message: null, staged: true }),
    );
  });

  it('says a staged deletion cannot be stashed by name, rather than letting git refuse it', async () => {
    const { container } = await shell({
      repo_status: {
        entries: [{ path: 'gone.txt', index: 'deleted', worktree: 'unmodified' }],
        conflicted: [],
      },
    });
    const wip = await waitFor(() => {
      const found = container.querySelector('button.row.wip');
      if (!found) throw new Error('no WIP row yet');
      return found as HTMLButtonElement;
    });
    await fireEvent.click(wip);
    const row = await waitFor(() => {
      const found = [...container.querySelectorAll('aside li')].find(
        (li) => li.querySelector('div.row') !== null && li.textContent?.includes('gone.txt'),
      );
      if (!found) throw new Error('no staging row yet');
      return found as HTMLElement;
    });
    await fireEvent.contextMenu(row.querySelector('div.row') as HTMLElement);
    const item = await waitFor(() => {
      const found = [...document.querySelectorAll('.menu .label')].find(
        (e) => e.textContent?.trim() === 'Stash this file',
      );
      if (!found) throw new Error('no menu yet');
      return found.closest('button') as HTMLButtonElement;
    });
    expect(item.disabled).toBe(true);
    expect(item.textContent).toContain('cannot stash a deletion');
  });

  it('stops tracking a file only on its button, since teammates who pull lose their copies', async () => {
    const { container } = await shell({
      repo_status: {
        entries: [{ path: 'build.log', index: 'unmodified', worktree: 'modified' }],
        conflicted: [],
      },
      stop_tracking: null,
    });
    const wip = await waitFor(() => {
      const found = container.querySelector('button.row.wip');
      if (!found) throw new Error('no WIP row yet');
      return found as HTMLButtonElement;
    });
    await fireEvent.click(wip);
    const row = await waitFor(() => {
      const found = [...container.querySelectorAll('aside li')].find(
        (li) => li.querySelector('div.row') !== null && li.textContent?.includes('build.log'),
      );
      if (!found) throw new Error('no staging row yet');
      return found as HTMLElement;
    });
    await fireEvent.contextMenu(row.querySelector('div.row') as HTMLElement);
    const item = await waitFor(() => {
      const found = [...document.querySelectorAll('.menu .label')].find(
        (e) => e.textContent?.trim() === 'Stop tracking and ignore it',
      );
      if (!found) throw new Error('no menu yet');
      return found.closest('button') as HTMLButtonElement;
    });
    await fireEvent.click(item);
    const asked = await waitFor(() => {
      const found = document.querySelector<HTMLElement>('[role="dialog"]');
      if (!found?.textContent?.includes('Stop tracking build.log?')) throw new Error('not asked');
      return found;
    });

    await fireEvent.keyDown(asked, { key: 'Enter' });
    await new Promise((r) => setTimeout(r, 30));
    expect(invoke.mock.calls.some(([cmd]) => cmd === 'stop_tracking'), 'Enter').toBe(false);

    const stop = [...asked.querySelectorAll('button')].find((b) => b.textContent?.trim() === 'Stop tracking');
    await fireEvent.click(stop as HTMLButtonElement);
    await waitFor(() => {
      if (!invoke.mock.calls.some(([cmd]) => cmd === 'stop_tracking')) throw new Error('not stopped');
    });
  });

  it('does not offer to take an untracked file back to a commit it was never in', async () => {
    // The item read "Discard its changes — back to the last commit" about a file whose only
    // copy is on disk, and did exactly what the line under it does.
    const { container } = await shell({
      repo_status: {
        entries: [{ path: 'fresh.txt', index: 'unmodified', worktree: 'untracked' }],
        conflicted: [],
      },
    });

    const wip = await waitFor(() => {
      const found = container.querySelector('button.row.wip');
      if (!found) throw new Error('no WIP row yet');
      return found as HTMLButtonElement;
    });
    await fireEvent.click(wip);

    // The staging panel's rows, not the commit panel's: both list the file, and only these
    // carry the menu.
    const row = await waitFor(() => {
      const found = [...container.querySelectorAll('aside li')].find(
        (li) => li.querySelector('div.row') !== null && li.textContent?.includes('fresh.txt'),
      );
      if (!found) throw new Error('no staging row yet');
      return found as HTMLElement;
    });
    await fireEvent.contextMenu(row.querySelector('div.row') as HTMLElement);

    const labels = await waitFor(() => {
      const found = [...document.querySelectorAll('.menu .label')].map((e) =>
        e.textContent?.trim(),
      );
      if (found.length === 0) throw new Error('no menu yet');
      return found;
    });
    expect(labels).toContain('Delete the file');
    expect(labels).not.toContain('Discard its changes');
  });

  it('calls a new folder a folder, and says everything in it goes', async () => {
    // git lists a directory nobody has added as one entry, `build/`. Its menu offered to
    // "Delete the file", and the question said "The file is removed" about a folder and
    // everything inside it.
    const { container } = await shell({
      repo_status: {
        entries: [{ path: 'build/', index: 'unmodified', worktree: 'untracked' }],
        conflicted: [],
      },
    });

    const wip = await waitFor(() => {
      const found = container.querySelector('button.row.wip');
      if (!found) throw new Error('no WIP row yet');
      return found as HTMLButtonElement;
    });
    await fireEvent.click(wip);

    const row = await waitFor(() => {
      const found = [...container.querySelectorAll('aside li')].find(
        (li) => li.querySelector('div.row') !== null && li.textContent?.includes('build/'),
      );
      if (!found) throw new Error('no staging row yet');
      return found as HTMLElement;
    });
    await fireEvent.contextMenu(row.querySelector('div.row') as HTMLElement);

    const labels = await waitFor(() => {
      const found = [...document.querySelectorAll('.menu .label')].map((e) =>
        e.textContent?.trim(),
      );
      if (found.length === 0) throw new Error('no menu yet');
      return found;
    });
    expect(labels).toContain('Delete the folder');
    expect(labels).toContain('Stash this folder');
    expect(labels).not.toContain('Delete the file');

    const item = [...document.querySelectorAll('.menu .label')]
      .find((e) => e.textContent?.trim() === 'Delete the folder')
      ?.closest('button') as HTMLButtonElement;
    await fireEvent.click(item);
    const dialog = await waitFor(() => {
      const found = document.querySelector('[role="dialog"]');
      if (!found) throw new Error('no question yet');
      return found as HTMLElement;
    });
    expect(dialog.textContent).toContain('everything in it');
    expect(dialog.textContent).not.toContain('The file');
  });

  it('does not promise a last commit for a file that is only staged', async () => {
    // Staged as added is in the index and in no commit. The question said the last commit
    // still had it, which is the sentence for a file that has been committed once.
    const { container } = await shell({
      repo_status: {
        entries: [{ path: 'fresh.txt', index: 'added', worktree: 'unmodified' }],
        conflicted: [],
      },
    });

    const wip = await waitFor(() => {
      const found = container.querySelector('button.row.wip');
      if (!found) throw new Error('no WIP row yet');
      return found as HTMLButtonElement;
    });
    await fireEvent.click(wip);

    const row = await waitFor(() => {
      const found = [...container.querySelectorAll('aside li')].find(
        (li) => li.querySelector('div.row') !== null && li.textContent?.includes('fresh.txt'),
      );
      if (!found) throw new Error('no staging row yet');
      return found as HTMLElement;
    });
    await fireEvent.contextMenu(row.querySelector('div.row') as HTMLElement);

    const item = await waitFor(() => {
      const found = [...document.querySelectorAll('.menu .label')].find(
        (e) => e.textContent?.trim() === 'Delete the file',
      );
      if (!found) throw new Error('no menu yet');
      return found.closest('button') as HTMLButtonElement;
    });
    await fireEvent.click(item);

    const dialog = await waitFor(() => {
      const found = document.querySelector('[role="dialog"]');
      if (!found) throw new Error('no question yet');
      return found as HTMLElement;
    });
    expect(dialog.textContent).toContain('nothing to bring it back from');
    expect(dialog.textContent).not.toContain('last commit still has it');
  });
});

describe('an action that finishes after another tab is in front', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  /**
   * Every read keeps whichever load was asked for last. A fetch left running in one tab and
   * finishing once another was in front read the first repository's branches and files again,
   * into the window showing the second.
   */
  it('does not read its own repository into the one now showing', async () => {
    const other = '/srv/other';
    const both = {
      tabs: [
        { id: 1, path: REPO, group: null },
        { id: 2, path: other, group: null },
      ],
      groups: [],
    };
    const base = answers();
    const table = answers({
      session_get: { ...both, active: 1 },
      tab_open: { ...both, active: 1 },
      tab_activate: { ...both, active: 2 },
      open_repo: (args: { path: string }) => ({
        ...(base.open_repo as object),
        path: args.path,
        gitDir: `${args.path}/.git`,
      }),
    });
    let finish: (value: unknown) => void = () => undefined;
    const calls: Array<[string, string | undefined]> = [];
    invoke.mockImplementation(async (cmd: string, args: { path?: string } = {}) => {
      calls.push([cmd, args.path]);
      if (cmd === 'repo_action') {
        return new Promise((resolve) => {
          finish = resolve;
        });
      }
      if (!(cmd in table)) throw new Error(`unstubbed command ${cmd}`);
      const answer = table[cmd];
      return typeof answer === 'function' ? answer(args) : answer;
    });

    const view = render(App);
    await waitFor(() => {
      if (view.container.querySelectorAll('li.row').length === 0) throw new Error('no rows yet');
    });
    await fireEvent.keyDown(window, { key: 'l', ctrlKey: true });
    await waitFor(() => {
      if (!calls.some(([cmd]) => cmd === 'repo_action')) throw new Error('no fetch yet');
    });

    const tabs = [...view.container.querySelectorAll('nav.bar .tab .pick')];
    await fireEvent.click(tabs[1] as HTMLElement);
    await waitFor(() => {
      if (!calls.some(([cmd, path]) => cmd === 'repo_refs' && path === other)) {
        throw new Error('the second tab has not loaded');
      }
    });
    const switched = calls.length;

    finish({ what: 'fetch', message: '', conflicted: false, stopped: false });
    await new Promise((resolve) => setTimeout(resolve, 100));

    const after = calls.slice(switched).filter(([, path]) => path === REPO);
    expect(after.map(([cmd]) => cmd)).not.toContain('repo_refs');
    expect(after.map(([cmd]) => cmd)).not.toContain('repo_status');
  });

  it('says a failure there, naming the repository, and reads nothing of it', async () => {
    const other = '/srv/other';
    const both = {
      tabs: [
        { id: 1, path: REPO, group: null },
        { id: 2, path: other, group: null },
      ],
      groups: [],
    };
    const base = answers();
    const table = answers({
      session_get: { ...both, active: 1 },
      tab_open: { ...both, active: 1 },
      tab_activate: { ...both, active: 2 },
      open_repo: (args: { path: string }) => ({
        ...(base.open_repo as object),
        path: args.path,
        gitDir: `${args.path}/.git`,
      }),
    });
    let fail: (reason: unknown) => void = () => undefined;
    const calls: Array<[string, string | undefined]> = [];
    invoke.mockImplementation(async (cmd: string, args: { path?: string } = {}) => {
      calls.push([cmd, args.path]);
      if (cmd === 'repo_action') {
        return new Promise((_, reject) => {
          fail = reject;
        });
      }
      if (!(cmd in table)) throw new Error(`unstubbed command ${cmd}`);
      const answer = table[cmd];
      return typeof answer === 'function' ? answer(args) : answer;
    });

    const view = render(App);
    await waitFor(() => {
      if (view.container.querySelectorAll('li.row').length === 0) throw new Error('no rows yet');
    });
    await fireEvent.keyDown(window, { key: 'l', ctrlKey: true });
    await waitFor(() => {
      if (!calls.some(([cmd]) => cmd === 'repo_action')) throw new Error('no fetch yet');
    });
    const tabs = [...view.container.querySelectorAll('nav.bar .tab .pick')];
    await fireEvent.click(tabs[1] as HTMLElement);
    await waitFor(() => {
      if (!calls.some(([cmd, path]) => cmd === 'repo_refs' && path === other)) {
        throw new Error('the second tab has not loaded');
      }
    });
    const switched = calls.length;

    fail({ code: 'git_error', message: 'Could not read from remote repository.', what: 'fetch' });
    await waitFor(() => {
      const toast = view.container.querySelector('.toast');
      if (!toast?.textContent?.includes('fetch failed')) throw new Error('no toast yet');
      expect(toast.querySelector('.where')?.textContent).toBe(REPO.split('/').at(-1));
    });
    const after = calls.slice(switched).filter(([, path]) => path === REPO);
    expect(after.map(([cmd]) => cmd)).not.toContain('repo_refs');
    expect(after.map(([cmd]) => cmd)).not.toContain('repo_status');
    // Nor in the status line, which says nothing of which repository it is about.
    expect(view.container.querySelector('.report')).toBeNull();
  });

  const OTHER = '/srv/other';
  const TOPIC = {
    name: 'refs/heads/topic',
    short: 'topic',
    kind: { kind: 'local_branch' },
    target: frameOids[0] ?? 'a'.repeat(40),
    peeled: null,
    upstream: null,
    ahead: 0,
    behind: 0,
    row: 0,
  };

  /** Two tabs, the first in front, each repository answering for itself. */
  function twoTabs(over: Record<string, unknown> = {}) {
    const both = {
      tabs: [
        { id: 1, path: REPO, group: null },
        { id: 2, path: OTHER, group: null },
      ],
      groups: [],
    };
    let active = 1;
    const base = answers();
    const table = answers({
      session_get: () => ({ ...both, active }),
      tab_open: () => ({ ...both, active }),
      tab_activate: (args: { id: number }) => {
        active = args.id;
        return { ...both, active };
      },
      open_repo: (args: { path: string }) => ({
        ...(base.open_repo as object),
        path: args.path,
        gitDir: `${args.path}/.git`,
      }),
      repo_refs: [TOPIC],
      ...over,
    });
    invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
      if (!(cmd in table)) throw new Error(`unstubbed command ${cmd}`);
      const answer = table[cmd];
      if (answer instanceof Error) throw answer;
      return typeof answer === 'function' ? (answer as (a: unknown) => unknown)(args) : answer;
    });
  }

  function sentActions(): Array<[string, string]> {
    return invoke.mock.calls
      .filter(([cmd]) => cmd === 'repo_action')
      .map(([, a]) => [
        (a as { action: { kind: string } }).action.kind,
        (a as { path: string }).path,
      ]);
  }

  async function otherLoaded() {
    await waitFor(() => {
      const loaded = invoke.mock.calls.some(
        ([cmd, a]) => cmd === 'repo_refs' && (a as { path?: string }).path === OTHER,
      );
      if (!loaded) throw new Error('the second tab has not loaded');
    });
  }

  async function menuItem(container: HTMLElement, label: string): Promise<HTMLButtonElement> {
    const dots = await waitFor(() => {
      const found = container.querySelector('[title="What can be done with topic"]');
      if (!found) throw new Error('no topic yet');
      return found as HTMLElement;
    });
    await fireEvent.click(dots);
    return waitFor(() => {
      const found = [...container.querySelectorAll('.menu .label')].find(
        (e) => e.textContent?.trim() === label,
      );
      if (!found) throw new Error(`no ${label} yet`);
      return found.closest('button') as HTMLButtonElement;
    });
  }

  /**
   * A question is about the repository it was asked in. Another tab chosen under it from the
   * keyboard left it up, and answering it deleted, reset or checked out in the other one.
   */
  it('puts a question away when another tab is chosen under it', async () => {
    twoTabs({
      repo_action: (a: { action: { kind: string } }) => ({
        what: a.action.kind,
        conflicted: false,
        message: '',
        stopped: false,
      }),
    });
    const { container } = render(App);
    await waitFor(() => {
      if (container.querySelectorAll('li.row').length === 0) throw new Error('no rows yet');
    });
    await fireEvent.click(await menuItem(container, 'Delete topic…'));
    const dialog = await waitFor(() => {
      const found = container.querySelector('[role="dialog"]');
      if (!found) throw new Error('no question yet');
      return found as HTMLElement;
    });
    await fireEvent.keyDown((document.activeElement as HTMLElement | null) ?? dialog, {
      key: 'Tab',
      code: 'Tab',
      ctrlKey: true,
      bubbles: true,
    });
    await otherLoaded();
    await waitFor(() => {
      if (container.querySelector('[role="dialog"]')) throw new Error('still asking');
    });
    expect(sentActions().map(([kind]) => kind)).not.toContain('branchDelete');
  });

  /**
   * A checkout reads its repository again afterwards and puts it in front. One that finished
   * reloading after another tab was chosen put the first repository back under the second
   * tab's name, and every action after it went there.
   */
  it('leaves the tab in front alone when a checkout finishes reloading late', async () => {
    let checkedOut = false;
    let release: () => void = () => undefined;
    const hold = new Promise<void>((resolve) => {
      release = resolve;
    });
    twoTabs({
      repo_status: async (a: { path: string }) => {
        if (a.path === REPO && checkedOut) await hold;
        return { entries: [], conflicted: [] };
      },
      repo_action: (a: { action: { kind: string } }) => {
        if (a.action.kind === 'checkout') checkedOut = true;
        return { what: a.action.kind, conflicted: false, message: '', stopped: false };
      },
    });
    const { container } = render(App);
    await waitFor(() => {
      if (container.querySelectorAll('li.row').length === 0) throw new Error('no rows yet');
    });
    await fireEvent.click(await menuItem(container, 'Checkout topic'));
    await waitFor(() => {
      if (!sentActions().some(([kind]) => kind === 'checkout')) throw new Error('not yet');
    });
    await fireEvent.keyDown(document.body, { key: 'Tab', code: 'Tab', ctrlKey: true });
    await otherLoaded();
    release();
    await new Promise((resolve) => setTimeout(resolve, 200));

    await fireEvent.keyDown(window, { key: 'l', ctrlKey: true });
    await waitFor(() => {
      if (!sentActions().some(([kind]) => kind === 'fetch')) throw new Error('no fetch yet');
    });
    expect(sentActions().find(([kind]) => kind === 'fetch')?.[1]).toBe(OTHER);
  });

  /**
   * Taking work along is three actions — stash, check out, put back — and each took the
   * repository of whichever tab was in front when it started. Another tab chosen during the
   * checkout had the stash put back into it, and the work stayed stashed where it was made.
   */
  it('finishes a chain of steps in the repository it started in', async () => {
    const other = '/srv/other';
    const both = {
      tabs: [
        { id: 1, path: REPO, group: null },
        { id: 2, path: other, group: null },
      ],
      groups: [],
    };
    const base = answers();
    const table = answers({
      session_get: { ...both, active: 1 },
      tab_open: { ...both, active: 1 },
      tab_activate: { ...both, active: 2 },
      open_repo: (args: { path: string }) => ({
        ...(base.open_repo as object),
        path: args.path,
        gitDir: `${args.path}/.git`,
      }),
      repo_refs: [
        {
          name: 'refs/heads/topic',
          short: 'topic',
          kind: { kind: 'local_branch' },
          target: frameOids[0] ?? 'a'.repeat(40),
          peeled: null,
          upstream: null,
          ahead: 0,
          behind: 0,
          row: 0,
        },
      ],
    });
    let stashed = false;
    let finish: (value: unknown) => void = () => undefined;
    const sent: Array<[string, string | undefined]> = [];
    invoke.mockImplementation(
      async (cmd: string, args: { path?: string; action?: { kind: string } } = {}) => {
        if (cmd === 'repo_action') {
          const kind = args.action?.kind ?? '';
          sent.push([kind, args.path]);
          if (kind === 'stashPush') stashed = true;
          if (kind === 'checkout' && !stashed) {
            throw new Error(
              'git checkout exited with 1: error: Your local changes to the following files ' +
                'would be overwritten by checkout:\n\tCHANGES.md\nPlease commit your changes or ' +
                'stash them before you switch branches.\nAborting',
            );
          }
          if (kind === 'checkout') {
            return new Promise((resolve) => {
              finish = resolve;
            });
          }
          return { what: kind, conflicted: false, message: '', stopped: false };
        }
        if (!(cmd in table)) throw new Error(`unstubbed command ${cmd}`);
        const answer = table[cmd];
        return typeof answer === 'function' ? answer(args) : answer;
      },
    );

    const view = render(App);
    const container = view.container;
    await waitFor(() => {
      if (container.querySelectorAll('li.row').length === 0) throw new Error('no rows yet');
    });
    const dots = await waitFor(() => {
      const found = container.querySelector('[title="What can be done with topic"]');
      if (!found) throw new Error('no topic yet');
      return found as HTMLElement;
    });
    await fireEvent.click(dots);
    const checkout = await waitFor(() => {
      const found = [...container.querySelectorAll('.menu .label')].find(
        (e) => e.textContent?.trim() === 'Checkout topic',
      );
      if (!found) throw new Error('no checkout yet');
      return found.closest('button') as HTMLButtonElement;
    });
    await fireEvent.click(checkout);
    const dialog = await waitFor(() => {
      const found = container.querySelector('[role="dialog"]');
      if (!found) throw new Error('no question yet');
      return found as HTMLElement;
    });
    const take = [...dialog.querySelectorAll('button')].find(
      (b) => b.textContent?.trim() === 'Take them along',
    );
    await fireEvent.click(take as HTMLElement);
    await waitFor(() => {
      if (sent.filter(([kind]) => kind === 'checkout').length < 2) throw new Error('not yet');
    });

    const tabs = [...container.querySelectorAll('nav.bar .tab .pick')];
    await fireEvent.click(tabs[1] as HTMLElement);
    await waitFor(() => {
      const loaded = invoke.mock.calls.some(
        ([cmd, a]) => cmd === 'repo_refs' && (a as { path?: string }).path === other,
      );
      if (!loaded) throw new Error('the second tab has not loaded');
    });
    finish({ what: 'checkout topic', message: '', conflicted: false, stopped: false });
    await waitFor(() => {
      if (sent.at(-1)?.[0] !== 'stashApply') throw new Error('not put back yet');
    });
    expect(sent.map(([, path]) => path)).toEqual([REPO, REPO, REPO, REPO]);
  });
});

describe('a reload that finishes after another tab is in front', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  const OTHER_TAB = '/srv/other';

  function branch(short: string) {
    return {
      name: `refs/heads/${short}`,
      short,
      kind: { kind: 'local_branch' },
      target: frameOids[0] ?? 'a'.repeat(40),
      peeled: null,
      upstream: null,
      ahead: 0,
      behind: 0,
      row: 0,
    };
  }

  function twoTabsHeld(over: Record<string, unknown>, hook: (cmd: string, args: Record<string, unknown>) => Promise<unknown> | undefined) {
    const both = {
      tabs: [
        { id: 1, path: REPO, group: null },
        { id: 2, path: OTHER_TAB, group: null },
      ],
      groups: [],
    };
    let active = 1;
    const base = answers();
    const table = answers({
      session_get: () => ({ ...both, active }),
      tab_open: () => ({ ...both, active }),
      tab_activate: (a: { id: number }) => { active = a.id; return { ...both, active }; },
      open_repo: (args: { path: string }) => ({
        ...(base.open_repo as object),
        path: args.path,
        gitDir: `${args.path}/.git`,
      }),
      repo_refs: (args: { path: string }) => [branch(args.path === REPO ? 'only-in-one' : 'only-in-two')],
      repo_action: (a: { action: { kind: string } }) => ({ what: a.action.kind, conflicted: false, message: '', stopped: false }),
      ...over,
    });
    invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
      const held = hook(cmd, args);
      if (held) await held;
      if (!(cmd in table)) throw new Error(`unstubbed command ${cmd}`);
      const answer = table[cmd];
      if (answer instanceof Error) throw answer;
      return typeof answer === 'function' ? (answer as (a: unknown) => unknown)(args) : answer;
    });
  }

  /**
   * A commit reads everything again afterwards, the graph included, which on a large
   * repository takes seconds. Another tab chosen during it had the first repository's branches
   * and undo land under the second tab's name, and a branch deleted from that list was deleted
   * in the second repository.
   */
  it('keeps a commit\'s reload out of a tab chosen during it', async () => {
    let committed = false;
    let release: () => void = () => undefined;
    const hold = new Promise<void>((r) => { release = r; });
    twoTabsHeld(
      {
        repo_status: {
          entries: [{ path: 'a.txt', staged: 'modified', worktree: null, conflict: null }],
          conflicted: [],
        },
        commit_staged: { entries: [], conflicted: [] },
      },
      (cmd, args) => {
        if (cmd === 'commit_staged') committed = true;
        if (cmd === 'repo_status' && args.path === REPO && committed) return hold;
        return undefined;
      },
    );
    const { container } = render(App);
    await waitFor(() => {
      if (!container.querySelector('button.row.wip')) throw new Error('no wip');
    });
    await fireEvent.click(container.querySelector('button.row.wip') as HTMLButtonElement);
    await waitFor(() => {
      if (!container.querySelector('input.summary')) throw new Error('no staging panel yet');
    });
    const summary = container.querySelector('input.summary') as HTMLInputElement;
    summary.value = 'msg';
    await fireEvent.input(summary);
    await fireEvent.keyDown(summary, { key: 'Enter', ctrlKey: true });
    await waitFor(() => { if (!committed) throw new Error('no commit'); });
    await new Promise((r) => setTimeout(r, 20));
    await fireEvent.keyDown(document.body, { key: 'Tab', code: 'Tab', ctrlKey: true });
    await waitFor(() => {
      const loaded = invoke.mock.calls.some(
        ([cmd, a]) => cmd === 'repo_refs' && (a as { path?: string }).path === OTHER_TAB,
      );
      if (!loaded) throw new Error('the second tab has not loaded');
    });
    await new Promise((r) => setTimeout(r, 200));
    const mark = invoke.mock.calls.length;
    release();
    await new Promise((r) => setTimeout(r, 400));
    const later = invoke.mock.calls
      .slice(mark)
      .filter(([, a]) => (a as { path?: string } | undefined)?.path === REPO)
      .map(([cmd]) => cmd as string);
    expect(later).not.toContain('repo_refs');
    expect(later).not.toContain('repo_journal');
    const names = [...container.querySelectorAll('[title^="What can be done with"]')].map((e) =>
      e.getAttribute('title'),
    );
    expect(names).toEqual(['What can be done with only-in-two']);
  });
});

describe('a request made by the action that shows the panel', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  it('scrolls the section a rail icon stands for into view', async () => {
    const scrolled: Element[] = [];
    const was = Element.prototype.scrollIntoView;
    Element.prototype.scrollIntoView = function (this: Element) {
      scrolled.push(this);
    };
    try {
      const { container } = await shell();
      await fireEvent.click(container.querySelector('[aria-label="Left panel"]') as HTMLButtonElement);
      await waitFor(() => {
        if (!container.querySelector('nav.rail')) throw new Error('no rail yet');
      });
      await fireEvent.click(container.querySelector('nav.rail [aria-label="Tags"]') as HTMLElement);
      await waitFor(() => {
        if (!container.querySelector('aside')) throw new Error('the panel is not back');
      });
      await new Promise((r) => setTimeout(r, 50));
      const tags = container.querySelector('section[data-section="tags"]');
      expect(tags).not.toBeNull();
      expect(scrolled, 'the tags section was scrolled into view').toContain(tags);
    } finally {
      Element.prototype.scrollIntoView = was;
    }
  });

  it('puts the caret in the message when Ctrl+Shift+M is pressed with a commit selected', async () => {
    const { container } = await shell({
      repo_status: {
        entries: [{ path: 'a.txt', staged: 'modified', worktree: null, conflict: null }],
        conflicted: [],
      },
    });
    const row = container.querySelectorAll('li.row')[1] as HTMLElement;
    await fireEvent.click(row.querySelector('button.hit') as HTMLButtonElement);
    await waitFor(() => {
      if (!row.classList.contains('selected')) throw new Error('not selected yet');
    });
    expect(container.querySelector('input.summary'), 'no staging panel while a commit is selected').toBeNull();

    await fireEvent.keyDown(window, { key: 'M', ctrlKey: true, shiftKey: true });
    const summary = await waitFor(() => {
      const found = container.querySelector('input.summary');
      if (!found) throw new Error('no staging panel yet');
      return found;
    });
    await new Promise((r) => setTimeout(r, 50));
    expect(document.activeElement).toBe(summary);
  });
});

describe('a request made while its panel is away', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  /**
   * Left waiting, a request was answered whenever the panel next appeared: `/` pressed with
   * the branch panel on the rail put the caret in the filter minutes later, on another tab.
   */
  it('shows the branch panel for /, and the panel does not take the caret again later', async () => {
    const { container } = await shell();
    await fireEvent.click(container.querySelector('[aria-label="Left panel"]') as HTMLButtonElement);
    await waitFor(() => {
      if (!container.querySelector('nav.rail')) throw new Error('no rail yet');
    });
    await fireEvent.keyDown(window, { key: '/' });
    const filter = await waitFor(() => {
      const found = container.querySelector('.filter');
      if (!found) throw new Error('the panel is not shown');
      return found;
    });
    await waitFor(() => expect(document.activeElement).toBe(filter));

    (document.activeElement as HTMLElement | null)?.blur();
    // Away to the rail, then hidden, then back.
    for (let i = 0; i < 3; i += 1) {
      await fireEvent.keyDown(window, { key: '\\', ctrlKey: true });
    }
    const again = await waitFor(() => {
      const found = container.querySelector('.filter');
      if (!found) throw new Error('the panel is not back');
      return found;
    });
    await new Promise((r) => setTimeout(r, 50));
    expect(document.activeElement).not.toBe(again);
  });

  it('shows the right panel for Ctrl+Shift+M, and a later look at the working copy leaves the caret alone', async () => {
    const { container } = await shell({
      repo_status: {
        entries: [{ path: 'a.txt', staged: 'modified', worktree: null, conflict: null }],
        conflicted: [],
      },
    });
    await fireEvent.keyDown(window, { key: 'k', ctrlKey: true });
    await waitFor(() => expect(container.querySelector('input.summary')).toBeNull());
    await fireEvent.keyDown(window, { key: 'M', ctrlKey: true, shiftKey: true });
    const summary = await waitFor(() => {
      const found = container.querySelector('input.summary');
      if (!found) throw new Error('the panel is not shown');
      return found;
    });
    await waitFor(() => expect(document.activeElement).toBe(summary));

    (document.activeElement as HTMLElement | null)?.blur();
    const row = container.querySelectorAll('li.row')[1] as HTMLElement;
    await fireEvent.click(row.querySelector('button.hit') as HTMLButtonElement);
    await fireEvent.click(container.querySelector('button.row.wip') as HTMLButtonElement);
    const later = await waitFor(() => {
      const found = container.querySelector('input.summary');
      if (!found) throw new Error('no staging panel');
      return found;
    });
    await new Promise((r) => setTimeout(r, 50));
    expect(document.activeElement).not.toBe(later);
  });
});

describe('the keys that ask for a panel, under something in front', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  function refusingPush() {
    return {
      repo_action: (args: { action: { kind: string } }) =>
        args.action.kind === 'push'
          ? {
              what: 'push',
              conflicted: false,
              stopped: false,
              message: 'refs/heads/master -> refs/heads/master [rejected] (non-fast-forward)',
            }
          : { what: args.action.kind, conflicted: false, stopped: false, message: '' },
      unpushed_merges: false,
      repo_refs: masterFollowsOrigin(),
      force_plan: MASTER_PLAN,
    };
  }

  async function refusedDialog(container: HTMLElement): Promise<HTMLElement> {
    await fireEvent.click(container.querySelector('[aria-label="Push"]') as HTMLButtonElement);
    return waitFor(() => {
      const found = document.querySelector('[role="dialog"]');
      if (!found) throw new Error('no dialog yet');
      return found as HTMLElement;
    });
  }

  /**
   * `/` under the question a refused push asks moved the caret into the branch filter, and the
   * Enter that ended the name typed there answered the question with its first choice.
   */
  it('leaves the caret in a dialog when / or Ctrl+Shift+M is pressed under it', async () => {
    const { container } = await shell(refusingPush());
    await fireEvent.click(container.querySelector('[aria-label="Left panel"]') as HTMLButtonElement);
    await waitFor(() => {
      if (!container.querySelector('nav.rail')) throw new Error('no rail yet');
    });
    const dialog = await refusedDialog(container);
    await waitFor(() => expect(dialog.contains(document.activeElement)).toBe(true));

    await fireEvent.keyDown(document.activeElement ?? window, { key: '/' });
    await fireEvent.keyDown(document.activeElement ?? window, { key: 'M', ctrlKey: true, shiftKey: true });
    await new Promise((r) => setTimeout(r, 50));

    expect(container.querySelector('nav.rail'), 'the branch panel stays on its rail').not.toBeNull();
    expect(dialog.contains(document.activeElement)).toBe(true);
  });

  it('asks for nothing from the start page', async () => {
    const view = await shell({
      start_page: { recent: [], cloneDefault: '/home/me' },
      ssh_keys: [],
      repo_status: {
        entries: [{ path: 'a.txt', staged: 'modified', worktree: null, conflict: null }],
        conflicted: [],
      },
    });
    await fireEvent.keyDown(window, { key: 't', ctrlKey: true });
    await waitFor(() => {
      if (!view.container.querySelector('.start')) throw new Error('no start page yet');
    });
    (document.activeElement as HTMLElement | null)?.blur();
    await fireEvent.keyDown(document.body, { key: '/' });
    await fireEvent.keyDown(document.body, { key: 'M', ctrlKey: true, shiftKey: true });

    (document.activeElement as HTMLElement | null)?.blur();
    await fireEvent.keyDown(document.body, { key: 'Escape' });
    await waitFor(() => {
      if (view.container.querySelector('.start')) throw new Error('still on the start page');
      if (view.container.querySelectorAll('li.row').length === 0) throw new Error('no rows yet');
    });
    await new Promise((r) => setTimeout(r, 50));
    const filter = view.container.querySelector('.filter');
    const summary = view.container.querySelector('input.summary');
    expect(document.activeElement === filter || (summary !== null && document.activeElement === summary)).toBe(false);
  });

  it('opens no commit box in a bare repository', async () => {
    const { container } = await shell({
      open_repo: {
        path: REPO,
        gitDir: REPO,
        gitVersion: '2.43.0',
        head: { kind: 'branch', name: 'master' },
        state: 'clean',
        commitGraph: true,
        isBare: true,
      },
    });
    await fireEvent.keyDown(window, { key: 'k', ctrlKey: true });
    await fireEvent.keyDown(window, { key: 'M', ctrlKey: true, shiftKey: true });
    await new Promise((r) => setTimeout(r, 100));
    expect(container.querySelector('input.summary')).toBeNull();
  });
});

describe('a gone tab put back', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  it('opens again when its folder is back and Try again is pressed', async () => {
    const okOpen = answers().open_repo as Record<string, unknown>;
    let back = false;
    const session = () => ({ tabs: [{ id: 1, path: REPO, group: null, missing: !back }], active: 1, groups: [] });
    wire({
      initial_repo: '.',
      open_repo: (args: { path: string }) => {
        if (!back) throw new Error(`not a git repository: ${REPO}`);
        return { ...okOpen, path: args.path };
      },
      session_get: session,
      tab_open: session,
      tab_activate: session,
    });
    const view = render(App);
    await waitFor(() => {
      if (!(view.container.textContent ?? '').includes('is not where it was')) throw new Error('no gone page yet');
    });
    // The folder is put back, and, as the page says, tried again.
    back = true;
    const retry = [...view.container.querySelectorAll('button')].find((b) => b.textContent?.trim() === 'Try again');
    await fireEvent.click(retry as HTMLElement);
    await waitFor(
      () => {
        if ((view.container.textContent ?? '').includes('is not where it was')) throw new Error('still gone');
        if (view.container.querySelectorAll('li.row').length === 0) throw new Error('no rows yet');
      },
      { timeout: 1500 },
    );
  });
});

describe('a gone tab chosen again', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  it('opens again when another tab is chosen and then this one', async () => {
    const other = { id: 2, path: '/other', group: null, missing: false };
    const away = { tabs: [{ id: 1, path: REPO, group: null, missing: true }, other], active: 1, groups: [] };
    const okOpen = answers().open_repo as Record<string, unknown>;
    let back = false;
    wire({
      open_repo: (args: { path: string }) => {
        if (args.path === REPO && !back) throw new Error(`not a git repository: ${REPO}`);
        return { ...okOpen, path: args.path };
      },
      initial_repo: '.',
      session_get: () => ({ ...away, tabs: away.tabs.map((t) => (t.id === 1 ? { ...t, missing: !back } : t)) }),
      tab_open: away,
      tab_activate: (args: { id: number }) => ({ ...away, active: args.id }),
    });
    const view = render(App);
    await waitFor(() => {
      if (!(view.container.textContent ?? '').includes('is not where it was')) throw new Error('no gone page yet');
    });
    back = true;
    const picks = [...view.container.querySelectorAll('button.pick')] as HTMLElement[];
    await fireEvent.click(picks[1] as HTMLElement);
    await new Promise((r) => setTimeout(r, 100));
    await fireEvent.click(picks[0] as HTMLElement);
    await waitFor(
      () => {
        if ((view.container.textContent ?? '').includes('is not where it was')) throw new Error('still gone');
        if (view.container.querySelectorAll('li.row').length === 0) throw new Error('no rows yet');
      },
      { timeout: 1500 },
    );
  });
});

describe('a refused push among everything else going on', () => {
  const BEHIND = 'refs/heads/feature -> refs/heads/feature [rejected] (non-fast-forward)';
  const lease = { remote: 'origin', branch: 'feature', expect: 'a'.repeat(40), tip: 'b'.repeat(40), urls: ['/srv/origin.git'] };

  function onFeature() {
    const ref = (name: string, short: string, kind: Record<string, string>, row: number) => ({
      name,
      short,
      kind,
      target: frameOids[row] ?? 'c'.repeat(40),
      peeled: null,
      upstream: name === 'refs/heads/feature' ? 'origin/feature' : null,
      ahead: 0,
      behind: 0,
      row,
    });
    return {
      open_repo: {
        path: REPO,
        gitDir: `${REPO}/.git`,
        gitVersion: '2.43.0',
        head: { kind: 'branch', name: 'feature' },
        state: 'clean',
        commitGraph: true,
      },
      repo_refs: [
        ref('refs/heads/feature', 'feature', { kind: 'local_branch' }, 0),
        ref('refs/remotes/origin/feature', 'origin/feature', { kind: 'remote_branch', remote: 'origin' }, 1),
      ],
    };
  }

  const sent = () =>
    invoke.mock.calls
      .filter(([cmd]) => cmd === 'repo_action')
      .map(([, args]) => (args as { action: { kind: string } }).action);
  const toolbarPush = (container: HTMLElement) =>
    [...container.querySelectorAll('.actions button')].find(
      (b) => b.textContent?.trim() === 'Push',
    ) as HTMLButtonElement;
  const question = (container: HTMLElement) =>
    waitFor(() => {
      const d = [...container.querySelectorAll('[role="dialog"]')].find((x) =>
        x.textContent?.includes('The remote refused it'),
      );
      if (!d) throw new Error('no question');
      return d as HTMLElement;
    });
  const slowRefusal = (args: { action: { kind: string } }) =>
    args.action.kind === 'push'
      ? new Promise((resolve) =>
          setTimeout(() => resolve({ what: 'push', conflicted: true, stopped: false, message: BEHIND }), 80),
        )
      : { what: args.action.kind, conflicted: false, stopped: false, message: '' };

  it('puts a tab menu away for the question, leaving it the focus', async () => {
    // The tab bar's menu stayed drawn over the question with the focus moved off its row, so
    // an Enter meant for the row answered the question.
    const { container } = await shell({
      ...onFeature(),
      force_plan: { lease, replaces: { kind: 'unproven' } },
      unpushed_merges: false,
      repo_action: slowRefusal,
    });
    await fireEvent.click(toolbarPush(container));
    await fireEvent.contextMenu(container.querySelector('.tab') as HTMLElement);
    await waitFor(() => expect(container.querySelector('[role="menu"]')).not.toBeNull());
    const dialog = await question(container);
    await new Promise((r) => setTimeout(r, 30));

    expect(container.querySelector('[role="menu"]'), 'a menu drawn over the question').toBeNull();
    expect(dialog.contains(document.activeElement), 'the focus is in the question').toBe(true);
  });

  it('draws the question above a sheet that was open when it came', async () => {
    // The clean-up sheet, later in the page at the same depth, was drawn over the question
    // while Enter and Escape went to the question beneath it.
    const { container } = await shell({
      ...onFeature(),
      force_plan: { lease, replaces: { kind: 'unproven' } },
      unpushed_merges: false,
      branches_merged: ['old-one'],
      // Long enough for the sheet to open first: one cannot open beneath a question.
      repo_action: (args: { action: { kind: string } }) =>
        args.action.kind === 'push'
          ? new Promise((resolve) =>
              setTimeout(() => resolve({ what: 'push', conflicted: true, stopped: false, message: BEHIND }), 400),
            )
          : { what: args.action.kind, conflicted: false, stopped: false, message: '' },
    });
    await fireEvent.click(toolbarPush(container));
    await fireEvent.keyDown(window, { key: 'p', ctrlKey: true });
    const box = await waitFor(() => {
      const found = container.querySelector<HTMLInputElement>('input[aria-label="Command palette"]');
      if (!found) throw new Error('no palette');
      return found;
    });
    await fireEvent.input(box, { target: { value: 'clean up branches' } });
    await fireEvent.keyDown(box, { key: 'Enter' });
    const sheet = await waitFor(() => {
      const found = container.querySelector<HTMLElement>('[aria-labelledby="cleanup-title"]');
      if (!found) throw new Error('no clean-up sheet');
      return found;
    });
    const dialog = await question(container);
    await new Promise((r) => setTimeout(r, 30));

    const depth = (e: Element | null) => Number(getComputedStyle(e as HTMLElement).zIndex);
    expect(depth(dialog.closest('.scrim'))).toBeGreaterThan(depth(sheet.closest('.scrim')));
    expect(dialog.contains(document.activeElement), 'the focus is in the question').toBe(true);
  });

  it('opens no clean-up sheet beneath a question that came while the branches were read', async () => {
    // The sheet came up under the question, drawn beneath it but holding its keys: Enter did
    // nothing there, and Tab and Enter reached "Delete" behind it.
    const { container } = await shell({
      ...onFeature(),
      force_plan: { lease, replaces: { kind: 'unproven' } },
      unpushed_merges: false,
      branches_merged: () => new Promise((resolve) => setTimeout(() => resolve(['old-one']), 300)),
      repo_action: (args: { action: { kind: string } }) =>
        args.action.kind === 'push'
          ? new Promise((resolve) =>
              setTimeout(() => resolve({ what: 'push', conflicted: true, stopped: false, message: BEHIND }), 100),
            )
          : { what: args.action.kind, conflicted: false, stopped: false, message: '' },
    });
    await fireEvent.click(toolbarPush(container));
    await fireEvent.keyDown(window, { key: 'p', ctrlKey: true });
    const box = await waitFor(() => {
      const found = container.querySelector<HTMLInputElement>('input[aria-label="Command palette"]');
      if (!found) throw new Error('no palette');
      return found;
    });
    await fireEvent.input(box, { target: { value: 'clean up branches' } });
    await fireEvent.keyDown(box, { key: 'Enter' });
    const dialog = await question(container);
    await new Promise((r) => setTimeout(r, 400));

    expect(container.querySelector('[aria-labelledby="cleanup-title"]')).toBeNull();
    expect(dialog.contains(document.activeElement), 'the focus is in the question').toBe(true);
  });

  it('opens no account sheet beneath a question that came while the server was placed', async () => {
    // The sheet opened after "What runs it?" was answered and the answer was kept, by which time
    // a refused push had asked its question: drawn beneath it, the sheet held its keys.
    const { container } = await shell({
      ...onFeature(),
      hosting_status: { host: null, detail: null, token: 'none', unplaced: 'git.example.invalid' },
      hosting_declare: () =>
        new Promise((resolve) =>
          setTimeout(
            () =>
              resolve({
                host: { kind: 'gitea', origin: 'https://git.example.invalid', owner: 'ada', repo: 'notes' },
                detail: null,
                token: 'none',
              }),
            300,
          ),
        ),
      force_plan: { lease, replaces: { kind: 'unproven' } },
      unpushed_merges: false,
      repo_action: (args: { action: { kind: string } }) =>
        args.action.kind === 'push'
          ? new Promise((resolve) =>
              setTimeout(() => resolve({ what: 'push', conflicted: true, stopped: false, message: BEHIND }), 150),
            )
          : { what: args.action.kind, conflicted: false, stopped: false, message: '' },
    });
    const place = await waitFor(() => {
      const found = container.querySelector<HTMLButtonElement>('button[title="Say what git.example.invalid runs"]');
      if (!found) throw new Error('no server to place');
      return found;
    });
    await fireEvent.click(toolbarPush(container));
    await fireEvent.click(place);
    const what = await waitFor(() => {
      const found = [...container.querySelectorAll('[role="dialog"] button')].find(
        (b) => b.textContent?.trim() === 'Gitea or Forgejo',
      );
      if (!found) throw new Error('no question');
      return found as HTMLButtonElement;
    });
    await fireEvent.click(what);
    const dialog = await question(container);
    await new Promise((r) => setTimeout(r, 400));

    expect(container.querySelector('[aria-label="Gitea account"]')).toBeNull();
    expect(dialog.contains(document.activeElement), 'the focus is in the question').toBe(true);
  });

  // Both are drawn above a question: the search took its first click, and Escape in either
  // answered the question with Cancel while it stayed hidden beneath them.
  const popups = {
    search: async (container: HTMLElement) =>
      fireEvent.click(container.querySelector('button.find') as HTMLElement),
    picker: async (container: HTMLElement) => {
      await fireEvent.contextMenu(container.querySelector('.tab') as HTMLElement);
      const item = await waitFor(() => {
        const found = [...container.querySelectorAll('.menu .label')].find(
          (e) => e.textContent?.trim() === 'Change icon…',
        );
        if (!found) throw new Error('no item');
        return found.closest('button') as HTMLButtonElement;
      });
      await fireEvent.click(item);
    },
  };
  for (const [which, open] of Object.entries(popups)) {
    it(`puts the tab ${which} away for the question, leaving it the focus`, async () => {
      const { container } = await shell({
        ...onFeature(),
        force_plan: { lease, replaces: { kind: 'unproven' } },
        unpushed_merges: false,
        repo_action: slowRefusal,
      });
      await fireEvent.click(toolbarPush(container));
      await open(container);
      await waitFor(() => expect(container.querySelector('.finder, .picker')).not.toBeNull());
      const dialog = await question(container);
      await new Promise((r) => setTimeout(r, 30));

      expect(container.querySelector('.finder, .picker'), `the ${which} drawn over the question`).toBeNull();
      expect(dialog.contains(document.activeElement), 'the focus is in the question').toBe(true);
    });
  }

  it('keeps the tag notice when its replacement is turned away with another tab in front', async () => {
    // The replacement, refused once the other tab was in front, read as done, and took down
    // the notice that the remote kept its own v1.
    const OTHER = '/other';
    let active = 1;
    const session = () => ({
      tabs: [
        { id: 1, path: REPO, group: null },
        { id: 2, path: OTHER, group: null },
      ],
      active,
      groups: [],
    });
    const { container } = await shell({
      session_get: () => session(),
      tab_open: () => session(),
      tab_activate: (args: { id: number }) => {
        active = Number(args.id);
        return session();
      },
      open_repo: (args: { path: string }) => ({
        path: args.path,
        gitDir: `${args.path}/.git`,
        gitVersion: '2.43.0',
        head: { kind: 'branch', name: 'master' },
        state: 'clean',
        commitGraph: true,
      }),
      repo_refs: (args: { path: string }) =>
        args.path === REPO
          ? [
              {
                name: 'refs/tags/v1',
                short: 'v1',
                kind: { kind: 'tag' },
                target: frameOids[0] ?? 'e'.repeat(40),
                peeled: null,
                upstream: null,
                ahead: 0,
                behind: 0,
                row: 0,
              },
            ]
          : [],
      repo_action: (args: { action: { kind: string; forceWithLease?: boolean } }) =>
        args.action.forceWithLease !== true
          ? {
              what: 'push',
              conflicted: true,
              stopped: false,
              message: 'refs/tags/v1 -> refs/tags/v1 [rejected] (already exists)',
            }
          : new Promise((resolve) =>
              setTimeout(
                () =>
                  resolve({
                    what: 'push',
                    conflicted: true,
                    stopped: false,
                    message: 'refs/tags/v1 -> refs/tags/v1 [remote rejected] (pre-receive hook declined)',
                  }),
                150,
              ),
            ),
    });
    await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'remote_list')).toBe(true));
    const pill = await waitFor(() => {
      const found = [...container.querySelectorAll('button.pill')].find((b) =>
        b.getAttribute('title')?.startsWith('v1\n'),
      );
      if (!found) throw new Error('no v1 pill');
      return found as HTMLElement;
    });
    await fireEvent.contextMenu(pill);
    const item = await waitFor(() => {
      const found = [...container.querySelectorAll('.menu .label')].find(
        (e) => e.textContent?.trim() === 'Push v1 to origin',
      );
      if (!found) throw new Error('no push item');
      return found.closest('button') as HTMLButtonElement;
    });
    await fireEvent.click(item);
    const asked = await waitFor(() => {
      const d = container.querySelector('[role="dialog"]');
      if (!d?.textContent?.includes('The remote refused it')) throw new Error('no question');
      return d as HTMLElement;
    });
    const replace = [...asked.querySelectorAll('button')].find(
      (b) => b.textContent?.trim() === 'Replace v1 on the remote',
    );
    await fireEvent.click(replace as HTMLButtonElement);
    const other = [...container.querySelectorAll('.tab .pick')].find(
      (b) => b.getAttribute('title') === OTHER,
    ) as HTMLElement;
    await fireEvent.click(other);
    await new Promise((r) => setTimeout(r, 300));

    const toasts = [...container.querySelectorAll('.toast')].map((t) => t.textContent ?? '');
    expect(toasts.some((t) => t.includes('already exists'))).toBe(true);
  });
});

describe('a request whose push answers with another tab in front', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  it('opens no request there, nor from the tab now in front', async () => {
    // Its push was refused once another clone, where topic is its remote's, was in front:
    // that tab's branches read as the push having gone through, and the form, gone with its
    // tab, asked the host for a request of the other tab's repository.
    const other = '/srv/other';
    const both = {
      tabs: [
        { id: 1, path: REPO, group: null },
        { id: 2, path: other, group: null },
      ],
      groups: [],
    };
    let active = 1;
    let pushed = false;
    let release: () => void = () => undefined;
    const held = new Promise<void>((resolve) => {
      release = resolve;
    });
    const branch = (name: string, short: string, kind: Record<string, string>, row: number) => ({
      name,
      short,
      kind,
      target: frameOids[row] ?? 'd'.repeat(40),
      peeled: null,
      upstream: null,
      ahead: 0,
      behind: 0,
      row,
    });
    const theirs = (row: number) =>
      branch('refs/remotes/origin/topic', 'origin/topic', { kind: 'remote_branch', remote: 'origin' }, row);
    const base = answers();
    const table = answers({
      session_get: () => ({ ...both, active }),
      tab_open: () => ({ ...both, active }),
      tab_activate: (args: { id: number }) => {
        active = args.id;
        return { ...both, active };
      },
      open_repo: (args: { path: string }) => ({
        ...(base.open_repo as object),
        path: args.path,
        gitDir: `${args.path}/.git`,
      }),
      hosting_status: {
        host: { kind: 'github', origin: 'https://github.com', owner: 'ada', repo: 'notes' },
        detail: null,
        token: 'shared',
      },
      repo_refs: (args: { path: string }) =>
        args.path === REPO
          ? [
              ...masterFollowsOrigin(),
              branch('refs/heads/topic', 'topic', { kind: 'local_branch' }, 2),
              ...(pushed ? [theirs(3)] : []),
            ]
          : [
              ...masterFollowsOrigin(),
              branch('refs/heads/topic', 'topic', { kind: 'local_branch' }, 3),
              theirs(3),
            ],
      repo_action: async (args: { action: { kind: string } }) => {
        if (args.action.kind !== 'push') {
          return { what: args.action.kind, conflicted: false, stopped: false, message: '' };
        }
        await held;
        pushed = true;
        return {
          what: 'push',
          conflicted: true,
          stopped: false,
          message: 'refs/heads/topic -> refs/heads/topic [rejected] (fetch first)',
        };
      },
      force_plan: null,
      unpushed_merges: false,
      hosting_create: { number: 1, title: 'topic', url: '', state: 'open', author: '', draft: false },
    });
    invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
      if (!(cmd in table)) throw new Error(`unstubbed command ${cmd}`);
      const answer = table[cmd];
      return typeof answer === 'function' ? (answer as (x: unknown) => unknown)(args) : answer;
    });
    const { container } = render(App);
    await waitFor(() => {
      if (container.querySelectorAll('li.row').length === 0) throw new Error('no rows yet');
    });
    await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'remote_list')).toBe(true));
    await new Promise((r) => setTimeout(r, 20));
    const dots = await waitFor(() => {
      const found = container.querySelector('[title="What can be done with topic"]');
      if (!found) throw new Error('no topic yet');
      return found as HTMLElement;
    });
    await fireEvent.click(dots);
    const open = await waitFor(() => {
      const found = [...container.querySelectorAll('.menu .label')].find(
        (e) => e.textContent?.trim() === 'Open a pull request from topic',
      );
      if (!found) throw new Error('no request item');
      return found.closest('button') as HTMLButtonElement;
    });
    await fireEvent.click(open);
    const go = await waitFor(() => {
      const found = container.querySelector('button.go');
      if (!found) throw new Error('no form');
      return found as HTMLButtonElement;
    });
    await fireEvent.click(go);
    await waitFor(() => {
      if (!invoke.mock.calls.some(([cmd]) => cmd === 'repo_action')) throw new Error('no push yet');
    });

    await fireEvent.keyDown(document.activeElement ?? window, { key: 'Tab', ctrlKey: true });
    await waitFor(() => {
      const read = invoke.mock.calls.some(
        ([cmd, args]) => cmd === 'repo_refs' && (args as { path: string }).path === other,
      );
      if (!read) throw new Error('the other tab has not loaded');
    });
    await new Promise((r) => setTimeout(r, 50));
    release();
    await new Promise((r) => setTimeout(r, 150));

    expect(invoke.mock.calls.filter(([cmd]) => cmd === 'hosting_create')).toEqual([]);
  });
});

describe('what the palette and the menus offer over a sheet', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  const topicRefs = () => {
    const branch = (name: string, short: string, kind: Record<string, string>, row: number) => ({
      name,
      short,
      kind,
      target: frameOids[row] ?? 'd'.repeat(40),
      peeled: null,
      upstream: null,
      ahead: 0,
      behind: 0,
      row,
    });
    return [...masterFollowsOrigin(), branch('refs/heads/topic', 'topic', { kind: 'local_branch' }, 2)];
  };
  const withRequests = {
    hosting_status: {
      host: { kind: 'github', origin: 'https://github.com', owner: 'ada', repo: 'notes' },
      detail: null,
      token: 'shared',
    },
    repo_refs: topicRefs,
    force_plan: null,
    unpushed_merges: false,
    ssh_read: sshScopes(),
    ssh_keys: [],
    signing_read: signingScopes(),
    signing_keys: [],
    repo_identity: { name: 'Ada', email: 'ada@example.invalid' },
    repo_config_read: {},
    experimental_read: {},
    grep_code: { matches: [], more: false },
  };

  async function requestForm(container: HTMLElement) {
    await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'remote_list')).toBe(true));
    await new Promise((r) => setTimeout(r, 20));
    const dots = await waitFor(() => {
      const found = container.querySelector('[title="What can be done with topic"]');
      if (!found) throw new Error('no topic yet');
      return found as HTMLElement;
    });
    await fireEvent.click(dots);
    const open = await waitFor(() => {
      const found = [...container.querySelectorAll('.menu .label')].find(
        (e) => e.textContent?.trim() === 'Open a pull request from topic',
      );
      if (!found) throw new Error('no request item');
      return found.closest('button') as HTMLButtonElement;
    });
    await fireEvent.click(open);
    return waitFor(() => {
      const found = document.querySelector<HTMLElement>('[role="dialog"][aria-label^="New "]');
      if (!found) throw new Error('no form');
      return found;
    });
  }

  async function palette(container: HTMLElement) {
    await fireEvent.keyDown(document.activeElement ?? window, { key: 'p', ctrlKey: true });
    return waitFor(() => {
      const found = container.querySelector<HTMLInputElement>('input[aria-label="Command palette"]');
      if (!found) throw new Error('no palette');
      return found;
    });
  }

  const listed = (container: HTMLElement) =>
    [...container.querySelectorAll('[role="dialog"][data-layer="palette"] li button .label')].map(
      (o) => o.textContent ?? '',
    );

  it('offers from the palette no command whose view would open beneath the sheet', async () => {
    // Preferences, chosen over the request form, was drawn beneath it and took the keys:
    // Escape, pressed by someone looking at the form, closed the settings nobody could see.
    const { container } = await shell(withRequests);
    await requestForm(container);
    const box = await palette(container);

    await fireEvent.input(box, { target: { value: 'ssh keys and commit signing' } });

    expect(listed(container).some((label) => label.includes('SSH keys and commit signing'))).toBe(false);
    await fireEvent.input(box, { target: { value: 'fetch' } });
    expect(listed(container).some((label) => label.includes('Fetch'))).toBe(true);
  });

  it('offers no code search over Preferences, where it opened beneath and took the keys', async () => {
    const { container } = await shell(withRequests);
    await fireEvent.keyDown(window, { key: ',', ctrlKey: true });
    await waitFor(() => {
      if (!container.querySelector('.prefs')) throw new Error('no prefs');
    });
    const box = await palette(container);

    await fireEvent.input(box, { target: { value: 'search the code' } });

    expect(listed(container).some((label) => label.includes('Search the code'))).toBe(false);
    await fireEvent.input(box, { target: { value: 'fetch' } });
    expect(listed(container).some((label) => label.includes('Fetch'))).toBe(true);
  });

  it('opens no settings from the gear beneath a sheet, as Ctrl+comma opens none there', async () => {
    const view = await shell(withRequests);
    await requestForm(view.container);

    await fireEvent.click(view.getByLabelText('Settings'));
    const item = await waitFor(() => {
      const found = [...document.querySelectorAll<HTMLButtonElement>('.menu button.row')].find((b) =>
        b.textContent?.includes('Settings…'),
      );
      if (!found) throw new Error('no settings item yet');
      return found;
    });
    await fireEvent.click(item);
    await new Promise((r) => setTimeout(r, 30));

    expect(view.container.querySelector('.prefs')).toBeNull();
  });

  it('opens no settings from the gear over Recover, which is no sheet but covers the window', async () => {
    // Preferences came up beneath Recover and took the keys, and Escape closed it rather than
    // Recover; Ctrl+comma already opened nothing there.
    const view = await shell(withRequests);
    const box = await palette(view.container);
    await fireEvent.input(box, { target: { value: 'recover lost work' } });
    await fireEvent.keyDown(box, { key: 'Enter' });
    await waitFor(() => {
      if (!document.querySelector('[role="dialog"][aria-label="Recover lost work"]')) throw new Error('no recover');
    });

    await fireEvent.click(view.getByLabelText('Settings'));
    const item = await waitFor(() => {
      const found = [...document.querySelectorAll<HTMLButtonElement>('.menu button.row')].find((b) =>
        b.textContent?.includes('Settings…'),
      );
      if (!found) throw new Error('no settings item yet');
      return found;
    });
    await fireEvent.click(item);
    await new Promise((r) => setTimeout(r, 30));

    expect(view.container.querySelector('.prefs')).toBeNull();
  });

  it('opens no new tab over the request form, which took what was typed in it', async () => {
    // The start page replaced the body the form was in, and coming back opened it empty.
    const { container } = await shell(withRequests);
    const form = await requestForm(container);
    const body = form.querySelector('textarea') as HTMLTextAreaElement;
    await fireEvent.input(body, { target: { value: 'Three paragraphs explaining the change' } });

    await fireEvent.click(container.querySelector('nav button.add') as HTMLButtonElement);
    await new Promise((r) => setTimeout(r, 30));

    const still = document.querySelector<HTMLElement>('[role="dialog"][aria-label^="New "]');
    expect(still?.querySelector('textarea')?.value).toBe('Three paragraphs explaining the change');
  });

  it('opens no activity log from the status bar beneath the request form', async () => {
    const { container } = await shell(withRequests);
    await requestForm(container);

    const logs = container.querySelector<HTMLButtonElement>('button[title^="Activity logs"]');
    await fireEvent.click(logs as HTMLButtonElement);
    await new Promise((r) => setTimeout(r, 30));

    expect(document.querySelector('[role="dialog"][aria-label="Activity logs"]')).toBeNull();
  });
});

describe('where the keys go after a question, and what opens over work that waited', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });
  const BEHIND = 'refs/heads/feature -> refs/heads/feature [rejected] (non-fast-forward)';
  const lease = { remote: 'origin', branch: 'feature', expect: 'a'.repeat(40), tip: 'b'.repeat(40), urls: ['/srv/origin.git'] };

  function refusing(over: Record<string, unknown> = {}): Record<string, unknown> {
    const ref = (name: string, short: string, kind: Record<string, string>, row: number) => ({
      name, short, kind, target: frameOids[row] ?? 'c'.repeat(40), peeled: null,
      upstream: null as string | null, ahead: 0, behind: 0, row,
    });
    return {
      open_repo: { path: REPO, gitDir: `${REPO}/.git`, gitVersion: '2.43.0', head: { kind: 'branch', name: 'feature' }, state: 'clean', commitGraph: true },
      repo_refs: [
        { ...ref('refs/heads/feature', 'feature', { kind: 'local_branch' }, 0), upstream: 'origin/feature' },
        ref('refs/remotes/origin/feature', 'origin/feature', { kind: 'remote_branch', remote: 'origin' }, 1),
      ],
      force_plan: { lease, replaces: { kind: 'unproven' } },
      unpushed_merges: false,
      repo_action: () => ({ what: 'push', conflicted: true, stopped: false, message: BEHIND }),
      terminal_open: { id: 11, shell: '/bin/sh' },
      terminal_listening: null,
      terminal_resize: null,
      terminal_write: null,
      terminal_close: null,
      ...over,
    };
  }

  async function push(container: HTMLElement) {
    const button = [...container.querySelectorAll('.actions button')].find((b) => b.textContent?.trim() === 'Push');
    await fireEvent.click(button as HTMLButtonElement);
  }

  async function refusal(container: HTMLElement, not: Element | null = null): Promise<HTMLElement> {
    return waitFor(() => {
      const d = container.querySelector<HTMLElement>('[role="dialog"]');
      if (d === null || d === not || !d.textContent?.includes('The remote refused it')) throw new Error('no refusal');
      return d;
    });
  }

  async function escapeFrom(container: HTMLElement, dialog: HTMLElement) {
    await fireEvent.keyDown(dialog, { key: 'Escape' });
    await waitFor(() => expect(container.querySelector('[role="dialog"]')).toBeNull());
    await new Promise((r) => setTimeout(r, 30));
  }

  it('keep the keys in the question when a submodule key read lands beneath it', async () => {
    // The submodule's sheet focused its key picker once the read answered, behind the
    // question, and an arrow there changed the key the submodule signs in with.
    let refuse = () => {};
    let answer = () => {};
    const { container } = await shell(
      refusing({
        repo_submodules: [{ name: 'lib', path: 'lib', url: '/srv/lib.git', pinned: 'd'.repeat(40), initialised: true }],
        submodule_revision: null,
        submodule_ssh: () =>
          new Promise((r) => {
            answer = () => r({ key: null, inherited: { kind: 'appLevel' } });
          }),
        ssh_keys: [{ path: '/k/id_a', comment: 'a@example.invalid', kind: 'ed25519', fingerprint: 'SHA256:x' }],
        ssh_read_app: { useAgent: true, privateKey: '', publicKey: '', command: null, credentialHelper: '' },
        repo_action: () =>
          new Promise((r) => {
            refuse = () => r({ what: 'push', conflicted: true, stopped: false, message: BEHIND });
          }),
      }),
    );
    const dots = await waitFor(() => {
      const found = container.querySelector<HTMLElement>('[title="What can be done with this submodule"]');
      if (!found) throw new Error('no submodule row');
      return found;
    });
    await push(container);
    await fireEvent.click(dots);
    const item = await waitFor(() => {
      const found = [...container.querySelectorAll('.menu .label')].find((e) => e.textContent?.trim() === 'Choose an ssh key…');
      if (!found) throw new Error('no menu item');
      return found.closest('button') as HTMLButtonElement;
    });
    await fireEvent.click(item);
    await waitFor(() => {
      if (!container.querySelector('[role="dialog"][aria-label="Edit submodule"]')) throw new Error('no sheet');
    });
    refuse();
    const question = await waitFor(() => {
      const found = [...container.querySelectorAll<HTMLElement>('[role="dialog"]')].find((d) =>
        d.textContent?.includes('The remote refused it'),
      );
      if (!found) throw new Error('no refusal');
      return found;
    });
    answer();
    await new Promise((r) => setTimeout(r, 50));

    expect(question.isConnected, 'the question is still up').toBe(true);
    expect(question.contains(document.activeElement), document.activeElement?.tagName).toBe(true);
  });

  function sentKinds(): string[] {
    return invoke.mock.calls
      .filter(([cmd]) => cmd === 'repo_action')
      .map(([, args]) => (args as { action: { kind: string } }).action.kind);
  }

  for (const twice of [false, true]) {
    it(`gives the focus back to where it was after ${twice ? 'a question asked over another' : 'a question'}`, async () => {
      // Built before the one it replaced was taken down, the second question took that one's
      // panel for where the focus had been, and handed it to the page when it closed.
      const { container } = await shell(refusing());
      const row = container.querySelector('li.row button.hit') as HTMLButtonElement;
      row.focus();
      await push(container);
      const first = await refusal(container);
      if (twice) {
        await push(container);
        await refusal(container, first);
      }
      await escapeFrom(container, container.querySelector('[role="dialog"]') as HTMLElement);
      expect(document.activeElement).toBe(row);
    });
  }

  it('hands the keys back to the terminal after a refusal asked over another', async () => {
    // On the page, the keys meant for the shell went to the window: Ctrl+Z undid the last
    // operation.
    const { container } = await shell(refusing());
    const keys = await waitFor(() => {
      const t = container.querySelector<HTMLTextAreaElement>('.term textarea');
      if (!t) throw new Error('no terminal');
      return t;
    });
    keys.focus();
    await push(container);
    const first = await refusal(container);
    await push(container);
    await escapeFrom(container, await refusal(container, first));
    expect(document.activeElement).toBe(keys);
    await fireEvent.keyDown(document.activeElement ?? window, { key: 'z', ctrlKey: true });
    await new Promise((r) => setTimeout(r, 30));
    expect(sentKinds()).not.toContain('undo');
  });

  it('gives the focus back to what had it before a menu the question put away', async () => {
    const { container } = await shell(
      refusing({
        repo_action: () =>
          new Promise((resolve) =>
            setTimeout(() => resolve({ what: 'push', conflicted: true, stopped: false, message: BEHIND }), 80),
          ),
      }),
    );
    const row = container.querySelector('li.row button.hit') as HTMLButtonElement;
    await push(container);
    row.focus();
    const pill = await waitFor(() => {
      const found = container.querySelector<HTMLElement>('button.pill');
      if (!found) throw new Error('no pill');
      return found;
    });
    await fireEvent.contextMenu(pill);
    await waitFor(() => expect(container.querySelector('.menu')).not.toBeNull());
    const asked = await refusal(container);
    expect(container.querySelector('.menu')).toBeNull();
    await escapeFrom(container, asked);
    expect(document.activeElement).toBe(row);
  });

  it('gives the focus back to the row after a question asked from its menu', async () => {
    const { container } = await shell({
      repo_refs: [
        { name: 'refs/tags/v1', short: 'v1', kind: { kind: 'tag' }, target: frameOids[0] ?? 'e'.repeat(40), peeled: null, upstream: null, ahead: 0, behind: 0, row: 0 },
      ],
    });
    const row = container.querySelector('li.row button.hit') as HTMLButtonElement;
    row.focus();
    const pill = await waitFor(() => {
      const found = [...container.querySelectorAll<HTMLElement>('button.pill')].find((b) => b.getAttribute('title')?.startsWith('v1'));
      if (!found) throw new Error('no v1 pill');
      return found;
    });
    await fireEvent.contextMenu(pill);
    const item = await waitFor(() => {
      const found = [...document.querySelectorAll<HTMLElement>('.menu button.row')].find((b) => /Delete/u.test(b.textContent ?? ''));
      if (!found) throw new Error('no delete item');
      return found;
    });
    await fireEvent.click(item);
    const asked = await waitFor(() => {
      const d = container.querySelector<HTMLElement>('[role="dialog"]');
      if (!d) throw new Error('no question');
      return d;
    });
    await escapeFrom(container, asked);
    expect(document.activeElement).toBe(row);
  });

  it('does not open the clean-up sheet beneath a tab search opened while the branches were read', async () => {
    let release: (v: string[]) => void = () => undefined;
    const merged = new Promise<string[]>((r) => (release = r));
    const { container } = await shell({ branches_merged: () => merged });
    await fireEvent.keyDown(window, { key: 'p', ctrlKey: true });
    const box = await waitFor(() => {
      const found = container.querySelector<HTMLInputElement>('input[aria-label="Command palette"]');
      if (!found) throw new Error('no palette');
      return found;
    });
    await fireEvent.input(box, { target: { value: 'clean up branches' } });
    await fireEvent.keyDown(box, { key: 'Enter' });
    await waitFor(() => expect(container.querySelector('input[aria-label="Command palette"]')).toBeNull());
    await fireEvent.click(container.querySelector('button.find') as HTMLButtonElement);
    const field = await waitFor(() => {
      const f = container.querySelector<HTMLInputElement>('.finder input');
      if (!f) throw new Error('no tab search');
      return f;
    });
    field.focus();
    release(['old-one']);
    await new Promise((r) => setTimeout(r, 50));

    expect(container.querySelector('[aria-labelledby="cleanup-title"]')).toBeNull();
    expect(document.activeElement).toBe(field);
  });

  it('does not open the account sheet beneath a clean-up sheet opened while the answer was kept', async () => {
    const { container } = await shell({
      hosting_status: { host: null, detail: null, token: 'none', unplaced: 'git.example.invalid' },
      hosting_declare: () =>
        new Promise((resolve) =>
          setTimeout(
            () => resolve({ host: { kind: 'gitea', origin: 'https://git.example.invalid', owner: 'ada', repo: 'notes' }, detail: null, token: 'none' }),
            200,
          ),
        ),
      branches_merged: ['old-one'],
    });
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
    await fireEvent.keyDown(window, { key: 'p', ctrlKey: true });
    const box = await waitFor(() => {
      const found = container.querySelector<HTMLInputElement>('input[aria-label="Command palette"]');
      if (!found) throw new Error('no palette');
      return found;
    });
    await fireEvent.input(box, { target: { value: 'clean up branches' } });
    await fireEvent.keyDown(box, { key: 'Enter' });
    const sheet = await waitFor(() => {
      const found = container.querySelector<HTMLElement>('[aria-labelledby="cleanup-title"]');
      if (!found) throw new Error('no clean-up sheet');
      return found;
    });
    await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'hosting_declare')).toBe(true));
    await new Promise((r) => setTimeout(r, 300));

    expect(container.querySelector('[aria-label="Gitea account"]')).toBeNull();
    expect(sheet.contains(document.activeElement)).toBe(true);
  });

  it('takes no Enter typed elsewhere as the branch named for an issue arrives', async () => {
    // Asked once the host had answered, it started on its field with the name selected, and
    // an Enter meant for something else created the branch and checked it out.
    const { container } = await shell({
      hosting_status: {
        host: { kind: 'gitea', origin: 'https://git.example.invalid', owner: 'ada', repo: 'notes' },
        detail: null,
        token: 'stored',
      },
      hosting_issue: () =>
        new Promise((resolve) =>
          setTimeout(() => resolve({ issue: { number: 42, title: 'Fix the thing', state: 'open', webUrl: '' }, branch: '42-fix-the-thing' }), 100),
        ),
      repo_action: { what: 'x', conflicted: false, stopped: false, message: '' },
    });
    await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'hosting_status')).toBe(true));
    await fireEvent.keyDown(window, { key: 'p', ctrlKey: true });
    const box = await waitFor(() => {
      const found = container.querySelector<HTMLInputElement>('input[aria-label="Command palette"]');
      if (!found) throw new Error('no palette');
      return found;
    });
    await fireEvent.input(box, { target: { value: 'branch from an issue' } });
    await fireEvent.keyDown(box, { key: 'Enter' });
    const first = await waitFor(() => {
      const d = container.querySelector<HTMLElement>('[role="dialog"]');
      if (!d?.textContent?.includes('Create a branch from an issue')) throw new Error('no question');
      return d;
    });
    const number = first.querySelector('input') as HTMLInputElement;
    await fireEvent.input(number, { target: { value: '42' } });
    await fireEvent.keyDown(number, { key: 'Enter' });
    const named = await waitFor(() => {
      const d = container.querySelector<HTMLElement>('[role="dialog"]');
      if (!d?.textContent?.includes('Branch for: Fix the thing')) throw new Error('no name question yet');
      return d;
    });
    await new Promise((r) => setTimeout(r, 20));
    await fireEvent.keyDown(document.activeElement ?? named, { key: 'Enter' });
    await new Promise((r) => setTimeout(r, 30));

    expect(sentKinds()).not.toContain('branchCreate');
    expect(container.querySelector('[role="dialog"]')?.textContent).toContain('Branch for: Fix the thing');
  });
});

describe('keys pressed on the start page', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  it('change nothing in the repository beneath it', async () => {
    // A page with no repository on it, and the one behind it still answered: Ctrl+Shift+S
    // staged every file there, Ctrl+Z undid its last operation, Ctrl+B asked for a branch.
    const status = {
      entries: [
        { path: 'a.txt', index: 'unmodified', worktree: 'modified', oldPath: null },
        { path: 'b.txt', index: 'modified', worktree: 'unmodified', oldPath: null },
      ],
      conflicted: [],
    };
    const { container } = await shell({
      start_page: { recent: [], cloneDefault: '/home/me' },
      ssh_keys: [],
      repo_status: status,
      stage_paths: status,
      repo_action: { what: 'undo', conflicted: false, stopped: false, message: '' },
    });
    await waitFor(() => expect(invoke.mock.calls.some(([c]) => c === 'repo_status')).toBe(true));
    await fireEvent.keyDown(window, { key: 't', ctrlKey: true });
    await waitFor(() => {
      if (!container.querySelector('.start')) throw new Error('no start page yet');
    });
    (document.activeElement as HTMLElement | null)?.blur();
    invoke.mockClear();

    for (const [key, shiftKey] of [['S', true], ['U', true], ['z', false], ['y', false]] as const) {
      await fireEvent.keyDown(document.body, { key, code: `Key${key.toUpperCase()}`, ctrlKey: true, shiftKey });
    }
    await fireEvent.keyDown(document.body, { key: 'b', code: 'KeyB', ctrlKey: true });

    await new Promise((r) => setTimeout(r, 50));
    expect(container.querySelector('.start')).not.toBeNull();
    const acted = invoke.mock.calls.map(([cmd]) => cmd).filter((cmd) => /stage|repo_action/u.test(cmd));
    expect(acted).toEqual([]);
    expect(container.querySelector('[role="dialog"]')).toBeNull();
  });

  it('change nothing in the repository whose tab was the last to close', async () => {
    // Its state stays loaded behind the page: Ctrl+Z undid there out of sight, Ctrl+Shift+U
    // threw away a staging built hunk by hunk, and Ctrl+L fetched.
    const status = {
      entries: [
        { path: 'a.txt', index: 'unmodified', worktree: 'modified', oldPath: null },
        { path: 'b.txt', index: 'modified', worktree: 'unmodified', oldPath: null },
      ],
      conflicted: [],
    };
    const { container } = await shell({
      start_page: { recent: [], cloneDefault: '/home/me' },
      ssh_keys: [],
      repo_status: status,
      stage_paths: status,
      tab_close: { tabs: [], active: null, groups: [] },
      repo_action: { what: 'undo', conflicted: false, stopped: false, message: '' },
    });
    await waitFor(() => expect(invoke.mock.calls.some(([c]) => c === 'repo_status')).toBe(true));
    await fireEvent.keyDown(window, { key: 'w', code: 'KeyW', ctrlKey: true });
    await waitFor(() => {
      if (!container.querySelector('.start')) throw new Error('no start page yet');
    });
    (document.activeElement as HTMLElement | null)?.blur();
    invoke.mockClear();

    for (const [key, shiftKey] of [['S', true], ['U', true], ['z', false], ['y', false], ['l', false]] as const) {
      await fireEvent.keyDown(document.body, { key, code: `Key${key.toUpperCase()}`, ctrlKey: true, shiftKey });
    }
    await fireEvent.keyDown(document.body, { key: 'b', code: 'KeyB', ctrlKey: true });

    await new Promise((r) => setTimeout(r, 50));
    const acted = invoke.mock.calls.map(([cmd]) => cmd).filter((cmd) => /stage|repo_action/u.test(cmd));
    expect(acted).toEqual([]);
    expect(container.querySelector('[role="dialog"]')).toBeNull();
  });

  it('offer nothing in the palette that acts on the repository beneath', async () => {
    const { container } = await shell({
      start_page: { recent: [], cloneDefault: '/home/me' },
      ssh_keys: [],
      repo_action: { what: 'fetch', conflicted: false, stopped: false, message: '' },
    });
    await fireEvent.keyDown(window, { key: 't', code: 'KeyT', ctrlKey: true });
    await waitFor(() => {
      if (!container.querySelector('.start')) throw new Error('no start page yet');
    });
    (document.activeElement as HTMLElement | null)?.blur();
    await fireEvent.keyDown(document.body, { key: 'p', code: 'KeyP', ctrlKey: true });
    const field = await waitFor(() => {
      const found = document.querySelector<HTMLInputElement>('input[aria-label="Command palette"]');
      if (!found) throw new Error('no palette');
      return found;
    });
    const offered = () => [...document.querySelectorAll('.panel ul .label')].map((e) => e.textContent?.trim());
    expect(offered()).not.toContain('Fetch');
    // Recover checked out and made branches there, and the ssh panes it opens are its.
    expect(offered()).not.toContain('Recover lost work');
    expect(offered()).not.toContain('SSH keys and commit signing');
    expect(offered().some((label) => label?.startsWith('Switch to the'))).toBe(true);
    invoke.mockClear();

    await fireEvent.input(field, { target: { value: 'Fetch' } });
    await fireEvent.keyDown(field, { key: 'Enter' });

    await new Promise((r) => setTimeout(r, 50));
    expect(invoke.mock.calls.filter(([cmd]) => cmd === 'repo_action')).toEqual([]);
  });

  it('draw no toolbar or status bar for the repository whose tab was the last to close', async () => {
    // Its Undo, Fetch and Push stayed up over the page, a click from acting where no tab is.
    const { container } = await shell({
      start_page: { recent: [], cloneDefault: '/home/me' },
      ssh_keys: [],
      tab_close: { tabs: [], active: null, groups: [] },
      repo_journal: { undo: 'commit "x"', redo: null },
    });
    await waitFor(() => {
      if (!container.querySelector('button[aria-label="Undo"]')) throw new Error('no toolbar yet');
    });
    await fireEvent.keyDown(window, { key: 'w', code: 'KeyW', ctrlKey: true });
    await waitFor(() => {
      if (!container.querySelector('.start')) throw new Error('no start page yet');
    });

    expect(container.querySelector('button[aria-label="Undo"]')).toBeNull();
    expect(container.querySelector('footer.status')).toBeNull();
  });

  it('leave the panes about one repository out of Preferences once the last tab has closed', async () => {
    // They read and saved the repository whose tab had closed, its name in the header.
    const { container } = await shell({
      start_page: { recent: [], cloneDefault: '/home/me' },
      ssh_keys: [],
      tab_close: { tabs: [], active: null, groups: [] },
      experimental_read: {},
    });
    await fireEvent.keyDown(window, { key: 'w', code: 'KeyW', ctrlKey: true });
    await waitFor(() => {
      if (!container.querySelector('.start')) throw new Error('no start page yet');
    });
    (document.activeElement as HTMLElement | null)?.blur();
    invoke.mockClear();

    await fireEvent.keyDown(document.body, { key: ',', code: 'Comma', ctrlKey: true });

    const prefs = await waitFor(() => {
      const found = document.querySelector<HTMLElement>('[aria-label="Preferences"]');
      if (!found) throw new Error('no preferences');
      return found;
    });
    const panes = [...prefs.querySelectorAll('nav button.pane')].map((b) => b.textContent?.trim());
    expect(panes).toContain('General');
    expect(panes).not.toContain('SSH');
    expect(panes).not.toContain('Repository');
    expect(prefs.querySelector('header .repo')).toBeNull();
    await new Promise((r) => setTimeout(r, 50));
    expect(invoke.mock.calls.filter(([cmd]) => cmd === 'ssh_read')).toEqual([]);
  });

  it('start no shell for a repository whose tab was the last to close', async () => {
    // A hidden pane mounted for it, and its shell ran with no tab to show it in.
    const { container } = await shell({
      start_page: { recent: [], cloneDefault: '/home/me' },
      ssh_keys: [],
      tab_close: { tabs: [], active: null, groups: [] },
      terminal_open: { id: 7, shell: '/bin/sh' },
      terminal_listening: null,
      terminal_resize: null,
      terminal_write: null,
      terminal_close: null,
    });
    await fireEvent.keyDown(window, { key: 'w', code: 'KeyW', ctrlKey: true });
    await waitFor(() => {
      if (!container.querySelector('.start')) throw new Error('no start page yet');
    });
    (document.activeElement as HTMLElement | null)?.blur();
    invoke.mockClear();

    // Twice, so the pane ends up open whichever way it started.
    await fireEvent.keyDown(document.body, { key: '`', code: 'Backquote', ctrlKey: true });
    await new Promise((r) => setTimeout(r, 50));
    await fireEvent.keyDown(document.body, { key: '`', code: 'Backquote', ctrlKey: true });

    await new Promise((r) => setTimeout(r, 100));
    expect(invoke.mock.calls.filter(([cmd]) => cmd === 'terminal_open')).toEqual([]);
  });
});

describe('once the last tab has closed', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  async function palette(command: string) {
    (document.activeElement as HTMLElement | null)?.blur();
    await fireEvent.keyDown(document.body, { key: 'p', code: 'KeyP', ctrlKey: true });
    const field = await waitFor(() => {
      const found = document.querySelector<HTMLInputElement>('input[aria-label="Command palette"]');
      if (!found) throw new Error('no palette');
      return found;
    });
    await fireEvent.input(field, { target: { value: command } });
    await fireEvent.keyDown(field, { key: 'Enter' });
  }

  async function closeTheLastTab(container: HTMLElement) {
    (document.activeElement as HTMLElement | null)?.blur();
    await fireEvent.keyDown(document.body, { key: 'w', code: 'KeyW', ctrlKey: true });
    await waitFor(() => {
      if (!container.querySelector('.start')) throw new Error('no start page yet');
    });
  }

  it('takes down a sheet about its repository', async () => {
    // Recover stayed up over the start page, and its Check out checked out in the
    // repository whose tab had closed.
    const { container } = await shell({
      start_page: { recent: [], cloneDefault: '/home/me' },
      ssh_keys: [],
      tab_close: { tabs: [], active: null, groups: [] },
      repo_reflog: [
        { oid: 'd'.repeat(40), index: 1, action: 'reset: moving to HEAD~1', summary: 'lost one', time: 1_756_000_000, lost: true },
      ],
    });
    await palette('Recover lost work');
    await waitFor(() => {
      const found = document.querySelector<HTMLElement>('[aria-label="Recover lost work"]');
      if (!found?.textContent?.includes('lost one')) throw new Error('no recover yet');
    });
    const close = [...document.querySelectorAll<HTMLElement>('button')].find((b) =>
      /^Close .* \(Ctrl W\)$/u.test(b.getAttribute('aria-label') ?? ''),
    );
    if (!close) throw new Error('no tab to close');

    await fireEvent.click(close);
    await waitFor(() => {
      if (!container.querySelector('.start')) throw new Error('no start page yet');
    });

    expect(document.querySelector('[aria-label="Recover lost work"]')).toBeNull();
  });

  it('asks nothing about an operation that ends once it has closed', async () => {
    // A pull still running when the tab closed failed as diverged, and its question came up
    // over the start page: Pull, merging pulled in the closed repository.
    let fail: (e: unknown) => void = () => undefined;
    const { container } = await shell({
      start_page: { recent: [], cloneDefault: '/home/me' },
      ssh_keys: [],
      tab_close: { tabs: [], active: null, groups: [] },
      unpushed_merges: false,
      repo_action: () =>
        new Promise((_, reject) => {
          fail = reject;
        }),
    });
    const pull = container.querySelector<HTMLButtonElement>('[aria-label="Pull"]');
    if (!pull) throw new Error('no Pull');
    await fireEvent.click(pull);
    await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'repo_action')).toBe(true));
    await closeTheLastTab(container);

    fail(new Error("git pull exited with 128: hint: Diverging branches can't be fast-forwarded, you need to either:"));
    await new Promise((r) => setTimeout(r, 100));

    expect(document.querySelector('[role="dialog"]')).toBeNull();
  });

  it('stops watching its repository', async () => {
    // Left loaded, the closed repository was still watched behind the start page.
    const { container } = await shell({
      start_page: { recent: [], cloneDefault: '/home/me' },
      ssh_keys: [],
      tab_close: { tabs: [], active: null, groups: [] },
    });
    await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'watch_repo')).toBe(true));
    invoke.mockClear();

    await closeTheLastTab(container);

    await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'unwatch_repo')).toBe(true));
  });

  it('opens no sheet that was still being read for its repository', async () => {
    // Clean up branches answered after the tab closed and opened over the start page, and
    // its Delete deleted in the closed repository.
    let answer: (v: string[]) => void = () => undefined;
    const { container } = await shell({
      start_page: { recent: [], cloneDefault: '/home/me' },
      ssh_keys: [],
      tab_close: { tabs: [], active: null, groups: [] },
      repo_refs: masterFollowsOrigin(),
      branches_merged: () =>
        new Promise((r) => {
          answer = r;
        }),
    });
    await palette('Clean up branches');
    await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'branches_merged')).toBe(true));
    await closeTheLastTab(container);

    answer(['feature-x']);
    await new Promise((r) => setTimeout(r, 50));

    expect(document.querySelector('[aria-labelledby="cleanup-title"]')).toBeNull();
  });
  it('keeps the keys in Preferences when the start page comes up beneath it', async () => {
    // Clone pressed on a new tab's start page earlier is remembered; the page came up beneath
    // Preferences with the clone form open, and its field took the focus from Preferences.
    const { container } = await shell({
      start_page: { recent: [], cloneDefault: '/home/me' },
      ssh_keys: [],
      ssh_read_app: sshScopes().global,
      tab_close: { tabs: [], active: null, groups: [] },
      experimental_read: {},
      signing_read: signingScopes(),
      ssh_read: sshScopes(),
      open_requests: [],
      hosting_open_requests: [],
    });
    (document.activeElement as HTMLElement | null)?.blur();
    await fireEvent.keyDown(document.body, { key: 't', code: 'KeyT', ctrlKey: true });
    await fireEvent.click(await waitFor(() => {
      const found = [...container.querySelectorAll<HTMLButtonElement>('.start button.action')].find((b) =>
        b.textContent?.includes('Clone'),
      );
      if (!found) throw new Error('no Clone');
      return found;
    }));
    await fireEvent.click(await waitFor(() => {
      const found = container.querySelector<HTMLButtonElement>('[aria-label="Close the new tab (Ctrl W)"]');
      if (!found) throw new Error('no new tab close');
      return found;
    }));
    await waitFor(() => {
      if (container.querySelector('.start')) throw new Error('start page still up');
    });

    (document.activeElement as HTMLElement | null)?.blur();
    await fireEvent.keyDown(document.body, { key: ',', code: 'Comma', ctrlKey: true });
    const prefs = await waitFor(() => {
      const found = document.querySelector<HTMLElement>('[aria-label="Preferences"]');
      if (!found) throw new Error('no prefs');
      return found;
    });
    const close = [...document.querySelectorAll<HTMLElement>('button')].find((b) =>
      /^Close .* \(Ctrl W\)$/u.test(b.getAttribute('aria-label') ?? ''),
    );
    if (!close) throw new Error('no tab close');
    await fireEvent.click(close);
    await waitFor(() => {
      if (!container.querySelector('.start')) throw new Error('no start page yet');
    });
    await new Promise((r) => setTimeout(r, 30));

    expect(prefs.contains(document.activeElement)).toBe(true);
  });

  it('asks no host-trust question for a pull that was still running', async () => {
    // Trust ran the pull again in the repository whose tab had closed.
    let fail: (e: unknown) => void = () => undefined;
    const { container } = await shell({
      start_page: { recent: [], cloneDefault: '/home/me' },
      ssh_keys: [],
      tab_close: { tabs: [], active: null, groups: [] },
      unpushed_merges: false,
      ssh_trust_host_key: null,
      repo_action: () =>
        new Promise((_, reject) => {
          fail = reject;
        }),
    });
    await fireEvent.click(container.querySelector('[aria-label="Pull"]') as HTMLButtonElement);
    await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'repo_action')).toBe(true));
    await closeTheLastTab(container);

    fail({
      code: 'unknown_host_key',
      message: 'Host key verification failed.',
      hostKey: { host: 'git.example.invalid', kind: 'ED25519', fingerprint: 'SHA256:abc' },
    });
    await new Promise((r) => setTimeout(r, 100));

    expect(document.querySelector('[role="dialog"]')).toBeNull();
    expect(invoke.mock.calls.filter(([cmd]) => cmd === 'repo_action')).toHaveLength(1);
  });
});

describe('a menu item chosen after a sheet has come up beneath it', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  it('opens no Preferences under the sheet', async () => {
    // The gear's Settings… was enabled when the menu was built; the clean-up sheet answered
    // while it was up, and Settings… then opened Preferences beneath the sheet, holding the
    // keys and Escape for a page nobody could see.
    let answer: (v: string[]) => void = () => undefined;
    const view = await shell({
      repo_refs: masterFollowsOrigin(),
      branches_merged: () =>
        new Promise((r) => {
          answer = r;
        }),
      experimental_read: {},
      signing_read: signingScopes(),
      ssh_read: sshScopes(),
      ssh_keys: [],
    });
    (document.activeElement as HTMLElement | null)?.blur();
    await fireEvent.keyDown(document.body, { key: 'p', code: 'KeyP', ctrlKey: true });
    const field = await waitFor(() => {
      const found = document.querySelector<HTMLInputElement>('input[aria-label="Command palette"]');
      if (!found) throw new Error('no palette');
      return found;
    });
    await fireEvent.input(field, { target: { value: 'Clean up branches' } });
    await fireEvent.keyDown(field, { key: 'Enter' });
    await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'branches_merged')).toBe(true));
    await fireEvent.click(view.getByLabelText('Settings'));
    const settings = await waitFor(() => {
      const found = [...document.querySelectorAll<HTMLButtonElement>('.menu button.row')].find((b) =>
        b.textContent?.includes('Settings…'),
      );
      if (!found) throw new Error('no Settings… yet');
      return found;
    });
    answer(['feature-x']);
    await waitFor(() => {
      if (!document.querySelector('[aria-labelledby="cleanup-title"]')) throw new Error('no sheet yet');
    });

    await fireEvent.click(settings);
    await new Promise((r) => setTimeout(r, 20));

    expect(document.querySelector('[aria-label="Preferences"]')).toBeNull();
    expect(document.querySelector('[aria-labelledby="cleanup-title"]')).not.toBeNull();
  });

  it('opens no chooser under the sheet from a branch menu', async () => {
    // "Compare … with…" opened its chooser beneath the clean-up sheet, with the focus, and
    // Escape closed the chooser nobody could see rather than the sheet.
    let answer: (v: string[]) => void = () => undefined;
    const { container } = await shell({
      repo_refs: masterFollowsOrigin(),
      branches_merged: () =>
        new Promise((r) => {
          answer = r;
        }),
    });
    (document.activeElement as HTMLElement | null)?.blur();
    await fireEvent.keyDown(document.body, { key: 'p', code: 'KeyP', ctrlKey: true });
    const field = await waitFor(() => {
      const found = document.querySelector<HTMLInputElement>('input[aria-label="Command palette"]');
      if (!found) throw new Error('no palette');
      return found;
    });
    await fireEvent.input(field, { target: { value: 'Clean up branches' } });
    await fireEvent.keyDown(field, { key: 'Enter' });
    await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'branches_merged')).toBe(true));
    const pill = await waitFor(() => {
      const found = container.querySelector<HTMLElement>('button.pill');
      if (!found) throw new Error('no pill');
      return found;
    });
    await fireEvent.contextMenu(pill);
    const compare = await waitFor(() => {
      const found = [...document.querySelectorAll<HTMLButtonElement>('.menu button.row')].find((b) =>
        /^Compare .* with…$/u.test(b.textContent?.trim() ?? ''),
      );
      if (!found) throw new Error('no Compare item');
      return found;
    });
    answer(['feature-x']);
    await waitFor(() => {
      if (!document.querySelector('[aria-labelledby="cleanup-title"]')) throw new Error('no sheet yet');
    });

    await fireEvent.click(compare);
    await new Promise((r) => setTimeout(r, 20));

    expect(document.querySelector('input[aria-label="Command palette"]')).toBeNull();
    expect(document.querySelector('.menu')).toBeNull();
    expect(document.querySelector('[aria-labelledby="cleanup-title"]')).not.toBeNull();
  });
});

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

describe('a request whose push lands after a profile switch onto the same repository', () => {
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

  it('is not opened under the other profile from a form the switch put away', async () => {
    let profile = 'work';
    let pushed = false;
    let release: () => void = () => undefined;
    const held = new Promise<void>((resolve) => {
      release = resolve;
    });
    const createdUnder: string[] = [];
    const table = answers({
      profile_list: () => registry(profile),
      profile_switch: () => {
        profile = 'personal';
        return { registry: registry('personal'), session: { tabs: [{ id: 9, path: REPO, group: null }], groups: [], active: 9 }, recents: [] };
      },
      hosting_status: {
        host: { kind: 'github', origin: 'https://github.com', owner: 'ada', repo: 'notes' },
        detail: null,
        token: 'profile',
      },
      repo_refs: () => [
        ...masterFollowsOrigin(),
        bref('refs/heads/topic', 'topic', { kind: 'local_branch' }, 2),
        ...(pushed ? [bref('refs/remotes/origin/topic', 'origin/topic', { kind: 'remote_branch', remote: 'origin' }, 2)] : []),
      ],
      repo_action: async (args: { action: { kind: string } }) => {
        if (args.action.kind !== 'push') return { what: args.action.kind, conflicted: false, stopped: false, message: '' };
        await held;
        pushed = true;
        return { what: 'push', conflicted: false, stopped: false, message: 'refs/heads/topic -> refs/heads/topic [new branch]' };
      },
      force_plan: null,
      unpushed_merges: false,
      hosting_create: () => {
        createdUnder.push(profile);
        return { number: 7, title: 'topic', url: '', state: 'open', author: '', draft: false };
      },
    });
    invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
      if (!(cmd in table)) throw new Error(`unstubbed command ${cmd}`);
      const answer = table[cmd];
      return typeof answer === 'function' ? (answer as (x: unknown) => unknown)(args) : answer;
    });
    const { container } = render(App);
    await waitFor(() => {
      if (container.querySelectorAll('li.row').length === 0) throw new Error('no rows yet');
    });
    await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'remote_list')).toBe(true));
    await new Promise((r) => setTimeout(r, 20));
    const dots = await waitFor(() => {
      const found = container.querySelector('[title="What can be done with topic"]');
      if (!found) throw new Error('no topic yet');
      return found as HTMLElement;
    });
    await fireEvent.click(dots);
    const item = await waitFor(() => {
      const found = [...container.querySelectorAll('.menu .label')].find(
        (e) => e.textContent?.trim() === 'Open a pull request from topic',
      );
      if (!found) throw new Error('no request item');
      return found.closest('button') as HTMLButtonElement;
    });
    await fireEvent.click(item);
    const go = await waitFor(() => {
      const found = container.querySelector('button.go');
      if (!found) throw new Error('no form');
      return found as HTMLButtonElement;
    });
    await fireEvent.click(go);
    await waitFor(() => {
      if (!sentActions().some((a) => a.kind === 'push')) throw new Error('no push yet');
    });

    // Switch to the personal profile, which has the same repository open.
    const opens = invoke.mock.calls.filter(([cmd]) => cmd === 'open_repo').length;
    await fireEvent.click(container.querySelector('.strip .chip') as HTMLElement);
    const personal = await waitFor(() => {
      const found = [...container.querySelectorAll('.menu button')].find((b) => b.textContent?.includes('Personal'));
      if (!found) throw new Error('no personal entry');
      return found as HTMLElement;
    });
    await fireEvent.click(personal);
    await waitFor(() => {
      if (!container.querySelector('.strip .chip')?.textContent?.includes('Personal')) throw new Error('still work');
    });
    await waitFor(() => {
      if (invoke.mock.calls.filter(([cmd]) => cmd === 'open_repo').length <= opens) throw new Error('not reopened');
    });
    await new Promise((r) => setTimeout(r, 50));
    const formAfterSwitch = container.querySelector('button.go');
    release();
    await new Promise((r) => setTimeout(r, 300));

    expect(formAfterSwitch, 'the switch put the form away').toBeNull();
    expect(createdUnder, 'no request opened by the profile switched to').toEqual([]);
  });
});

describe('answers that arrive after the last tab closed and the same repository was reopened', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  async function closeTheLastTab(container: HTMLElement) {
    const close = [...document.querySelectorAll<HTMLElement>('button')].find((b) =>
      /^Close .* \(Ctrl W\)$/u.test(b.getAttribute('aria-label') ?? ''),
    );
    if (!close) throw new Error('no tab to close');
    await fireEvent.click(close);
    await waitFor(() => {
      if (!container.querySelector('.start')) throw new Error('no start page yet');
    });
  }

  async function reopen(container: HTMLElement) {
    const opens = invoke.mock.calls.filter(([cmd]) => cmd === 'open_repo').length;
    const line = await waitFor(() => {
      const found = [...container.querySelectorAll<HTMLButtonElement>('.start button.repo')].find((b) => b.title === REPO);
      if (!found) throw new Error('no recent entry');
      return found;
    });
    await fireEvent.click(line);
    await waitFor(() => {
      if (invoke.mock.calls.filter(([cmd]) => cmd === 'open_repo').length <= opens) throw new Error('not reopened');
    });
    await waitFor(() => {
      if (container.querySelectorAll('li.row').length === 0) throw new Error('no rows yet');
    });
  }

  function table(over: Record<string, unknown>) {
    let open = true;
    return answers({
      start_page: { recent: [], cloneDefault: '/home/me' },
      recent_repos: [{ path: REPO, name: 'repo', opened: 1_756_000_000, missing: false }],
      ssh_keys: [],
      session_get: () => (open ? { tabs: [{ id: 1, path: REPO, group: null }], active: 1, groups: [] } : { tabs: [], active: null, groups: [] }),
      tab_close: () => {
        open = false;
        return { tabs: [], active: null, groups: [] };
      },
      tab_open: () => {
        open = true;
        return { tabs: [{ id: 2, path: REPO, group: null }], active: 2, groups: [] };
      },
      tab_activate: { tabs: [{ id: 2, path: REPO, group: null }], active: 2, groups: [] },
      ...over,
    });
  }

  function wireTable(t: Record<string, unknown>) {
    invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
      if (!(cmd in t)) throw new Error(`unstubbed command ${cmd}`);
      const answer = t[cmd];
      if (answer instanceof Error) throw answer;
      return typeof answer === 'function' ? (answer as (x: unknown) => unknown)(args) : answer;
    });
  }

  it('open no request from the form the closing put away', async () => {
    let pushed = false;
    let release: () => void = () => undefined;
    const held = new Promise<void>((resolve) => {
      release = resolve;
    });
    const t = table({
      hosting_status: {
        host: { kind: 'github', origin: 'https://github.com', owner: 'ada', repo: 'notes' },
        detail: null,
        token: 'shared',
      },
      hosting_open_requests: [],
      repo_refs: () => [
        ...masterFollowsOrigin(),
        bref('refs/heads/topic', 'topic', { kind: 'local_branch' }, 2),
        ...(pushed ? [bref('refs/remotes/origin/topic', 'origin/topic', { kind: 'remote_branch', remote: 'origin' }, 2)] : []),
      ],
      repo_action: async (args: { action: { kind: string } }) => {
        if (args.action.kind !== 'push') return { what: args.action.kind, conflicted: false, stopped: false, message: '' };
        await held;
        pushed = true;
        return { what: 'push', conflicted: false, stopped: false, message: 'refs/heads/topic -> refs/heads/topic [new branch]' };
      },
      force_plan: null,
      unpushed_merges: false,
      hosting_create: { number: 7, title: 'topic', url: '', state: 'open', author: '', draft: false },
    });
    wireTable(t);
    const { container } = render(App);
    await waitFor(() => {
      if (container.querySelectorAll('li.row').length === 0) throw new Error('no rows yet');
    });
    await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'remote_list')).toBe(true));
    await new Promise((r) => setTimeout(r, 20));
    await fireEvent.click(await waitFor(() => {
      const found = container.querySelector('[title="What can be done with topic"]');
      if (!found) throw new Error('no topic yet');
      return found as HTMLElement;
    }));
    await fireEvent.click(await waitFor(() => {
      const found = [...container.querySelectorAll('.menu .label')].find((e) => e.textContent?.trim() === 'Open a pull request from topic');
      if (!found) throw new Error('no request item');
      return found.closest('button') as HTMLButtonElement;
    }));
    await fireEvent.click(await waitFor(() => {
      const found = container.querySelector('button.go');
      if (!found) throw new Error('no form');
      return found as HTMLButtonElement;
    }));
    await waitFor(() => {
      if (!sentActions().some((a) => a.kind === 'push')) throw new Error('no push yet');
    });

    await closeTheLastTab(container);
    await reopen(container);
    await new Promise((r) => setTimeout(r, 50));
    const formUp = container.querySelector('button.go') !== null;
    release();
    await new Promise((r) => setTimeout(r, 300));

    const created = invoke.mock.calls.filter(([cmd]) => cmd === 'hosting_create');
    expect(formUp).toBe(false);
    expect(created, 'a request opened from the form closing the tab put away').toEqual([]);
  });

  it('push nothing for a form whose remotes were still being read as the tab closed', async () => {
    let pushed = false;
    let release: () => void = () => undefined;
    const held = new Promise<void>((resolve) => {
      release = resolve;
    });
    let holdNext = false;
    const t = table({
      remote_list: () => {
        const list = answers().remote_list;
        if (!holdNext) return list;
        holdNext = false;
        return held.then(() => list);
      },
      hosting_status: {
        host: { kind: 'github', origin: 'https://github.com', owner: 'ada', repo: 'notes' },
        detail: null,
        token: 'shared',
      },
      hosting_open_requests: [],
      repo_refs: () => [
        ...masterFollowsOrigin(),
        bref('refs/heads/topic', 'topic', { kind: 'local_branch' }, 2),
        ...(pushed ? [bref('refs/remotes/origin/topic', 'origin/topic', { kind: 'remote_branch', remote: 'origin' }, 2)] : []),
      ],
      repo_action: (args: { action: { kind: string } }) => {
        if (args.action.kind !== 'push') return { what: args.action.kind, conflicted: false, stopped: false, message: '' };
        pushed = true;
        return { what: 'push', conflicted: false, stopped: false, message: 'refs/heads/topic -> refs/heads/topic [new branch]' };
      },
      force_plan: null,
      unpushed_merges: false,
      hosting_create: { number: 7, title: 'topic', url: '', state: 'open', author: '', draft: false },
    });
    wireTable(t);
    const { container } = render(App);
    await waitFor(() => {
      if (container.querySelectorAll('li.row').length === 0) throw new Error('no rows yet');
    });
    await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'remote_list')).toBe(true));
    await new Promise((r) => setTimeout(r, 20));
    await fireEvent.click(await waitFor(() => {
      const found = container.querySelector('[title="What can be done with topic"]');
      if (!found) throw new Error('no topic yet');
      return found as HTMLElement;
    }));
    await fireEvent.click(await waitFor(() => {
      const found = [...container.querySelectorAll('.menu .label')].find((e) => e.textContent?.trim() === 'Open a pull request from topic');
      if (!found) throw new Error('no request item');
      return found.closest('button') as HTMLButtonElement;
    }));
    const go = await waitFor(() => {
      const found = container.querySelector('button.go');
      if (!found) throw new Error('no form');
      return found as HTMLButtonElement;
    });
    const reads = invoke.mock.calls.filter(([cmd]) => cmd === 'remote_list').length;
    holdNext = true;
    await fireEvent.click(go);
    await waitFor(() => expect(invoke.mock.calls.filter(([cmd]) => cmd === 'remote_list').length).toBeGreaterThan(reads));

    await closeTheLastTab(container);
    await reopen(container);
    await new Promise((r) => setTimeout(r, 50));
    release();
    await new Promise((r) => setTimeout(r, 300));

    expect(sentActions().filter((a) => a.kind === 'push')).toEqual([]);
    expect(invoke.mock.calls.filter(([cmd]) => cmd === 'hosting_create')).toEqual([]);
  });

  it('ask nothing about a push refused after the tab closed', async () => {
    let release: () => void = () => undefined;
    const held = new Promise<void>((resolve) => {
      release = resolve;
    });
    const t = table({
      open_repo: { path: REPO, gitDir: `${REPO}/.git`, gitVersion: '2.43.0', head: { kind: 'branch', name: 'master' }, state: 'clean', commitGraph: true },
      repo_refs: masterFollowsOrigin(),
      repo_action: async (args: { action: { kind: string } }) => {
        if (args.action.kind !== 'push') return { what: args.action.kind, conflicted: false, stopped: false, message: '' };
        await held;
        return { what: 'push', conflicted: true, stopped: false, message: 'refs/heads/master -> refs/heads/master [rejected] (non-fast-forward)' };
      },
      force_plan: MASTER_PLAN,
      unpushed_merges: false,
    });
    wireTable(t);
    const { container } = render(App);
    await waitFor(() => {
      if (container.querySelectorAll('li.row').length === 0) throw new Error('no rows yet');
    });
    await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'remote_list')).toBe(true));
    const push = [...container.querySelectorAll('.actions button')].find((b) => b.textContent?.trim() === 'Push') as HTMLButtonElement;
    await fireEvent.click(push);
    await waitFor(() => {
      if (!sentActions().some((a) => a.kind === 'push')) throw new Error('no push yet');
    });
    await closeTheLastTab(container);
    await reopen(container);
    await new Promise((r) => setTimeout(r, 50));
    release();
    await new Promise((r) => setTimeout(r, 300));
    const dialog = [...container.querySelectorAll('[role="dialog"]')].find((d) => d.textContent?.includes('The remote refused it'));
    expect(dialog ? [...dialog.querySelectorAll('button')].map((b) => b.textContent?.trim()) : 'no question').toEqual('no question');
  });

  // The question's own reads, the force plan and the merges a pull would flatten, can still be
  // under way when the tab closes and the repository is opened again.
  for (const [kind, held] of [
    ['push', 'force_plan'],
    ['pull', 'unpushed_merges'],
  ] as const) {
    it(`ask nothing about a ${kind} whose question was still being read as the tab closed`, async () => {
      let release: (v: unknown) => void = () => undefined;
      const reading = new Promise((resolve) => {
        release = resolve;
      });
      const t = table({
        open_repo: { path: REPO, gitDir: `${REPO}/.git`, gitVersion: '2.43.0', head: { kind: 'branch', name: 'master' }, state: 'clean', commitGraph: true },
        repo_refs: masterFollowsOrigin(),
        repo_action: (args: { action: { kind: string } }) => {
          if (args.action.kind === 'pull') {
            throw new Error("git pull exited with 128: hint: Diverging branches can't be fast-forwarded, you need to either:");
          }
          return { what: 'push', conflicted: true, stopped: false, message: 'refs/heads/master -> refs/heads/master [rejected] (non-fast-forward)' };
        },
        force_plan: held === 'force_plan' ? () => reading : MASTER_PLAN,
        unpushed_merges: held === 'unpushed_merges' ? () => reading : false,
      });
      wireTable(t);
      const { container } = render(App);
      await waitFor(() => {
        if (container.querySelectorAll('li.row').length === 0) throw new Error('no rows yet');
      });
      await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'remote_list')).toBe(true));
      const button = container.querySelector<HTMLButtonElement>(`[aria-label="${kind === 'push' ? 'Push' : 'Pull'}"]`);
      if (!button) throw new Error(`no ${kind} button`);
      await fireEvent.click(button);
      await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === held)).toBe(true));
      await closeTheLastTab(container);
      await reopen(container);
      await new Promise((r) => setTimeout(r, 50));

      release(held === 'force_plan' ? MASTER_PLAN : false);
      await new Promise((r) => setTimeout(r, 300));

      expect(document.querySelector('[role="dialog"]')).toBeNull();
    });
  }

  it('ask nothing about work in the way of a pull turned away after the tab closed', async () => {
    let release: () => void = () => undefined;
    const held = new Promise<void>((resolve) => {
      release = resolve;
    });
    const t = table({
      repo_refs: masterFollowsOrigin(),
      repo_action: async () => {
        await held;
        throw new Error(
          'git pull exited with 1: error: Your local changes to the following files would be ' +
            'overwritten by merge:\n\tREADME.md\nPlease commit your changes or stash them ' +
            'before you merge.\nAborting',
        );
      },
    });
    wireTable(t);
    const { container } = render(App);
    await waitFor(() => {
      if (container.querySelectorAll('li.row').length === 0) throw new Error('no rows yet');
    });
    await fireEvent.click(container.querySelector('[aria-label="Pull"]') as HTMLButtonElement);
    await waitFor(() => {
      if (!sentActions().some((a) => a.kind === 'pull')) throw new Error('no pull yet');
    });
    await closeTheLastTab(container);
    await reopen(container);
    await new Promise((r) => setTimeout(r, 50));

    release();
    await new Promise((r) => setTimeout(r, 300));

    expect(document.querySelector('[role="dialog"]')).toBeNull();
  });
});

describe('a branch dropped onto another, HEAD moved while the question is up', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  const transfer = { setData: () => undefined, getData: () => '', dropEffect: 'move', effectAllowed: 'all' };
  const pill = (container: HTMLElement, short: string) =>
    waitFor(() => {
      const found = [...container.querySelectorAll('button.pill')].find((b) => b.getAttribute('title')?.startsWith(`${short}\n`));
      if (!found) throw new Error(`no ${short} pill`);
      return found as HTMLElement;
    });

  for (const answer of ['Merge', 'Rebase']) {
    it(`${answer} names the branch dropped on, which the app refuses while another is checked out`, async () => {
      let head = 'b';
      const { container } = await shell({
        open_repo: () => ({ path: REPO, gitDir: `${REPO}/.git`, gitVersion: '2.43.0', head: { kind: 'branch', name: head }, state: 'clean', commitGraph: true }),
        repo_refs: [
          bref('refs/heads/a', 'a', { kind: 'local_branch' }, 0),
          bref('refs/heads/b', 'b', { kind: 'local_branch' }, 1),
          bref('refs/heads/main', 'main', { kind: 'local_branch' }, 2),
        ],
        repo_action: (args: { action: { kind: string } }) => ({ what: args.action.kind, conflicted: false, stopped: false, message: '' }),
      });
      await fireEvent.dragStart(await pill(container, 'a'), { dataTransfer: transfer });
      const target = await pill(container, 'b');
      await fireEvent.dragOver(target, { dataTransfer: transfer });
      await fireEvent.drop(target, { dataTransfer: transfer });
      const dialog = await waitFor(() => {
        const d = [...container.querySelectorAll('[role="dialog"]')].find((x) => x.textContent?.includes('Bring a into b?'));
        if (!d) throw new Error('no question');
        return d as HTMLElement;
      });
      // main checked out in the terminal while the question is up; the window reads it.
      head = 'main';
      listeners.get('repo://changed')?.({ payload: { refs: true, index: false, worktree: false, ops: false, graph: false } });
      await waitFor(() => expect(invoke.mock.calls.filter(([cmd]) => cmd === 'open_repo').length).toBeGreaterThan(1));
      await waitFor(() => {
        const marked = [...container.querySelectorAll('button.pill.head')].map((b) => b.getAttribute('title')?.split('\n')[0]);
        if (!marked.includes('main')) throw new Error(`head not read yet: ${marked.join()}`);
      });
      await new Promise((r) => setTimeout(r, 50));
      const button = [...dialog.querySelectorAll('button')].find((b) => b.textContent?.trim() === answer) as HTMLButtonElement;
      await fireEvent.click(button);
      await new Promise((r) => setTimeout(r, 100));
      expect(sentActions()).toEqual([
        answer === 'Merge'
          ? { kind: 'merge', rev: 'refs/heads/a', mode: 'auto', into: 'b' }
          : { kind: 'rebase', onto: 'refs/heads/a', into: 'b' },
      ]);
    });
  }
});

describe('a refusal and a pull that answer after a profile switch onto the same repository', () => {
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

  for (const kind of ['push', 'pull']) {
    it(`asks nothing about a ${kind} made under the other profile`, async () => {
      let profile = 'work';
      let release: () => void = () => undefined;
      const held = new Promise<void>((resolve) => {
        release = resolve;
      });
      const sentUnder: string[] = [];
      const table = answers({
        profile_list: () => registry(profile),
        profile_switch: () => {
          profile = 'personal';
          return { registry: registry('personal'), session: { tabs: [{ id: 9, path: REPO, group: null }], groups: [], active: 9 }, recents: [] };
        },
        repo_refs: masterFollowsOrigin(),
        force_plan: MASTER_PLAN,
        unpushed_merges: false,
        repo_action: async (args: { action: { kind: string } }) => {
          sentUnder.push(`${args.action.kind}@${profile}`);
          if (args.action.kind === 'push') {
            await held;
            return { what: 'push', conflicted: true, stopped: false, message: 'refs/heads/master -> refs/heads/master [rejected] (non-fast-forward)' };
          }
          if (args.action.kind === 'pull' && sentUnder.length === 1) {
            await held;
            throw new Error("git pull exited with 128: hint: Diverging branches can't be fast-forwarded, you need to either:");
          }
          return { what: args.action.kind, conflicted: false, stopped: false, message: '' };
        },
      });
      invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
        if (!(cmd in table)) throw new Error(`unstubbed command ${cmd}`);
        const answer = table[cmd];
        return typeof answer === 'function' ? (answer as (x: unknown) => unknown)(args) : answer;
      });
      const { container } = render(App);
      await waitFor(() => {
        if (container.querySelectorAll('li.row').length === 0) throw new Error('no rows yet');
      });
      await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'remote_list')).toBe(true));
      const button = container.querySelector<HTMLButtonElement>(`[aria-label="${kind === 'push' ? 'Push' : 'Pull'}"]`)
        ?? ([...container.querySelectorAll('.actions button')].find((b) => b.textContent?.trim() === (kind === 'push' ? 'Push' : 'Pull')) as HTMLButtonElement);
      await fireEvent.click(button);
      await waitFor(() => {
        if (!sentActions().some((a) => a.kind === kind)) throw new Error('not sent');
      });
      await fireEvent.click(container.querySelector('.strip .chip') as HTMLElement);
      await fireEvent.click(await waitFor(() => {
        const found = [...container.querySelectorAll('.menu button')].find((b) => b.textContent?.includes('Personal'));
        if (!found) throw new Error('no personal entry');
        return found as HTMLElement;
      }));
      await waitFor(() => {
        if (!container.querySelector('.strip .chip')?.textContent?.includes('Personal')) throw new Error('still work');
      });
      await new Promise((r) => setTimeout(r, 100));
      release();
      await new Promise((r) => setTimeout(r, 300));
      const dialog = [...container.querySelectorAll('[role="dialog"]')].find((d) => d.getAttribute('aria-label') !== null);
      const buttons = dialog ? [...dialog.querySelectorAll('button')].map((b) => b.textContent?.trim()) : [];
      // Answer it with its last button (Force push / Pull, rebasing) after the hold.
      await new Promise((r) => setTimeout(r, 600));
      const last = dialog ? ([...dialog.querySelectorAll('button')].at(-1) as HTMLButtonElement | undefined) : undefined;
      if (last) await fireEvent.click(last);
      await new Promise((r) => setTimeout(r, 200));
      expect({ title: dialog?.getAttribute('aria-label') ?? null, buttons, sentUnder }).toEqual({ title: null, buttons: [], sentUnder: [`${kind}@work`] });
    });
  }
});

describe('keys typed in the terminal', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  it('change nothing in the repository', async () => {
    // xterm passes Ctrl+Shift with a letter on to the window, and one slip in the shell staged
    // or unstaged every file: a staging built hunk by hunk was thrown away.
    const status = {
      entries: [
        { path: 'a.txt', index: 'unmodified', worktree: 'modified', oldPath: null },
        { path: 'b.txt', index: 'modified', worktree: 'unmodified', oldPath: null },
      ],
      conflicted: [],
    };
    const { container } = await shell({
      repo_status: status,
      stage_paths: status,
      terminal_open: { id: 11, shell: '/bin/sh' },
      terminal_listening: null,
      terminal_resize: null,
      terminal_write: null,
      terminal_close: null,
    });
    const keys = await waitFor(() => {
      const typed = container.querySelector<HTMLTextAreaElement>('[data-panel="terminal"] textarea');
      if (!typed) throw new Error('no terminal yet');
      return typed;
    });
    keys.focus();
    invoke.mockClear();
    for (const key of ['S', 'U']) {
      await fireEvent.keyDown(keys, { key, code: `Key${key}`, ctrlKey: true, shiftKey: true });
    }
    await new Promise((r) => setTimeout(r, 50));
    expect(invoke.mock.calls.filter(([cmd]) => cmd === 'stage_paths')).toEqual([]);
  });

  it('leave Ctrl and a digit to the tabs, as the window takes them everywhere else', async () => {
    // xterm turns Ctrl+3 to Ctrl+8 into control characters: Ctrl+3 sent the shell an Escape
    // and Ctrl+8 a Delete, and no tab changed.
    const { container } = await shell({
      terminal_open: { id: 11, shell: '/bin/sh' },
      terminal_listening: null,
      terminal_resize: null,
      terminal_write: null,
      terminal_close: null,
    });
    const keys = await waitFor(() => {
      const typed = container.querySelector<HTMLTextAreaElement>('[data-panel="terminal"] textarea');
      if (!typed) throw new Error('no terminal yet');
      return typed;
    });
    keys.focus();
    invoke.mockClear();
    for (const digit of [3, 8]) {
      const event = new KeyboardEvent('keydown', {
        key: String(digit),
        code: `Digit${digit}`,
        ctrlKey: true,
        bubbles: true,
        cancelable: true,
      });
      // As a browser sets it: xterm reads the key code, not the key.
      Object.defineProperty(event, 'keyCode', { value: 48 + digit });
      keys.dispatchEvent(event);
    }
    await new Promise((r) => setTimeout(r, 50));
    expect(invoke.mock.calls.filter(([cmd]) => cmd === 'terminal_write')).toEqual([]);
  });
});

describe('a force, a tag deletion, a refusal and a request answering after their repository was put away', () => {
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

  async function switchToPersonal(container: HTMLElement) {
    await fireEvent.click(container.querySelector('.strip .chip') as HTMLElement);
    await fireEvent.click(await waitFor(() => {
      const found = [...container.querySelectorAll('.menu button')].find((b) => b.textContent?.includes('Personal'));
      if (!found) throw new Error('no personal entry');
      return found as HTMLElement;
    }));
    await waitFor(() => {
      if (!container.querySelector('.strip .chip')?.textContent?.includes('Personal')) throw new Error('still work');
    });
    await waitFor(() => {
      if (container.querySelectorAll('li.row').length === 0) throw new Error('no rows yet');
    });
  }

  function mount(table: Record<string, unknown>) {
    invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
      if (!(cmd in table)) throw new Error(`unstubbed command ${cmd}`);
      const answer = table[cmd];
      if (answer instanceof Error) throw answer;
      return typeof answer === 'function' ? (answer as (x: unknown) => unknown)(args) : answer;
    });
    return render(App);
  }

  it('asks no force from the push menu read under the other profile', async () => {
    let profile = 'work';
    let release: (v: unknown) => void = () => undefined;
    const planned = new Promise((resolve) => {
      release = resolve;
    });
    const sentUnder: string[] = [];
    const table = answers({
      profile_list: () => registry(profile),
      profile_switch: () => {
        profile = 'personal';
        return { registry: registry('personal'), session: { tabs: [{ id: 9, path: REPO, group: null }], groups: [], active: 9 }, recents: [] };
      },
      repo_refs: [bref('refs/heads/master', 'master', { kind: 'local_branch' }, 0, 'origin/master'), bref('refs/remotes/origin/master', 'origin/master', { kind: 'remote_branch', remote: 'origin' }, 1)],
      force_plan: () => planned,
      unpushed_merges: false,
      repo_action: (args: { action: { kind: string } }) => {
        sentUnder.push(`${args.action.kind}@${profile}`);
        return { what: args.action.kind, conflicted: false, stopped: false, message: '' };
      },
    });
    const { container } = mount(table);
    await waitFor(() => {
      if (container.querySelectorAll('li.row').length === 0) throw new Error('no rows yet');
    });
    await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'remote_list')).toBe(true));
    const caret = [...container.querySelectorAll('button.caret')].find((b) => b.getAttribute('title') === 'Choose what to push') as HTMLButtonElement;
    await fireEvent.click(caret);
    const item = await waitFor(() => {
      const found = [...container.querySelectorAll('.menu .label')].find((e) => e.textContent?.trim() === 'Force push this branch');
      if (!found) throw new Error('no menu');
      return found;
    });
    await fireEvent.click(item.closest('button') as HTMLButtonElement);
    await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'force_plan')).toBe(true));

    await switchToPersonal(container);
    await new Promise((r) => setTimeout(r, 50));
    release({
      lease: { remote: 'origin', branch: 'master', expect: 'a'.repeat(40), tip: 'b'.repeat(40), urls: ['/srv/origin.git'] },
      replaces: { kind: 'unproven' },
    });
    await new Promise((r) => setTimeout(r, 200));
    const dialog = [...container.querySelectorAll('[role="dialog"]')].find((d) => d.getAttribute('aria-label')?.startsWith('Force push'));
    const title = dialog?.getAttribute('aria-label') ?? null;
    const force = dialog ? [...dialog.querySelectorAll('button')].find((b) => b.textContent?.trim() === 'Force push') : undefined;
    if (force) await fireEvent.click(force);
    await new Promise((r) => setTimeout(r, 200));
    expect({ title, sentUnder }).toEqual({ title: null, sentUnder: [] });
  });

  it('deletes no tag from a remote once read under the other profile', async () => {
    let profile = 'work';
    let release: (v: unknown) => void = () => undefined;
    const asked = new Promise((resolve) => {
      release = resolve;
    });
    const sentUnder: string[] = [];
    const table = answers({
      profile_list: () => registry(profile),
      profile_switch: () => {
        profile = 'personal';
        return { registry: registry('personal'), session: { tabs: [{ id: 9, path: REPO, group: null }], groups: [], active: 9 }, recents: [] };
      },
      repo_refs: [
        bref('refs/heads/master', 'master', { kind: 'local_branch' }, 0, 'origin/master'),
        bref('refs/remotes/origin/master', 'origin/master', { kind: 'remote_branch', remote: 'origin' }, 1),
        bref('refs/tags/v1', 'v1', { kind: 'tag' }, 2),
      ],
      remote_has_tag: () => asked,
      repo_action: (args: { action: { kind: string; delete?: boolean } }) => {
        sentUnder.push(`${args.action.kind}${args.action.delete ? '-delete' : ''}@${profile}`);
        return { what: args.action.kind, conflicted: false, stopped: false, message: '' };
      },
    });
    const { container } = mount(table);
    await waitFor(() => {
      if (container.querySelectorAll('li.row').length === 0) throw new Error('no rows yet');
    });
    await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'remote_list')).toBe(true));
    await new Promise((r) => setTimeout(r, 30));
    const pill = await waitFor(() => {
      const found = [...container.querySelectorAll('button.pill')].find((b) => b.getAttribute('title')?.startsWith('v1\n'));
      if (!found) throw new Error('no v1 pill: ' + [...container.querySelectorAll('button.pill')].map((b) => b.getAttribute('title')).join('|'));
      return found as HTMLElement;
    });
    await fireEvent.contextMenu(pill);
    const item = await waitFor(() => {
      const found = [...container.querySelectorAll('.menu .label')].find((e) => e.textContent?.trim() === 'Delete v1 from origin…');
      if (!found) throw new Error(`no delete item: ${[...container.querySelectorAll('.menu .label')].map((e) => e.textContent?.trim()).join('|')}`);
      return found.closest('button') as HTMLButtonElement;
    });
    await fireEvent.click(item);
    await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'remote_has_tag')).toBe(true));

    await switchToPersonal(container);
    await new Promise((r) => setTimeout(r, 50));
    release(true);
    await new Promise((r) => setTimeout(r, 200));
    const dialog = [...container.querySelectorAll('[role="dialog"]')].find((d) => d.getAttribute('aria-label')?.startsWith('Delete v1'));
    const title = dialog?.getAttribute('aria-label') ?? null;
    const go = dialog ? [...dialog.querySelectorAll('button')].find((b) => b.textContent?.trim() === 'Delete v1 from origin') : undefined;
    await new Promise((r) => setTimeout(r, 600));
    if (go) await fireEvent.click(go);
    await new Promise((r) => setTimeout(r, 200));
    expect({ title, sentUnder }).toEqual({ title: null, sentUnder: [] });
  });

  it('asks no force from the push menu once the last tab closed and the repository reopened', async () => {
    let open = true;
    let release: (v: unknown) => void = () => undefined;
    const planned = new Promise((resolve) => {
      release = resolve;
    });
    const sent: string[] = [];
    const table = answers({
      start_page: { recent: [], cloneDefault: '/home/me' },
      recent_repos: [{ path: REPO, name: 'repo', opened: 1_756_000_000, missing: false }],
      ssh_keys: [],
      session_get: () => (open ? { tabs: [{ id: 1, path: REPO, group: null }], active: 1, groups: [] } : { tabs: [], active: null, groups: [] }),
      tab_close: () => {
        open = false;
        return { tabs: [], active: null, groups: [] };
      },
      tab_open: () => {
        open = true;
        return { tabs: [{ id: 2, path: REPO, group: null }], active: 2, groups: [] };
      },
      tab_activate: { tabs: [{ id: 2, path: REPO, group: null }], active: 2, groups: [] },
      repo_refs: [bref('refs/heads/master', 'master', { kind: 'local_branch' }, 0, 'origin/master'), bref('refs/remotes/origin/master', 'origin/master', { kind: 'remote_branch', remote: 'origin' }, 1)],
      force_plan: () => planned,
      unpushed_merges: false,
      repo_action: (args: { action: { kind: string } }) => {
        sent.push(args.action.kind);
        return { what: args.action.kind, conflicted: false, stopped: false, message: '' };
      },
    });
    const { container } = mount(table);
    await waitFor(() => {
      if (container.querySelectorAll('li.row').length === 0) throw new Error('no rows yet');
    });
    await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'remote_list')).toBe(true));
    const caret = [...container.querySelectorAll('button.caret')].find((b) => b.getAttribute('title') === 'Choose what to push') as HTMLButtonElement;
    await fireEvent.click(caret);
    const item = await waitFor(() => {
      const found = [...container.querySelectorAll('.menu .label')].find((e) => e.textContent?.trim() === 'Force push this branch');
      if (!found) throw new Error('no menu');
      return found;
    });
    await fireEvent.click(item.closest('button') as HTMLButtonElement);
    await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'force_plan')).toBe(true));

    const close = [...document.querySelectorAll<HTMLElement>('button')].find((b) => /^Close .* \(Ctrl W\)$/u.test(b.getAttribute('aria-label') ?? ''));
    await fireEvent.click(close as HTMLElement);
    await waitFor(() => {
      if (!container.querySelector('.start')) throw new Error('no start page yet');
    });
    const opens = invoke.mock.calls.filter(([cmd]) => cmd === 'open_repo').length;
    const line = await waitFor(() => {
      const found = [...container.querySelectorAll<HTMLButtonElement>('.start button.repo')].find((b) => b.title === REPO);
      if (!found) throw new Error('no recent entry');
      return found;
    });
    await fireEvent.click(line);
    await waitFor(() => {
      if (invoke.mock.calls.filter(([cmd]) => cmd === 'open_repo').length <= opens) throw new Error('not reopened');
    });
    await waitFor(() => {
      if (container.querySelectorAll('li.row').length === 0) throw new Error('no rows yet');
    });
    await new Promise((r) => setTimeout(r, 50));
    release({
      lease: { remote: 'origin', branch: 'master', expect: 'a'.repeat(40), tip: 'b'.repeat(40), urls: ['/srv/origin.git'] },
      replaces: { kind: 'unproven' },
    });
    await new Promise((r) => setTimeout(r, 200));
    const dialog = [...container.querySelectorAll('[role="dialog"]')].find((d) => d.getAttribute('aria-label')?.startsWith('Force push'));
    const title = dialog?.getAttribute('aria-label') ?? null;
    const force = dialog ? [...dialog.querySelectorAll('button')].find((b) => b.textContent?.trim() === 'Force push') : undefined;
    if (force) await fireEvent.click(force);
    await new Promise((r) => setTimeout(r, 200));
    expect({ title, sent }).toEqual({ title: null, sent: [] });
  });

  it('asks nothing about a push whose tab closed beside another and was reopened', async () => {
    const OTHER = '/other';
    let tabsNow = [
      { id: 1, path: REPO, group: null },
      { id: 2, path: OTHER, group: null },
    ];
    let active = 1;
    const session = () => ({ tabs: tabsNow, active, groups: [] });
    let release: () => void = () => undefined;
    const held = new Promise<void>((resolve) => {
      release = resolve;
    });
    const table = answers({
      start_page: { recent: [], cloneDefault: '/home/me' },
      recent_repos: [{ path: REPO, name: 'repo', opened: 1_756_000_000, missing: false }],
      ssh_keys: [],
      session_get: () => session(),
      tab_activate: (args: { id: number }) => {
        active = Number(args.id);
        return session();
      },
      tab_close: (args: { id: number }) => {
        tabsNow = tabsNow.filter((t) => t.id !== Number(args.id));
        active = tabsNow[0]?.id ?? 0;
        return session();
      },
      tab_open: (args: { path: string }) => {
        const there = tabsNow.find((t) => t.path === args.path);
        if (there) active = there.id;
        else {
          tabsNow = [...tabsNow, { id: 3, path: args.path, group: null }];
          active = 3;
        }
        return session();
      },
      open_repo: (args: { path: string }) => ({ path: args.path, gitDir: `${args.path}/.git`, gitVersion: '2.43.0', head: { kind: 'branch', name: 'master' }, state: 'clean', commitGraph: true }),
      repo_refs: (args: { path: string }) => (args.path === REPO ? [bref('refs/heads/master', 'master', { kind: 'local_branch' }, 0, 'origin/master'), bref('refs/remotes/origin/master', 'origin/master', { kind: 'remote_branch', remote: 'origin' }, 1)] : []),
      force_plan: { lease: { remote: 'origin', branch: 'master', expect: 'a'.repeat(40), tip: 'b'.repeat(40), urls: ['/srv/origin.git'] }, replaces: { kind: 'unproven' } },
      unpushed_merges: false,
      repo_action: async (args: { action: { kind: string } }) => {
        if (args.action.kind !== 'push') return { what: args.action.kind, conflicted: false, stopped: false, message: '' };
        await held;
        return { what: 'push', conflicted: true, stopped: false, message: 'refs/heads/master -> refs/heads/master [rejected] (non-fast-forward)' };
      },
    });
    const { container } = mount(table);
    await waitFor(() => {
      if (container.querySelectorAll('li.row').length === 0) throw new Error('no rows yet');
    });
    await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'remote_list')).toBe(true));
    const push = [...container.querySelectorAll('.actions button')].find((b) => b.textContent?.trim() === 'Push') as HTMLButtonElement;
    await fireEvent.click(push);
    await waitFor(() => {
      if (!sentActions().some((a) => a.kind === 'push')) throw new Error('no push yet');
    });
    const close = [...document.querySelectorAll<HTMLElement>('button')].find((b) => b.getAttribute('aria-label') === 'Close repo (Ctrl W)');
    if (!close) throw new Error('no close for repo: ' + [...document.querySelectorAll<HTMLElement>('button')].map((b) => b.getAttribute('aria-label')).filter(Boolean).join('|'));
    await fireEvent.click(close);
    await waitFor(() => {
      if (!invoke.mock.calls.some(([cmd, a]) => cmd === 'open_repo' && (a as { path: string }).path === OTHER)) throw new Error('other not open');
    });
    await new Promise((r) => setTimeout(r, 50));
    // Ctrl+T, then the recent entry: the same repository in a new tab.
    await fireEvent.keyDown(window, { key: 't', ctrlKey: true });
    const line = await waitFor(() => {
      const found = [...container.querySelectorAll<HTMLButtonElement>('.start button.repo')].find((b) => b.title === REPO);
      if (!found) throw new Error('no recent entry');
      return found;
    });
    await fireEvent.click(line);
    await waitFor(() => {
      if (invoke.mock.calls.filter(([cmd, a]) => cmd === 'open_repo' && (a as { path: string }).path === REPO).length < 2) throw new Error('not reopened: ' + invoke.mock.calls.slice(invoke.mock.calls.findIndex(([c]) => c === 'tab_open')).map(([c, a]) => c + JSON.stringify(a)).join(' / '));
    });
    await waitFor(() => {
      if (container.querySelectorAll('li.row').length === 0) throw new Error('no rows yet');
    });
    await new Promise((r) => setTimeout(r, 50));
    release();
    await new Promise((r) => setTimeout(r, 300));
    const dialog = [...container.querySelectorAll('[role="dialog"]')].find((d) => d.textContent?.includes('The remote refused it'));
    const buttons = dialog ? [...dialog.querySelectorAll('button')].map((b) => b.textContent?.trim()) : 'no question';
    expect(buttons).toEqual('no question');
  });

  it('asks no host-trust question for a pull whose tab closed beside another and was reopened', async () => {
    const OTHER = '/other';
    let tabsNow = [
      { id: 1, path: REPO, group: null },
      { id: 2, path: OTHER, group: null },
    ];
    let active = 1;
    const session = () => ({ tabs: tabsNow, active, groups: [] });
    let fail: (e: unknown) => void = () => undefined;
    const table = answers({
      start_page: { recent: [], cloneDefault: '/home/me' },
      recent_repos: [{ path: REPO, name: 'repo', opened: 1_756_000_000, missing: false }],
      ssh_keys: [],
      session_get: () => session(),
      tab_activate: (args: { id: number }) => {
        active = Number(args.id);
        return session();
      },
      tab_close: (args: { id: number }) => {
        tabsNow = tabsNow.filter((t) => t.id !== Number(args.id));
        active = tabsNow[0]?.id ?? 0;
        return session();
      },
      tab_open: (args: { path: string }) => {
        const there = tabsNow.find((t) => t.path === args.path);
        if (there) active = there.id;
        else {
          tabsNow = [...tabsNow, { id: 3, path: args.path, group: null }];
          active = 3;
        }
        return session();
      },
      open_repo: (args: { path: string }) => ({ path: args.path, gitDir: `${args.path}/.git`, gitVersion: '2.43.0', head: { kind: 'branch', name: 'master' }, state: 'clean', commitGraph: true }),
      repo_refs: (args: { path: string }) => (args.path === REPO ? [bref('refs/heads/master', 'master', { kind: 'local_branch' }, 0, 'origin/master'), bref('refs/remotes/origin/master', 'origin/master', { kind: 'remote_branch', remote: 'origin' }, 1)] : []),
      force_plan: { lease: { remote: 'origin', branch: 'master', expect: 'a'.repeat(40), tip: 'b'.repeat(40), urls: ['/srv/origin.git'] }, replaces: { kind: 'unproven' } },
      unpushed_merges: false,
      ssh_trust_host_key: null,
      repo_action: () =>
        new Promise((_, reject) => {
          fail = reject;
        }),
    });
    const { container } = mount(table);
    await waitFor(() => {
      if (container.querySelectorAll('li.row').length === 0) throw new Error('no rows yet');
    });
    await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'remote_list')).toBe(true));
    await fireEvent.click(container.querySelector('[aria-label="Pull"]') as HTMLButtonElement);
    await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'repo_action')).toBe(true));
    const close = [...document.querySelectorAll<HTMLElement>('button')].find((b) => b.getAttribute('aria-label') === 'Close repo (Ctrl W)');
    if (!close) throw new Error('no close for repo: ' + [...document.querySelectorAll<HTMLElement>('button')].map((b) => b.getAttribute('aria-label')).filter(Boolean).join('|'));
    await fireEvent.click(close);
    await waitFor(() => {
      if (!invoke.mock.calls.some(([cmd, a]) => cmd === 'open_repo' && (a as { path: string }).path === OTHER)) throw new Error('other not open');
    });
    await new Promise((r) => setTimeout(r, 50));
    // Ctrl+T, then the recent entry: the same repository in a new tab.
    await fireEvent.keyDown(window, { key: 't', ctrlKey: true });
    const line = await waitFor(() => {
      const found = [...container.querySelectorAll<HTMLButtonElement>('.start button.repo')].find((b) => b.title === REPO);
      if (!found) throw new Error('no recent entry');
      return found;
    });
    await fireEvent.click(line);
    await waitFor(() => {
      if (invoke.mock.calls.filter(([cmd, a]) => cmd === 'open_repo' && (a as { path: string }).path === REPO).length < 2) throw new Error('not reopened: ' + invoke.mock.calls.slice(invoke.mock.calls.findIndex(([c]) => c === 'tab_open')).map(([c, a]) => c + JSON.stringify(a)).join(' / '));
    });
    await waitFor(() => {
      if (container.querySelectorAll('li.row').length === 0) throw new Error('no rows yet');
    });
    await new Promise((r) => setTimeout(r, 50));
    fail({
      code: 'unknown_host_key',
      message: 'Host key verification failed.',
      hostKey: { host: 'git.example.invalid', kind: 'ED25519', fingerprint: 'SHA256:abc' },
    });
    await new Promise((r) => setTimeout(r, 100));

    expect(document.body.textContent).not.toContain('SHA256:abc');
    expect(invoke.mock.calls.filter(([cmd]) => cmd === 'repo_action')).toHaveLength(1);
  });

  it('opens no request once its tab closed beside another and the push landed', async () => {
    const OTHER = '/other';
    let tabsNow = [
      { id: 1, path: REPO, group: null },
      { id: 2, path: OTHER, group: null },
    ];
    let active = 1;
    const session = () => ({ tabs: tabsNow, active, groups: [] });
    let pushed = false;
    let release: () => void = () => undefined;
    const held = new Promise<void>((resolve) => {
      release = resolve;
    });
    const table = answers({
      start_page: { recent: [], cloneDefault: '/home/me' },
      recent_repos: [{ path: REPO, name: 'repo', opened: 1_756_000_000, missing: false }],
      ssh_keys: [],
      session_get: () => session(),
      tab_activate: (args: { id: number }) => {
        active = Number(args.id);
        return session();
      },
      tab_close: (args: { id: number }) => {
        tabsNow = tabsNow.filter((t) => t.id !== Number(args.id));
        active = tabsNow[0]?.id ?? 0;
        return session();
      },
      tab_open: (args: { path: string }) => {
        const there = tabsNow.find((t) => t.path === args.path);
        if (there) active = there.id;
        else {
          tabsNow = [...tabsNow, { id: 3, path: args.path, group: null }];
          active = 3;
        }
        return session();
      },
      open_repo: (args: { path: string }) => ({ path: args.path, gitDir: `${args.path}/.git`, gitVersion: '2.43.0', head: { kind: 'branch', name: 'master' }, state: 'clean', commitGraph: true }),
      hosting_status: { host: { kind: 'github', origin: 'https://github.com', owner: 'ada', repo: 'notes' }, detail: null, token: 'shared' },
      hosting_open_requests: [],
      hosting_everywhere: [],
      repo_refs: (args: { path: string }) =>
        args.path === REPO
          ? [
              bref('refs/heads/master', 'master', { kind: 'local_branch' }, 0, 'origin/master'),
              bref('refs/remotes/origin/master', 'origin/master', { kind: 'remote_branch', remote: 'origin' }, 1),
              bref('refs/heads/topic', 'topic', { kind: 'local_branch' }, 2),
              ...(pushed ? [bref('refs/remotes/origin/topic', 'origin/topic', { kind: 'remote_branch', remote: 'origin' }, 2)] : []),
            ]
          : [],
      repo_action: async (args: { action: { kind: string } }) => {
        if (args.action.kind !== 'push') return { what: args.action.kind, conflicted: false, stopped: false, message: '' };
        await held;
        pushed = true;
        return { what: 'push', conflicted: false, stopped: false, message: 'refs/heads/topic -> refs/heads/topic [new branch]' };
      },
      force_plan: null,
      unpushed_merges: false,
      hosting_create: { number: 7, title: 'topic', url: '', state: 'open', author: '', draft: false },
    });
    const { container } = mount(table);
    await waitFor(() => {
      if (container.querySelectorAll('li.row').length === 0) throw new Error('no rows yet');
    });
    await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'remote_list')).toBe(true));
    await new Promise((r) => setTimeout(r, 20));
    await fireEvent.click(await waitFor(() => {
      const found = container.querySelector('[title="What can be done with topic"]');
      if (!found) throw new Error('no topic yet');
      return found as HTMLElement;
    }));
    await fireEvent.click(await waitFor(() => {
      const found = [...container.querySelectorAll('.menu .label')].find((e) => e.textContent?.trim() === 'Open a pull request from topic');
      if (!found) throw new Error('no request item');
      return found.closest('button') as HTMLButtonElement;
    }));
    await fireEvent.click(await waitFor(() => {
      const found = container.querySelector('button.go');
      if (!found) throw new Error('no form');
      return found as HTMLButtonElement;
    }));
    await waitFor(() => {
      if (!sentActions().some((a) => a.kind === 'push')) throw new Error('no push yet');
    });
    const close = [...document.querySelectorAll<HTMLElement>('button')].find((b) => b.getAttribute('aria-label') === 'Close repo (Ctrl W)');
    await fireEvent.click(close as HTMLElement);
    await waitFor(() => {
      if (!invoke.mock.calls.some(([cmd, a]) => cmd === 'open_repo' && (a as { path: string }).path === OTHER)) throw new Error('other not open');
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
      if (invoke.mock.calls.filter(([cmd, a]) => cmd === 'open_repo' && (a as { path: string }).path === REPO).length < 2) throw new Error('not reopened');
    });
    await waitFor(() => {
      if (container.querySelectorAll('li.row').length === 0) throw new Error('no rows yet');
    });
    await new Promise((r) => setTimeout(r, 50));
    const formUp = container.querySelector('button.go') !== null;
    release();
    await new Promise((r) => setTimeout(r, 300));
    expect({ formUp, created: invoke.mock.calls.filter(([cmd]) => cmd === 'hosting_create').length }).toEqual({ formUp: false, created: 0 });
  });
});

describe('a ref dropped onto a branch, beside another of its short name', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  const transfer = { setData: () => undefined, getData: () => '', dropEffect: 'move', effectAllowed: 'all' };
  // By the full name in the title, since two pills here share the short one.
  const pill = (container: HTMLElement, name: string) =>
    waitFor(() => {
      const found = [...container.querySelectorAll('button.pill')].find((b) => b.getAttribute('title')?.endsWith(`\n${name}`));
      if (!found) throw new Error(`no ${name} pill`);
      return found as HTMLElement;
    });
  const tagged = (name: string, short: string, row: number) => ({
    ...bref(name, short, { kind: 'tag' }, row),
    kind: { kind: 'tag', annotated: false },
  });
  const onMain = () => ({
    open_repo: { path: REPO, gitDir: `${REPO}/.git`, gitVersion: '2.43.0', head: { kind: 'branch', name: 'main' }, state: 'clean', commitGraph: true },
    repo_action: (args: { action: { kind: string } }) => ({ what: args.action.kind, conflicted: false, stopped: false, message: '' }),
  });
  async function dropAndMerge(container: HTMLElement, from: string, to: string, title: string) {
    await fireEvent.dragStart(await pill(container, from), { dataTransfer: transfer });
    const target = await pill(container, to);
    await fireEvent.dragOver(target, { dataTransfer: transfer });
    await fireEvent.drop(target, { dataTransfer: transfer });
    const dialog = await waitFor(() => {
      const d = [...container.querySelectorAll('[role="dialog"]')].find((x) => x.textContent?.includes(title));
      if (!d) throw new Error('no question');
      return d as HTMLElement;
    });
    const merge = [...dialog.querySelectorAll('button')].find((b) => b.textContent?.trim() === 'Merge') as HTMLButtonElement;
    await fireEvent.click(merge);
  }

  it('merges the branch dropped, not a tag of its name', async () => {
    // `git merge v1` takes the tag first.
    const { container } = await shell({
      ...onMain(),
      repo_refs: [
        bref('refs/heads/v1', 'v1', { kind: 'local_branch' }, 0),
        tagged('refs/tags/v1', 'v1', 1),
        bref('refs/heads/main', 'main', { kind: 'local_branch' }, 2),
      ],
    });
    await dropAndMerge(container, 'refs/heads/v1', 'refs/heads/main', 'Bring v1 into main?');
    await waitFor(() => expect(sentActions()).toEqual([{ kind: 'merge', rev: 'refs/heads/v1', mode: 'auto', into: 'main' }]));
  });

  it('checks out the branch dropped on by its short name, which switches to it, before merging', async () => {
    // By its full name, `git checkout refs/heads/dev` detached HEAD at dev, and the merge into
    // dev was then refused.
    const { container } = await shell({
      ...onMain(),
      repo_refs: [
        bref('refs/heads/feature', 'feature', { kind: 'local_branch' }, 0),
        bref('refs/heads/dev', 'dev', { kind: 'local_branch' }, 1),
        bref('refs/heads/main', 'main', { kind: 'local_branch' }, 2),
      ],
    });
    await dropAndMerge(container, 'refs/heads/feature', 'refs/heads/dev', 'Bring feature into dev?');
    await waitFor(() =>
      expect(sentActions()).toEqual([
        { kind: 'checkout', rev: 'dev' },
        { kind: 'merge', rev: 'refs/heads/feature', mode: 'auto', into: 'dev' },
      ]),
    );
  });

  it('merges the remote branch dropped, not a local branch called like it', async () => {
    // `git merge origin/foo` takes refs/heads/origin/foo first.
    const { container } = await shell({
      ...onMain(),
      repo_refs: [
        bref('refs/remotes/origin/foo', 'origin/foo', { kind: 'remote_branch', remote: 'origin' }, 0),
        bref('refs/heads/origin/foo', 'origin/foo', { kind: 'local_branch' }, 1),
        bref('refs/heads/main', 'main', { kind: 'local_branch' }, 2),
      ],
    });
    await dropAndMerge(container, 'refs/remotes/origin/foo', 'refs/heads/main', 'Bring origin/foo into main?');
    await waitFor(() =>
      expect(sentActions()).toEqual([{ kind: 'merge', rev: 'refs/remotes/origin/foo', mode: 'auto', into: 'main' }]),
    );
  });

  it('brings nothing into a remote branch, which only a push moves, nor into a local one called like it', async () => {
    // Checked out by its full name, the remote branch detached HEAD and the merge was refused;
    // by its short name, a local branch called `origin/foo` was checked out and took the merge.
    for (const head of ['main', 'origin/foo']) {
      invoke.mockReset();
      const { container, unmount } = await shell({
        ...onMain(),
        repo_head: { name: head, detached: false },
        repo_refs: [
          bref('refs/heads/feature', 'feature', { kind: 'local_branch' }, 0),
          bref('refs/remotes/origin/foo', 'origin/foo', { kind: 'remote_branch', remote: 'origin' }, 1),
          bref('refs/heads/origin/foo', 'origin/foo', { kind: 'local_branch' }, 2),
          bref('refs/heads/main', 'main', { kind: 'local_branch' }, 3),
        ],
      });
      await fireEvent.dragStart(await pill(container, 'refs/heads/feature'), { dataTransfer: transfer });
      await fireEvent.drop(await pill(container, 'refs/remotes/origin/foo'), { dataTransfer: transfer });

      await waitFor(() => expect(container.textContent).toContain('Nothing brought into origin/foo'), { timeout: 2000 });
      expect([...container.querySelectorAll('[role="dialog"]')].some((d) => d.textContent?.includes('Bring'))).toBe(false);
      expect(sentActions(), head).toEqual([]);
      unmount();
    }
  });

  it('offers the push of a remote branch only where a branch of its name is here to drop', async () => {
    // Offered with no branch `foo` here, it told the user to drag a branch they did not have.
    for (const [local, offered] of [[false, false], [true, true]] as const) {
      invoke.mockReset();
      const { container, unmount } = await shell({
        ...onMain(),
        repo_refs: [
          bref('refs/heads/feature', 'feature', { kind: 'local_branch' }, 0),
          bref('refs/remotes/origin/foo', 'origin/foo', { kind: 'remote_branch', remote: 'origin' }, 1),
          tagged('refs/tags/foo', 'foo', 2),
          ...(local ? [bref('refs/heads/foo', 'foo', { kind: 'local_branch' }, 3)] : []),
          bref('refs/heads/main', 'main', { kind: 'local_branch' }, 4),
        ],
      });
      await fireEvent.dragStart(await pill(container, 'refs/heads/feature'), { dataTransfer: transfer });
      await fireEvent.drop(await pill(container, 'refs/remotes/origin/foo'), { dataTransfer: transfer });

      await waitFor(() => expect(container.textContent).toContain('Nothing brought into origin/foo'), { timeout: 2000 });
      expect(container.textContent?.includes('drop foo onto origin/foo'), String(local)).toBe(offered);
      expect(sentActions()).toEqual([]);
      unmount();
    }
  });

  it('asks nothing and does nothing for a branch dropped on a tag, and marks only the branch as checked out', async () => {
    const { container } = await shell({
      ...onMain(),
      repo_refs: [
        bref('refs/heads/feature', 'feature', { kind: 'local_branch' }, 0),
        tagged('refs/tags/main', 'main', 1),
        bref('refs/heads/main', 'main', { kind: 'local_branch' }, 2),
      ],
    });
    await waitFor(() => expect(container.querySelectorAll('button.pill.head')).toHaveLength(1));
    expect(container.querySelector('button.pill.head')?.getAttribute('title')).toBe('main\nrefs/heads/main');

    await fireEvent.dragStart(await pill(container, 'refs/heads/feature'), { dataTransfer: transfer });
    const tag = await pill(container, 'refs/tags/main');
    await fireEvent.dragOver(tag, { dataTransfer: transfer });
    expect(tag.classList.contains('over')).toBe(false);
    await fireEvent.drop(tag, { dataTransfer: transfer });
    await new Promise((r) => setTimeout(r, 50));

    expect([...container.querySelectorAll('[role="dialog"]')].some((d) => d.textContent?.includes('Bring'))).toBe(false);
    expect(sentActions()).toEqual([]);
  });
});

describe('a submodule panel read answering late', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  it('shows nothing of it in the panel of another submodule opened since', async () => {
    let answerLib: () => void = () => undefined;
    const { container } = await shell({
      repo_submodules: [
        { name: 'lib', path: 'lib', url: 'git@h.example.invalid:t/lib.git', pinned: 'd'.repeat(40), initialised: true },
        { name: 'tool', path: 'tool', url: 'git@h.example.invalid:t/tool.git', pinned: 'e'.repeat(40), initialised: true },
      ],
      submodule_revision: null,
      submodule_ssh: (args: { path: string; submodule: string }) => {
        const at = args.submodule;
        if (at === 'lib') {
          return new Promise((r) => {
            answerLib = () => r({ key: '/k/id_a', inherited: { kind: 'appLevel' } });
          });
        }
        return { key: null, inherited: { kind: 'appLevel' } };
      },
      ssh_keys: [
        { path: '/k/id_a', publicPath: '/k/id_a.pub', comment: 'a@example.invalid', kind: 'ssh-ed25519', tooOpen: false },
        { path: '/k/id_b', publicPath: '/k/id_b.pub', comment: 'b@example.invalid', kind: 'ssh-ed25519', tooOpen: false },
      ],
      ssh_read_app: { useAgent: true, privateKey: '', publicKey: '', command: null, credentialHelper: '' },
    });
    const dotsOf = async (i: number) =>
      waitFor(() => {
        const found = container.querySelectorAll<HTMLElement>('[title="What can be done with this submodule"]');
        if (found.length < 2) throw new Error('no submodule rows');
        return found[i] as HTMLElement;
      });
    const pick = async (label: string) => {
      const item = await waitFor(() => {
        const found = [...document.querySelectorAll('.menu .label')].find((e) => e.textContent?.trim() === label);
        if (!found) throw new Error('no menu item ' + label);
        return found.closest('button') as HTMLButtonElement;
      });
      await fireEvent.click(item);
    };
    const sheet = async () =>
      waitFor(() => {
        const s = container.querySelector<HTMLElement>('[role="dialog"][aria-label="Edit submodule"]');
        if (!s) throw new Error('no sheet');
        return s;
      });

    // lib's panel: its key read is slow.
    await fireEvent.click(await dotsOf(0));
    await pick('Edit this submodule…');
    const first = await sheet();
    // Closed, and tool's panel opened; tool's read answers at once.
    await fireEvent.click(first.querySelector('button[aria-label^="Close"]') as HTMLButtonElement);
    await waitFor(() => {
      if (container.querySelector('[role="dialog"][aria-label="Edit submodule"]')) throw new Error('still up');
    });
    await fireEvent.click(await dotsOf(1));
    await pick('Edit this submodule…');
    const second = await sheet();
    const path = () => (second.querySelector('input[readonly]') as HTMLInputElement).value;
    const picker = () => second.querySelector('.sshkey select') as HTMLSelectElement;
    await waitFor(() => {
      if (picker().disabled) throw new Error('tool read not in');
    });
    const before = picker().value;
    // lib's read answers now, while tool's panel is up.
    answerLib();
    await new Promise((r) => setTimeout(r, 50));
    const panelOf = path();
    const shown = picker().value;
    expect(panelOf).toBe('tool');
    expect(shown).toBe(before);
  });

  it('shows none of its commit in the panel of another submodule opened since', async () => {
    let answerLib: () => void = () => undefined;
    const { container } = await shell({
      repo_submodules: [
        { name: 'lib', path: 'lib', url: 'git@h.example.invalid:t/lib.git', pinned: 'd'.repeat(40), initialised: true },
        { name: 'tool', path: 'tool', url: 'git@h.example.invalid:t/tool.git', pinned: 'e'.repeat(40), initialised: true },
      ],
      submodule_revision: (args: { submodule: string }) => {
        if (args.submodule === 'lib') {
          return new Promise((r) => {
            answerLib = () => r({ oid: 'd'.repeat(40), summary: 'a commit of lib', time: 0, inSync: true });
          });
        }
        return { oid: 'e'.repeat(40), summary: 'a commit of tool', time: 0, inSync: true };
      },
      submodule_ssh: { key: null, inherited: { kind: 'appLevel' } },
      ssh_keys: [
        { path: '/k/id_a', publicPath: '/k/id_a.pub', comment: 'a@example.invalid', kind: 'ssh-ed25519', tooOpen: false },
        { path: '/k/id_b', publicPath: '/k/id_b.pub', comment: 'b@example.invalid', kind: 'ssh-ed25519', tooOpen: false },
      ],
      ssh_read_app: { useAgent: true, privateKey: '', publicKey: '', command: null, credentialHelper: '' },
    });
    const dotsOf = async (i: number) =>
      waitFor(() => {
        const found = container.querySelectorAll<HTMLElement>('[title="What can be done with this submodule"]');
        if (found.length < 2) throw new Error('no submodule rows');
        return found[i] as HTMLElement;
      });
    const pick = async (label: string) => {
      const item = await waitFor(() => {
        const found = [...document.querySelectorAll('.menu .label')].find((e) => e.textContent?.trim() === label);
        if (!found) throw new Error('no menu item ' + label);
        return found.closest('button') as HTMLButtonElement;
      });
      await fireEvent.click(item);
    };
    const sheet = async () =>
      waitFor(() => {
        const s = container.querySelector<HTMLElement>('[role="dialog"][aria-label="Edit submodule"]');
        if (!s) throw new Error('no sheet');
        return s;
      });

    // lib's panel: its key read is slow.
    await fireEvent.click(await dotsOf(0));
    await pick('Edit this submodule…');
    const first = await sheet();
    // Closed, and tool's panel opened; tool's read answers at once.
    await fireEvent.click(first.querySelector('button[aria-label^="Close"]') as HTMLButtonElement);
    await waitFor(() => {
      if (container.querySelector('[role="dialog"][aria-label="Edit submodule"]')) throw new Error('still up');
    });
    await fireEvent.click(await dotsOf(1));
    await pick('Edit this submodule…');
    const second = await sheet();
    const path = () => (second.querySelector('input[readonly]') as HTMLInputElement).value;
    const picker = () => second.querySelector('.sshkey select') as HTMLSelectElement;
    await waitFor(() => {
      if (picker().disabled) throw new Error('tool read not in');
    });
    await waitFor(() => {
      if (!second.textContent?.includes('a commit of tool')) throw new Error('tool revision not in');
    });
    // lib's read answers now, while tool's panel is up.
    answerLib();
    await new Promise((r) => setTimeout(r, 50));
    expect(path()).toBe('tool');
    expect(second.textContent).not.toContain('a commit of lib');
  });
});

describe('a refusal that asks again', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  // Read once the failure was answered, the report was already cleared by the status read that
  // a failure starts, and git's refusal came as a toast with nothing asked.
  it('asks for a branch name again, with git\'s reason', async () => {
    const { container } = await shell({
      repo_action: (a: { action: { kind: string } }) => {
        if (a.action.kind === 'branchCreate') {
          throw { code: 'git_failed', message: "git branch exited with 128: fatal: 'bad..name' is not a valid branch name" };
        }
        return { what: a.action.kind, conflicted: false, stopped: false, message: '' };
      },
    });
    await waitFor(() => expect(invoke.mock.calls.some(([cmd]) => cmd === 'remote_list')).toBe(true));
    await fireEvent.click(container.querySelector('[aria-label="Branch"]') as HTMLButtonElement);
    const question = () => [...container.querySelectorAll('[role="dialog"]')].find((x) => x.textContent?.includes('New branch'));
    const first = await waitFor(() => {
      const d = question();
      if (!d) throw new Error('no question');
      return d as HTMLElement;
    });
    const input = first.querySelector('input') as HTMLInputElement;
    input.value = 'bad..name';
    await fireEvent.input(input);
    await fireEvent.click([...first.querySelectorAll('button')].find((b) => b.textContent?.trim() === 'Create branch') as HTMLElement);
    await waitFor(() => expect(sentActions().some((a) => a.kind === 'branchCreate')).toBe(true));

    await waitFor(() => {
      if (!question()?.textContent?.includes('is not a valid branch name')) throw new Error('not asked again');
    });
  });

  it('offers to remove a working tree with changes in it anyway', async () => {
    const { container } = await shell({
      repo_worktrees: [
        { path: '/repo', head: 'a'.repeat(40), branch: 'master', locked: false, bare: false, main: true },
        { path: '/repo-wt', head: 'b'.repeat(40), branch: 'side', locked: false, bare: false, main: false },
      ],
      repo_action: (a: { action: { kind: string; force?: boolean } }) => {
        if (a.action.kind === 'worktreeRemove' && a.action.force !== true) {
          throw { code: 'git_failed', message: "git worktree exited with 128: fatal: '/repo-wt' contains modified or untracked files, use --force to delete it" };
        }
        return { what: a.action.kind, conflicted: false, stopped: false, message: '' };
      },
    });
    const dots = await waitFor(() => {
      const b = [...container.querySelectorAll<HTMLButtonElement>('button.dots')].find((x) => x.title === 'What can be done with this working tree' && x.closest('li')?.textContent?.includes('repo-wt'));
      if (!b) throw new Error('no worktree row');
      return b;
    });
    await fireEvent.click(dots);
    const item = await waitFor(() => {
      const f = [...document.querySelectorAll('.menu button.row')].find((b) => b.textContent?.includes('Remove this working tree'));
      if (!f) throw new Error('no item');
      return f as HTMLElement;
    });
    await fireEvent.click(item);
    const first = await waitFor(() => {
      const d = [...container.querySelectorAll('[role="dialog"]')].find((x) => x.textContent?.includes('Remove the working tree'));
      if (!d) throw new Error('no first question');
      return d as HTMLElement;
    });
    await fireEvent.click([...first.querySelectorAll('button')].find((b) => b.textContent?.trim() === 'Remove it') as HTMLElement);
    const second = await waitFor(() => {
      const d = [...container.querySelectorAll('[role="dialog"]')].find((x) => x.textContent?.includes('Remove it anyway'));
      if (!d) throw new Error('not offered');
      return d as HTMLElement;
    });
    await fireEvent.click([...second.querySelectorAll('button')].find((b) => b.textContent?.trim() === 'Throw them away') as HTMLElement);

    await waitFor(() => expect(sentActions().filter((a) => a.kind === 'worktreeRemove').map((a) => (a as { force?: boolean }).force)).toEqual([false, true]));
  });
});

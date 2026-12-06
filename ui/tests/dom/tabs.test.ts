// @vitest-environment happy-dom
import { cleanup, render, waitFor } from '@testing-library/svelte';
import { fireEvent } from '@testing-library/dom';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { decodeFrame, oidOf } from '../../src/graph/frame';

/**
 * Two repositories in two tabs, and what has to happen when the user moves between them.
 *
 * The state modules are reloaded per repository, but several are not: a commit selected in one
 * repository, a diff opened from it, a scroll position. None of that means anything in the
 * other one, and showing it there is showing another repository's contents under this
 * repository's name.
 */
const frameBytes = readFileSync(resolve(process.cwd(), 'tests/fixtures/frame.bin'));
const frameBuffer = () =>
  frameBytes.buffer.slice(frameBytes.byteOffset, frameBytes.byteOffset + frameBytes.byteLength);

/**
 * The object ids the fixture frame actually holds.
 *
 * Metadata is keyed by object id, because a row is a position in one walk and the walk is
 * replaced whenever the repository moves. A stub that answered with invented ids would be
 * answering about commits that are not on those rows.
 */
const frameOids = (() => {
  const frame = decodeFrame(frameBuffer());
  return Array.from({ length: frame.rowCount }, (_, r) => oidOf(frame, r));
})();

const invoke = vi.hoisted(() => vi.fn());
vi.mock('@tauri-apps/api/core', () => ({ invoke }));
vi.mock('../../src/ipc/invoke', () => ({ invoke, isPreview: () => false }));
// The window subscribes to terminal output and to repository changes. Neither channel
// exists without the Tauri shell, and the real `listen` throws rather than returning. The
// handlers are kept so a test can say a shell exited.
const listeners = vi.hoisted(() => new Map<string, (event: { payload: unknown }) => void>());
/** How many subscriptions to each channel are live. */
const live = vi.hoisted(() => new Map<string, number>());
/** Holds the subscription to shell 11's channels while set, as a slow `listen` would. */
const gate = vi.hoisted(() => ({ hold: null as Promise<void> | null }));
/** Every handler ever subscribed, kept after it is dropped, for an event that arrives late. */
const heard = vi.hoisted(() => new Map<string, (event: { payload: unknown }) => void>());
vi.mock('@tauri-apps/api/event', () => ({
  listen: async (name: string, handler: (event: { payload: unknown }) => void) => {
    if (gate.hold !== null && name.startsWith('terminal://11')) await gate.hold;
    heard.set(name, handler);
    listeners.set(name, handler);
    live.set(name, (live.get(name) ?? 0) + 1);
    return () => {
      listeners.delete(name);
      live.set(name, (live.get(name) ?? 1) - 1);
    };
  },
}));
vi.mock('@tauri-apps/plugin-dialog', () => ({ open: vi.fn() }));
vi.mock('@tauri-apps/plugin-opener', () => ({ openUrl: vi.fn() }));

import App from '../../src/app/App.svelte';

// Each test mounts its own window, and every window listens on the one `window`: left mounted,
// the earlier ones answered the keys a later test pressed, and a toggle toggled them all.
afterEach(cleanup);

const A = '/repos/alpha';
const B = '/repos/beta';

/** A session with both tabs, active as given, the first showing the submodule entered. */
function session(active: number) {
  return {
    tabs: [
      { id: 1, path: A, group: null, submodule: entered },
      { id: 2, path: B, group: null },
    ],
    active,
    groups: [],
  };
}

let active = 1;
let entered: string | null = null;

function wire() {
  active = 1;
  entered = null;
  invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
    const path = String(args['path'] ?? '');
    switch (cmd) {
      case 'initial_repo':
        return A;
      case 'session_get':
        return session(active);
      case 'tab_activate':
        active = Number(args['id']);
        return session(active);
      case 'tab_enter_submodule':
        entered = path;
        return session(active);
      case 'tab_leave_submodule':
        entered = null;
        return session(active);
      case 'tab_open':
      case 'tab_close':
        return session(active);
      case 'open_repo':
        return {
          path,
          gitDir: `${path}/.git`,
          gitVersion: '2.43.0',
          head: { kind: 'branch', name: path === A ? 'alpha-main' : 'beta-main' },
          state: 'clean',
          commitGraph: true,
        };
      case 'binary_self_test':
        return Uint8Array.from({ length: 4096 }, (_, i) => i % 251).buffer;
      case 'graph_frame':
        return frameBuffer();
      case 'row_metadata':
        return frameOids.map((oid, i) => ({
          oid,
          author: 'A',
          email: 'a@b.c',
          time: 1_756_000_000,
          summary: `${path === A ? 'alpha' : 'beta'} commit ${i}`,
          body: '',
        }));
      case 'commit_detail':
        return {
          commit: {
            oid: String(args['rev'] ?? ''),
            parents: [],
            author: { name: 'A', email: 'a@b.c', time: 1_756_000_000 },
            committer: { name: 'A', email: 'a@b.c', time: 1_756_000_000 },
            summary: `${path === A ? 'alpha' : 'beta'} detail`,
            body: '',
          },
          files: [{ path: 'one.txt', oldPath: null, change: 'modified' }],
        };
      case 'file_diff':
        return {
          path: 'one.txt',
          oldPath: null,
          change: 'modified',
          binary: false,
          added: 1,
          removed: 0,
          tooLarge: false,
          mode: null,
          hunks: [],
        };
      case 'terminal_open':
        return { id: path === A ? 11 : 22, shell: '/bin/sh' };
      case 'terminal_write':
      case 'terminal_listening':
      case 'terminal_resize':
      case 'terminal_close':
        return null;
      case 'repo_status':
        return { entries: [], conflicted: [] };
      case 'repo_operation':
        return {
          state: 'clean',
          labels: { ours: '', theirs: '', swapped: false },
          progress: null,
          headName: null,
          stoppedAt: null,
          interactive: false,
          resumable: true,
        };
      case 'hosting_status':
        return { host: null, detail: 'no remotes', token: 'none' };
      case 'repo_submodules':
        return path === A
          ? [
              {
                name: 'lib/berkeley-db',
                path: 'lib/berkeley-db',
                url: 'https://example.com/db.git',
                pinned: '0'.repeat(40),
                initialised: true,
              },
              {
                name: 'lib/never-cloned',
                path: 'lib/never-cloned',
                url: 'https://example.com/n.git',
                pinned: '1'.repeat(40),
                initialised: false,
              },
            ]
          : [];
      case 'repo_bisection':
        return null;
      default:
        return [];
    }
  });
}

/** The two tabs, with `answer` standing in front of the usual answers. */
async function shell(answer?: (cmd: string, args: Record<string, unknown>) => unknown) {
  wire();
  const answering = invoke.getMockImplementation();
  if (answer && answering) {
    invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
      const mine = await answer(cmd, args);
      return mine === undefined ? answering(cmd, args) : mine;
    });
  }
  const view = render(App);
  await waitFor(() => {
    if (view.container.querySelectorAll('li.row').length === 0) throw new Error('no rows');
  });
  return view;
}

/** Clicks the tab whose label matches. */
async function switchTo(container: HTMLElement, label: string) {
  const tab = [...container.querySelectorAll('nav .tab button.pick')].find((b) =>
    b.textContent?.includes(label),
  );
  expect(tab, `a tab labelled ${label}`).toBeDefined();
  await fireEvent.click(tab as HTMLButtonElement);
}

describe('two repositories in two tabs', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  it('opens both and shows the active one', async () => {
    const { container } = await shell();
    expect(container.querySelectorAll('nav .tab')).toHaveLength(2);
    await waitFor(() => {
      if (!container.textContent?.includes('alpha commit')) throw new Error('not alpha yet');
    });
    expect(container.querySelector('.status')?.textContent).toContain('alpha-main');
  });

  it('loads the other repository when its tab is picked', async () => {
    const { container } = await shell();
    await switchTo(container, 'beta');
    await waitFor(() => {
      if (!container.textContent?.includes('beta commit')) throw new Error('not beta yet');
    });
    expect(container.querySelector('.status')?.textContent).toContain('beta-main');
    // And the branch it left is no longer on screen anywhere.
    expect(container.textContent).not.toContain('alpha commit');
  });

  it('does not carry a selected commit across', async () => {
    // The detail panel would otherwise describe a commit from another repository under this
    // repository's name.
    const { container } = await shell();
    const row = container.querySelector('li.row button.hit') as HTMLButtonElement;
    await fireEvent.click(row);
    await waitFor(() => {
      if (!container.textContent?.includes('alpha detail')) throw new Error('no detail yet');
    });

    await switchTo(container, 'beta');
    await waitFor(() => {
      if (!container.textContent?.includes('beta commit')) throw new Error('not beta yet');
    });
    expect(container.textContent).not.toContain('alpha detail');
    // The sidebar is an <aside> too; the detail panel is the last one.
    const panels = [...container.querySelectorAll('aside')];
    expect(panels.at(-1)?.textContent).toContain('Select a commit');
  });

  it('does not leave another repository’s diff open', async () => {
    const { container } = await shell();
    await fireEvent.click(container.querySelector('li.row button.hit') as HTMLButtonElement);
    await waitFor(() => {
      if (!container.querySelector('ul.files button')) throw new Error('no files yet');
    });
    await fireEvent.click(container.querySelector('ul.files button') as HTMLButtonElement);
    await waitFor(() => {
      if (!container.querySelector('section.diff')) throw new Error('no diff yet');
    });

    await switchTo(container, 'beta');
    await waitFor(() => {
      if (!container.textContent?.includes('beta commit')) throw new Error('not beta yet');
    });
    expect(container.querySelector('section.diff')).toBeNull();
  });

  it('shows a submodule inside the tab that declares it, not in a tab of its own', async () => {
    // A submodule belongs to the repository that declares it, at the commit that repository
    // records. A second tab loses that relationship and leaves two entries in the bar with no
    // way to tell which came from which.
    const { container } = await shell();
    // The section is there in every repository, so it is the rows that say the list has been
    // read. The header is a row as well; the submodules are the ones in the list.
    const rows = await waitFor(() => {
      const found = [...container.querySelectorAll('[data-section="submodules"] li .row')];
      if (found.length === 0) throw new Error('no submodules listed');
      return found as HTMLElement[];
    });
    expect(rows).toHaveLength(2);

    // Through the menu, since the row itself is not a control.
    await fireEvent.click(rows[0]?.querySelector('.dots') as HTMLElement);
    const open = [...document.querySelectorAll('.menu .label')].find(
      (e) => e.textContent?.trim() === 'Open this submodule',
    ) as HTMLElement;
    expect(open, 'the menu offers to open it').toBeTruthy();
    await fireEvent.click(open);

    await waitFor(() => {
      const entered = invoke.mock.calls.filter(([cmd]) => cmd === 'tab_enter_submodule').at(-1);
      if (!entered) throw new Error('no submodule entered');
      expect(entered[1]).toEqual({ id: 1, path: 'lib/berkeley-db' });
    });
    // And no tab was opened for it.
    const opened = invoke.mock.calls.filter(([cmd]) => cmd === 'tab_open');
    expect(opened.every(([, args]) => (args as { path: string }).path !== `${A}/lib/berkeley-db`))
      .toBe(true);
  });

  it('starts the other repository at the top of its history', async () => {
    const { container } = await shell();
    const scroller = container.querySelector('.graph') as HTMLElement;
    scroller.scrollTop = 4000;
    await fireEvent.scroll(scroller);

    await switchTo(container, 'beta');
    await waitFor(() => {
      if (!container.textContent?.includes('beta commit')) throw new Error('not beta yet');
    });
    // Row 900 of one history is not row 900 of another.
    expect(scroller.scrollTop).toBe(0);
  });

  it('opens the terminal in the repository the tab is showing', async () => {
    // The shell was started once for the window, in whichever repository was open first, and
    // every other tab then showed a prompt sitting in that checkout.
    const { container } = await shell();
    await waitFor(() => {
      const opened = invoke.mock.calls.filter(([cmd]) => cmd === 'terminal_open');
      if (opened.length === 0) throw new Error('no shell yet');
    });
    expect(
      invoke.mock.calls
        .filter(([cmd]) => cmd === 'terminal_open')
        .map(([, args]) => (args as { path: string }).path),
    ).toEqual([A]);

    await switchTo(container, 'beta');
    await waitFor(() => {
      const paths = invoke.mock.calls
        .filter(([cmd]) => cmd === 'terminal_open')
        .map(([, args]) => (args as { path: string }).path);
      if (!paths.includes(B)) throw new Error('no shell in the second repository');
    });
  });

  it('keeps the repository’s shell while its tab shows one of its submodules', async () => {
    // The tab's path then named the submodule alone, and the shell of the repository the tab
    // still belongs to was closed, with whatever was running in it.
    const { container } = await shell();
    await waitFor(() => {
      if (!invoke.mock.calls.some(([cmd]) => cmd === 'terminal_open')) throw new Error('no shell yet');
    });
    const rows = await waitFor(() => {
      const found = [...container.querySelectorAll('[data-section="submodules"] li .row')];
      if (found.length === 0) throw new Error('no submodules listed');
      return found as HTMLElement[];
    });
    await fireEvent.click(rows[0]?.querySelector('.dots') as HTMLElement);
    const open = [...document.querySelectorAll('.menu .label')].find(
      (e) => e.textContent?.trim() === 'Open this submodule',
    ) as HTMLElement;
    await fireEvent.click(open);
    await waitFor(() => {
      const opened = invoke.mock.calls.filter(([cmd]) => cmd === 'terminal_open');
      if (opened.length < 2) throw new Error('no shell in the submodule yet');
    });
    await new Promise((r) => setTimeout(r, 50));

    expect(invoke.mock.calls.filter(([cmd]) => cmd === 'terminal_close')).toEqual([]);
  });

  it('keeps each repository’s shell, rather than starting another on every visit', async () => {
    // The working directory is the point, but so is a half-typed command: coming back to a tab
    // has to come back to the same shell.
    const { container } = await shell();
    await switchTo(container, 'beta');
    await waitFor(() => {
      if (!container.textContent?.includes('beta commit')) throw new Error('not beta yet');
    });
    await switchTo(container, 'alpha');
    await waitFor(() => {
      if (!container.textContent?.includes('alpha commit')) throw new Error('not alpha yet');
    });

    const paths = invoke.mock.calls
      .filter(([cmd]) => cmd === 'terminal_open')
      .map(([, args]) => (args as { path: string }).path);
    expect(paths.filter((p) => p === A)).toHaveLength(1);
    expect(paths.filter((p) => p === B)).toHaveLength(1);
    expect(invoke.mock.calls.filter(([cmd]) => cmd === 'terminal_close')).toHaveLength(0);
  });

  it('keeps the pane of a repository it is not showing, rather than rebuilding it', async () => {
    // Rebuilding the pane per tab starts no second shell, but xterm holds the scrollback and
    // the subscription to the shell's output — so a rebuilt pane comes back blank in front of
    // a shell that is still running.
    const { container } = await shell();
    await switchTo(container, 'beta');
    await waitFor(() => {
      if (container.querySelectorAll('.term .pane').length < 2) throw new Error('one pane');
    });

    const panes = [...container.querySelectorAll('.term .pane')] as HTMLElement[];
    expect(panes).toHaveLength(2);
    expect(panes.filter((p) => !p.hidden)).toHaveLength(1);
  });

  it('keeps the very pane across a tab switch, rather than one rebuilt in its place', async () => {
    // A switch puts the loading screen up in place of the workspace, and the terminal was
    // inside the workspace: every pane was rebuilt on every switch, blank in front of a shell
    // still running, and what it printed meanwhile went nowhere.
    const { container } = await shell();
    await waitFor(() => {
      if (container.querySelector('.term .pane') === null) throw new Error('no pane yet');
    });
    const alpha = container.querySelector('.term .pane');

    await switchTo(container, 'beta');
    await waitFor(() => {
      if (!container.textContent?.includes('beta commit')) throw new Error('not beta yet');
    });
    await switchTo(container, 'alpha');
    await waitFor(() => {
      if (!container.textContent?.includes('alpha commit')) throw new Error('not alpha yet');
    });

    expect([...container.querySelectorAll('.term .pane')]).toContain(alpha);
  });

  it('keeps the pane while the new-tab page is up', async () => {
    const { container } = await shell();
    await waitFor(() => {
      if (container.querySelector('.term .pane') === null) throw new Error('no pane yet');
    });
    const alpha = container.querySelector('.term .pane');

    await fireEvent.keyDown(window, { key: 't', ctrlKey: true });
    await waitFor(() => {
      if (!container.textContent?.includes('Repositories')) throw new Error('no start page yet');
    });
    expect(container.querySelector<HTMLElement>('.term')?.hidden).toBe(true);
    await fireEvent.keyDown(window, { key: 'w', ctrlKey: true });
    await waitFor(() => {
      if (container.textContent?.includes('Repositories')) throw new Error('still on it');
    });

    expect(container.querySelector('.term .pane')).toBe(alpha);
    expect(container.querySelector<HTMLElement>('.term')?.hidden).toBe(false);
  });

  it('keeps the pane while the terminal is hidden, so it comes back showing what it did', async () => {
    // Hiding the terminal unmounted every pane while their shells ran on. Shown again, it was
    // a blank pane with no prompt, and whatever the shell printed meanwhile had gone nowhere.
    const { container } = await shell();
    await waitFor(() => {
      if (container.querySelector('.term .pane') === null) throw new Error('no pane yet');
    });
    const pane = container.querySelector('.term .pane');
    const toggle = () => fireEvent.keyDown(window, { key: '`', ctrlKey: true });

    await toggle();
    await waitFor(() => {
      const term = container.querySelector<HTMLElement>('.term');
      if (term !== null && !term.hidden) throw new Error('still showing');
    });
    expect(container.querySelector('.term .pane')).toBe(pane);

    await toggle();
    await waitFor(() => {
      if (container.querySelector<HTMLElement>('.term')?.hidden !== false) {
        throw new Error('not back');
      }
    });
    expect(container.querySelector('.term .pane')).toBe(pane);
    expect(invoke.mock.calls.filter(([cmd]) => cmd === 'terminal_open')).toHaveLength(1);
    expect(invoke.mock.calls.filter(([cmd]) => cmd === 'terminal_close')).toHaveLength(0);
  });

  it('gives the keys back when the terminal is hidden, and takes them when it is shown', async () => {
    // A hidden pane that kept the focus would send what is typed next to a shell nobody sees.
    const { container } = await shell();
    await waitFor(() => {
      if (!container.querySelector('.term')?.contains(document.activeElement)) {
        throw new Error('the terminal never took the keys');
      }
    });
    const toggle = () => fireEvent.keyDown(window, { key: '`', ctrlKey: true });

    await toggle();
    await waitFor(() => {
      if (container.querySelector('.term')?.contains(document.activeElement)) {
        throw new Error('the hidden terminal kept the keys');
      }
    });

    await toggle();
    await waitFor(() => {
      if (!container.querySelector('.term')?.contains(document.activeElement)) {
        throw new Error('the terminal shown again did not take the keys');
      }
    });
  });

  it('starts a shell again when the terminal is shown after the last one exited', async () => {
    // Rebuilt on every showing, the pane started one; kept, it has to notice it needs one.
    const { container } = await shell();
    await waitFor(() => {
      if (!listeners.has('terminal://11/closed')) throw new Error('not listening yet');
    });
    listeners.get('terminal://11/closed')?.({ payload: null });
    const toggle = () => fireEvent.keyDown(window, { key: '`', ctrlKey: true });

    await toggle();
    await toggle();

    await waitFor(() => {
      const opened = invoke.mock.calls.filter(([cmd]) => cmd === 'terminal_open');
      if (opened.length < 2) throw new Error('no second shell');
    });
    expect(container.querySelectorAll('.term .pane')).toHaveLength(1);
  });
  it('listens to the shell once when it is started again while it is still starting', async () => {
    // Each start wired the pane once its shell answered, and both answers were the same
    // shell: every line it printed came out twice.
    live.clear();
    let release: () => void = () => undefined;
    const slow = new Promise<void>((resolve) => (release = resolve));
    const { container } = await shell(async (cmd) => {
      if (cmd !== 'terminal_open') return undefined;
      await slow;
      return { id: 11, shell: '/bin/sh' };
    });
    const again = await waitFor(() => {
      const found = container.querySelector<HTMLButtonElement>('[aria-label="Start the shell again"]');
      if (!found) throw new Error('no pane yet');
      return found;
    });

    await fireEvent.click(again);
    release();

    await waitFor(() => {
      if (!listeners.has('terminal://11')) throw new Error('not listening yet');
    });
    await new Promise((r) => setTimeout(r, 30));
    expect(live.get('terminal://11')).toBe(1);
  });

  it('types into the new shell alone after one has exited and another started', async () => {
    // Each start added a keystroke handler and none was taken away: every key went to the
    // shell that had exited as well, and each was refused there.
    let opened = 0;
    const { container } = await shell((cmd) => {
      if (cmd !== 'terminal_open') return undefined;
      opened += 1;
      return { id: opened === 1 ? 11 : 33, shell: '/bin/sh' };
    });
    await waitFor(() => {
      if (!listeners.has('terminal://11/closed')) throw new Error('not listening yet');
    });
    listeners.get('terminal://11/closed')?.({ payload: null });
    const toggle = () => fireEvent.keyDown(window, { key: '`', ctrlKey: true });
    await toggle();
    await toggle();
    await waitFor(() => {
      if (!listeners.has('terminal://33/closed')) throw new Error('no second shell yet');
    });
    invoke.mockClear();

    const keys = container.querySelector('.term textarea') as HTMLTextAreaElement;
    await fireEvent.keyDown(keys, { key: 'x', code: 'KeyX', keyCode: 88 });
    await fireEvent.keyPress(keys, { key: 'x', charCode: 120, keyCode: 120 });

    await waitFor(() => {
      if (!invoke.mock.calls.some(([cmd]) => cmd === 'terminal_write')) throw new Error('nothing typed');
    });
    const to = invoke.mock.calls
      .filter(([cmd]) => cmd === 'terminal_write')
      .map(([, a]) => (a as { id: number }).id);
    expect(new Set(to)).toEqual(new Set([33]));
  });

  it('leaves the keys with Preferences when a tab switch under it shows a terminal', async () => {
    // Changing tab works over Preferences, and the next repository's pane, shown again, took
    // the focus behind the settings: what was typed there went to its shell.
    const agent = { useAgent: true, privateKey: '', publicKey: '', command: null, credentialHelper: '' };
    const settings: Record<string, unknown> = {
      experimental_git: { chosen: { kind: 'system' }, candidates: [], inUse: null, inUseVersion: null },
      ssh_read: {
        effective: agent,
        global: agent,
        local: { signsIn: { kind: 'inherit' }, publicKey: null, credentialHelper: null },
        inherited: null,
        remotes: [],
      },
    };
    const { container } = await shell((cmd) => settings[cmd]);
    await switchTo(container, 'beta');
    await waitFor(() => {
      if (!listeners.has('terminal://22/closed')) throw new Error('no shell in beta yet');
    });
    await switchTo(container, 'alpha');
    await waitFor(() => {
      if (!container.textContent?.includes('alpha commit')) throw new Error('not alpha yet');
    });
    await fireEvent.keyDown(window, { key: ',', ctrlKey: true });
    await waitFor(() => {
      if (!container.querySelector('.prefs')?.contains(document.activeElement)) {
        throw new Error('Preferences did not take the keys');
      }
    });

    await fireEvent.keyDown(document.activeElement ?? window, { key: 'Tab', ctrlKey: true });
    await waitFor(() => {
      if (!container.textContent?.includes('beta commit')) throw new Error('not beta yet');
    });
    await new Promise((r) => setTimeout(r, 100));

    expect(container.querySelector('.prefs')?.contains(document.activeElement)).toBe(true);
  });

  it('keeps the shell of a repository opened through a link', async () => {
    // git names a repository by its own path, links resolved, and its pane and shell go by
    // that; the tabs were held against the path they were opened by, so every change to them
    // ended the shell as one whose tab had gone, and on launch there was no pane at all.
    const { container } = await shell((cmd, args) => {
      if (cmd === 'open_repo' && String(args['path']) === A) {
        return {
          path: '/real/alpha',
          gitDir: '/real/alpha/.git',
          gitVersion: '2.43.0',
          head: { kind: 'branch', name: 'alpha-main' },
          state: 'clean',
          commitGraph: true,
        };
      }
      if (cmd === 'terminal_open') return { id: String(args['path']) === '/real/alpha' ? 11 : 22, shell: '/bin/sh' };
      return undefined;
    });
    await waitFor(() => {
      if (!listeners.has('terminal://11/closed')) throw new Error('no shell in alpha yet');
    });
    await switchTo(container, 'beta');
    await waitFor(() => {
      if (!container.textContent?.includes('beta commit')) throw new Error('not beta yet');
    });
    await switchTo(container, 'alpha');
    await waitFor(() => {
      if (!container.querySelector('.status')?.textContent?.includes('alpha-main')) throw new Error('not alpha yet');
    });
    await new Promise((r) => setTimeout(r, 100));

    expect(invoke.mock.calls.filter(([cmd]) => cmd === 'terminal_close')).toEqual([]);
    const alpha = invoke.mock.calls.filter(([cmd, args]) => cmd === 'terminal_open' && args?.['path'] === '/real/alpha');
    expect(alpha, 'started once and kept').toHaveLength(1);
  });

  it('starts no shell for a tab closed while its terminal restarted', async () => {
    // The restart waited for the old shell to end, Ctrl+W closed the tab meanwhile, and the new
    // shell started after it, for a tab that had gone, and ran until the tabs next changed.
    let closing = () => {};
    let closed = false;
    let opened = 0;
    const onlyBeta = { tabs: [{ id: 2, path: B, group: null }], active: 2, groups: [] };
    const { container } = await shell(async (cmd, args) => {
      if (cmd === 'terminal_open') {
        opened += 1;
        return { id: opened === 1 ? 11 : opened === 2 ? 22 : 33, shell: '/bin/sh' };
      }
      if (cmd === 'terminal_close' && args['id'] === 11) {
        await new Promise<void>((resolve) => (closing = resolve));
        return null;
      }
      if (cmd === 'tab_close' || (closed && (cmd === 'session_get' || cmd === 'tab_activate'))) {
        closed = true;
        return onlyBeta;
      }
      return undefined;
    });
    await waitFor(() => {
      if (!listeners.has('terminal://11')) throw new Error('no shell in alpha yet');
    });
    await fireEvent.click(container.querySelector('[aria-label="Start the shell again"]') as HTMLButtonElement);
    await fireEvent.keyDown(window, { key: 'w', ctrlKey: true });
    await waitFor(() => {
      if (!closed) throw new Error('tab not closed yet');
    });
    closing();
    await new Promise((r) => setTimeout(r, 100));

    const alpha = invoke.mock.calls.filter(([cmd, a]) => cmd === 'terminal_open' && a?.['path'] === A);
    expect(alpha, 'only the shell the restart ended').toHaveLength(1);
  });

  it('leaves the keys with a menu opened while the next tab was read', async () => {
    // The tab came up and its terminal took the focus from the menu, still open, and the
    // Enter meant for the menu's row went to the shell.
    let release = () => {};
    const slow = new Promise<void>((resolve) => (release = resolve));
    const { container } = await shell(async (cmd, args) => {
      if (cmd === 'open_repo' && String(args['path']) === B) await slow;
      return undefined;
    });
    await switchTo(container, 'beta');
    const tab = [...container.querySelectorAll<HTMLElement>('nav .tab button.pick')].find((b) =>
      b.textContent?.includes('alpha'),
    ) as HTMLElement;
    await fireEvent.contextMenu(tab);
    await waitFor(() => {
      if (!document.querySelector('.menu button.row')) throw new Error('no menu');
    });
    release();
    await waitFor(() => {
      if (!listeners.has('terminal://22')) throw new Error('no shell in beta yet');
    });
    await new Promise((r) => setTimeout(r, 50));

    expect(document.querySelector('.menu')).not.toBeNull();
    expect(container.querySelector('.term')?.contains(document.activeElement)).toBe(false);
  });

  it('starts a shell on the next showing when the last start failed', async () => {
    // Only a shell's exit marked the pane as needing one, so a start that failed was never
    // tried again until the tab was closed.
    let opened = 0;
    await shell((cmd) => {
      if (cmd !== 'terminal_open') return undefined;
      opened += 1;
      if (opened === 1) throw { code: 'io', message: 'no pseudo-terminal' };
      return { id: 44, shell: '/bin/sh' };
    });
    await waitFor(() => {
      if (opened < 1) throw new Error('not tried yet');
    });
    const toggle = () => fireEvent.keyDown(window, { key: '`', ctrlKey: true });

    await toggle();
    await toggle();

    await waitFor(() => {
      if (!listeners.has('terminal://44/closed')) throw new Error('not started again');
    });
  });

  it('stops showing the last repository the moment its tab is left', async () => {
    // Opening a repository is a read, and on a kernel-sized one it is long enough to stand and
    // look at. The rows used to be dropped only when that read came back, so the tab, the
    // crumb and the branch said one repository while the list, the lanes and "1,482,171
    // commits" were still the one just left. The loading screen asks whether there are rows,
    // so leaving them up is what kept it from appearing.
    const { container } = await shell();
    await waitFor(() => {
      if (!container.textContent?.includes('alpha commit')) throw new Error('not alpha yet');
    });

    // Beta's repository read never comes back, which is the window the fault lived in.
    const answering = invoke.getMockImplementation();
    if (!answering) throw new Error('no stub');
    invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
      if (cmd === 'open_repo' && String(args['path'] ?? '') === B) {
        return new Promise(() => {});
      }
      return answering(cmd, args);
    });

    await switchTo(container, 'beta');
    await waitFor(() => {
      if (container.textContent?.includes('alpha commit')) throw new Error('alpha still up');
    });
    expect(container.querySelectorAll('li.row')).toHaveLength(0);
    expect(container.textContent).toContain('Reading the repository');
  });
});

describe('the new tab', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  /**
   * A new tab is the start page shown over the session, not a tab of its own, and the active
   * tab under it is still the repository it was opened from. Ctrl+W closed that repository.
   */
  it('is what Ctrl+W closes, and the repository under it stays open', async () => {
    const { container } = await shell();
    await fireEvent.keyDown(window, { key: 't', ctrlKey: true });
    await waitFor(() => {
      if (!container.textContent?.includes('Repositories')) throw new Error('no start page yet');
    });

    await fireEvent.keyDown(window, { key: 'w', ctrlKey: true });
    await waitFor(() => {
      if (container.textContent?.includes('Repositories')) throw new Error('still on the start page');
    });
    expect(invoke.mock.calls.some(([cmd]) => cmd === 'tab_close')).toBe(false);
    expect(container.querySelectorAll('nav .tab')).toHaveLength(2);
  });

  it('leaves for the next tab on Ctrl+Tab, as the last tab in the bar', async () => {
    // It switched the repository underneath and went on showing the start page over it.
    const { container } = await shell();
    await fireEvent.keyDown(window, { key: 't', ctrlKey: true });
    await waitFor(() => {
      if (!container.textContent?.includes('Repositories')) throw new Error('no start page yet');
    });

    await fireEvent.keyDown(window, { key: 'Tab', ctrlKey: true });
    await waitFor(() => {
      if (container.textContent?.includes('Repositories')) throw new Error('still on the start page');
    });
    const picked = invoke.mock.calls.filter(([cmd]) => cmd === 'tab_activate').at(-1);
    expect(picked?.[1]).toMatchObject({ id: 1 });
  });
});

// The subscription to the first shell is held, Restart is pressed meanwhile, and the first
// shell's end arrives once the second has started.
describe('restart while the first shell is still being listened to', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });
  afterEach(() => {
    gate.hold = null;
  });

  it('leaves the shell it started running when the old one reports its end', async () => {
    // The old shell's end stopped whichever shell the repository had by then: the new one,
    // under a screen saying the shell had exited.
    let opened = 0;
    let releaseListen: () => void = () => undefined;
    gate.hold = new Promise<void>((r) => (releaseListen = r));
    let releaseClose: () => void = () => undefined;
    const closeHeld = new Promise<void>((r) => (releaseClose = r));
    const { container } = await shell(async (cmd, args) => {
      if (cmd === 'terminal_open') {
        opened += 1;
        return { id: opened === 1 ? 11 : 33, shell: '/bin/sh' };
      }
      if (cmd === 'terminal_close' && args['id'] === 11) {
        await closeHeld;
        return null;
      }
      return undefined;
    });
    const again = await waitFor(() => {
      const found = container.querySelector<HTMLButtonElement>('[aria-label="Start the shell again"]');
      if (!found) throw new Error('no pane yet');
      return found;
    });
    await waitFor(() => {
      if (!invoke.mock.calls.some(([c]) => c === 'terminal_open')) throw new Error('not opened');
    });
    await fireEvent.click(again);
    releaseListen();
    // The first start finishes subscribing while the restart is still closing that shell.
    await waitFor(() => {
      if (!heard.has('terminal://11/closed')) throw new Error('11 not listened yet');
    });
    releaseClose();
    await waitFor(() => {
      if (!listeners.has('terminal://33/closed')) throw new Error('no second shell yet');
    });
    // Its end, sent before it was let go and arriving now.
    heard.get('terminal://11/closed')?.({ payload: null });
    await new Promise((r) => setTimeout(r, 50));

    const closed = invoke.mock.calls
      .filter(([c]) => c === 'terminal_close')
      .map(([, a]) => (a as { id: number }).id);
    expect(closed).toEqual([11]);
    expect(container.querySelector('.term')?.textContent ?? '').not.toContain('the shell exited');
  });

  it('shows nothing the shell it replaced wrote before it was let go', async () => {
    // The first start wired the pane to 11 while the restart was closing it, and what 11 had
    // written, sent once it was let go, landed on the restarted pane's cleared screen.
    let opened = 0;
    let releaseListen: () => void = () => undefined;
    gate.hold = new Promise<void>((r) => (releaseListen = r));
    let releaseClose: () => void = () => undefined;
    const closeHeld = new Promise<void>((r) => (releaseClose = r));
    let closed = false;
    const { container } = await shell(async (cmd, args) => {
      if (cmd === 'terminal_open') {
        opened += 1;
        if (opened > 1) await new Promise((r) => setTimeout(r, 10));
        return { id: opened === 1 ? 11 : 33, shell: '/bin/sh' };
      }
      if (cmd === 'terminal_close' && args['id'] === 11) {
        await closeHeld;
        closed = true;
        setTimeout(() => listeners.get('terminal://11')?.({ payload: 'OLD-SHELL-11$ ' }), 0);
        return null;
      }
      return undefined;
    });
    const again = await waitFor(() => {
      const found = container.querySelector<HTMLButtonElement>('[aria-label="Start the shell again"]');
      if (!found) throw new Error('no pane yet');
      return found;
    });
    await waitFor(() => {
      if (!invoke.mock.calls.some(([c]) => c === 'terminal_open')) throw new Error('not opened');
    });
    await fireEvent.click(again);
    releaseListen();
    await waitFor(() => {
      if (!heard.has('terminal://11/closed')) throw new Error('11 not listened yet');
    });
    await new Promise((r) => setTimeout(r, 10));
    releaseClose();
    await waitFor(() => {
      if (!closed) throw new Error('not closed yet');
    });
    await new Promise((r) => setTimeout(r, 30));
    await waitFor(() => {
      if (!listeners.has('terminal://33')) throw new Error('no second shell yet');
    });
    listeners.get('terminal://33')?.({ payload: 'NEW-SHELL-33$ ' });
    await new Promise((r) => setTimeout(r, 100));

    const text = [...container.querySelectorAll('.term .xterm-rows > div')]
      .map((r) => r.textContent ?? '')
      .join(' ');
    expect(text).toContain('NEW-SHELL-33$');
    expect(text).not.toContain('OLD-SHELL-11$');
  });
});

// The old shell's output already handed to the pane when Restart is pressed: what xterm is
// still working through, and the state its parser was left in.
describe('restart after the old shell has written', () => {
  beforeEach(() => {
    invoke.mockReset();
    localStorage.clear();
  });

  async function restarted(old: string[], settle: number) {
    let opened = 0;
    const view = await shell(async (cmd) => {
      if (cmd === 'terminal_open') {
        opened += 1;
        return { id: opened === 1 ? 11 : 33, shell: '/bin/sh' };
      }
      return undefined;
    });
    const again = await waitFor(() => {
      const found = view.container.querySelector<HTMLButtonElement>('[aria-label="Start the shell again"]');
      if (!found) throw new Error('no pane yet');
      return found;
    });
    await waitFor(() => {
      if (!listeners.has('terminal://11')) throw new Error('11 not listened yet');
    });
    for (const payload of old) listeners.get('terminal://11')?.({ payload });
    await new Promise((r) => setTimeout(r, settle));
    await fireEvent.click(again);
    await waitFor(() => {
      if (!listeners.has('terminal://33')) throw new Error('no second shell yet');
    });
    listeners.get('terminal://33')?.({ payload: 'NEW-SHELL-33$ ' });
    await new Promise((r) => setTimeout(r, 1500));
    return [...view.container.querySelectorAll('.term .xterm-rows > div')]
      .map((r) => r.textContent ?? '')
      .join(' ');
  }

  it('shows none of a flood still being drawn', async () => {
    // xterm's reset() leaves the writes it was handed queued, and they were drawn after it.
    const flood = Array.from({ length: 20000 }, (_, i) => `OLD-SHELL-11 line ${i}\r\n`);
    const text = await restarted(flood, 0);

    expect(text).toContain('NEW-SHELL-33$');
    expect(text).not.toContain('OLD-SHELL-11');
  });

  it('shows the new prompt after the old shell left a title unfinished', async () => {
    // reset() leaves the parser where it was, inside the string, and the new prompt went into
    // it: the pane stayed blank.
    const text = await restarted(['\x1b]0;half a title'], 300);

    expect(text).toContain('NEW-SHELL-33$');
  });

  it('shows the new prompt when Start the shell again is pressed twice', async () => {
    // The second press started the new shell while the first was still closing the old one;
    // the first then wrote its reset over the new shell's prompt, which was not sent again.
    let opened = 0;
    let closed: () => void = () => undefined;
    const closing = new Promise<void>((r) => {
      closed = r;
    });
    const prompted = new Set<number>();
    const { container } = await shell(async (cmd, args) => {
      if (cmd === 'terminal_open') {
        opened += 1;
        return { id: opened === 1 ? 11 : 33, shell: '/bin/sh' };
      }
      if (cmd === 'terminal_close' && args['id'] === 11) {
        await closing;
        return null;
      }
      // As the engine does: what a shell wrote before anyone listened goes out once, when the
      // window first listens.
      if (cmd === 'terminal_listening') {
        const id = Number(args['id']);
        if (!prompted.has(id)) {
          prompted.add(id);
          setTimeout(() => listeners.get(`terminal://${id}`)?.({ payload: `PROMPT-${id}$ ` }), 0);
        }
        return null;
      }
      return undefined;
    });
    const again = await waitFor(() => {
      const found = container.querySelector<HTMLButtonElement>('[aria-label="Start the shell again"]');
      if (!found) throw new Error('no pane yet');
      return found;
    });
    await waitFor(() => {
      if (!prompted.has(11)) throw new Error('11 not listened to yet');
    });

    await fireEvent.click(again);
    await fireEvent.click(again);
    await new Promise((r) => setTimeout(r, 50));
    closed();
    await waitFor(() => {
      if (!prompted.has(33)) throw new Error('33 not listened to yet');
    });
    await new Promise((r) => setTimeout(r, 600));

    const text = [...container.querySelectorAll('.term .xterm-rows > div')].map((r) => r.textContent ?? '').join(' ');
    expect(text).toContain('PROMPT-33$');
  });

  it('sends nothing typed under the exit to the shell that has gone', async () => {
    // Each key went to the closed shell, whose refusal nobody caught.
    const { container } = await shell(async (cmd) =>
      cmd === 'terminal_open' ? { id: 11, shell: '/bin/sh' } : undefined,
    );
    await waitFor(() => {
      if (!listeners.has('terminal://11/closed')) throw new Error('not listening yet');
    });
    listeners.get('terminal://11/closed')?.({ payload: null });
    await new Promise((r) => setTimeout(r, 30));
    invoke.mockClear();

    const keys = container.querySelector('.term textarea') as HTMLTextAreaElement;
    await fireEvent.keyDown(keys, { key: 'x', code: 'KeyX', keyCode: 88 });
    await fireEvent.keyPress(keys, { key: 'x', charCode: 120, keyCode: 120 });
    await new Promise((r) => setTimeout(r, 30));

    expect(invoke.mock.calls.filter(([cmd]) => cmd === 'terminal_write')).toEqual([]);
  });

  it('sends nothing typed to a shell that ended before the listening was answered', async () => {
    // A shell that exits at once, a startup file ending in `exit`, sends its end the moment
    // the window listens, before that is answered: the keys were taken for it after its end.
    const { container } = await shell(async (cmd, args) => {
      if (cmd === 'terminal_open') return { id: 11, shell: '/bin/false' };
      if (cmd === 'terminal_listening' && args['id'] === 11) {
        listeners.get('terminal://11/closed')?.({ payload: null });
        return null;
      }
      return undefined;
    });
    await waitFor(() => {
      if (!invoke.mock.calls.some(([cmd]) => cmd === 'terminal_listening')) throw new Error('not yet');
    });
    await new Promise((r) => setTimeout(r, 30));
    invoke.mockClear();

    const keys = container.querySelector('.term textarea') as HTMLTextAreaElement;
    await fireEvent.keyDown(keys, { key: 'x', code: 'KeyX', keyCode: 88 });
    await fireEvent.keyPress(keys, { key: 'x', charCode: 120, keyCode: 120 });
    await new Promise((r) => setTimeout(r, 30));

    expect(invoke.mock.calls.filter(([cmd]) => cmd === 'terminal_write')).toEqual([]);
  });
});

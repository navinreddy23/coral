// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from 'vitest';

const invoke = vi.hoisted(() => vi.fn());
vi.mock('@tauri-apps/api/core', () => ({ invoke }));
vi.mock('../src/ipc/invoke', () => ({ invoke, isPreview: () => false }));
/** Every subscription and command, in the order they were made. */
const order = vi.hoisted(() => [] as string[]);
vi.mock('@tauri-apps/api/event', () => ({
  listen: async (name: string) => {
    order.push(`listen ${name}`);
    return () => undefined;
  },
}));

import { terminalListen } from '../src/ipc/terminal';
import { TerminalState } from '../src/state/terminal.svelte';
import { ViewsState } from '../src/state/views.svelte';

function sent(command: string): Record<string, unknown>[] {
  return invoke.mock.calls
    .filter((c) => c[0] === command)
    .map((c) => c[1] as Record<string, unknown>);
}

describe('the terminal', () => {
  beforeEach(() => {
    localStorage.clear();
    invoke.mockReset();
    let next = 0;
    invoke.mockImplementation(async (cmd: string) => {
      if (cmd === 'terminal_open') {
        next += 1;
        return { id: next, shell: '/bin/zsh' };
      }
      return undefined;
    });
  });

  it('lets the shell speak only once both its channels are listened to', async () => {
    // Its first prompt, sent before the window listened, went nowhere.
    order.length = 0;
    invoke.mockImplementation(async (cmd: string) => {
      order.push(cmd);
    });

    await terminalListen(7, () => undefined, () => undefined);

    expect(order).toEqual(['listen terminal://7', 'listen terminal://7/closed', 'terminal_listening']);
    expect(sent('terminal_listening')).toEqual([{ id: 7 }]);
  });

  it('listens all the same to a shell closed meanwhile', async () => {
    invoke.mockImplementation(async () => {
      throw { code: 'refused', message: 'that terminal has already closed' };
    });
    await expect(terminalListen(7, () => undefined, () => undefined)).resolves.toBeTypeOf('function');
  });

  it('leaves a shell running when told to stop another that was there before it', async () => {
    // A restarted shell's end arrived once its replacement was running, and stopped that.
    const t = new TerminalState(new ViewsState());
    const first = await t.start('/r', 80, 24);
    await t.stop('/r');
    const second = await t.start('/r', 80, 24);
    invoke.mockClear();

    await t.stop('/r', first?.id);

    expect(sent('terminal_close')).toEqual([]);
    expect(await t.start('/r', 80, 24)).toEqual(second);
  });

  it('starts one shell for two starts at once in the same repository', async () => {
    // Two showings of a pane whose shell had exited, or a showing and the restart button,
    // each started one before the other's answer came back; the first was left running with
    // nothing showing it.
    const terminal = new TerminalState(new ViewsState());
    const [first, second] = await Promise.all([
      terminal.start('/repo', 80, 24),
      terminal.start('/repo', 80, 24),
    ]);
    expect(sent('terminal_open')).toHaveLength(1);
    expect(second).toEqual(first);
  });

  it('asks for whatever the machine would use when nothing is chosen', async () => {
    const views = new ViewsState();
    await new TerminalState(views).start('/repo', 80, 24);
    expect(sent('terminal_open')[0]).toMatchObject({ shell: null, login: null });
  });

  it('sends the chosen shell, trimmed', async () => {
    const views = new ViewsState();
    views.set('terminalShell', '  /usr/bin/fish  ');
    views.set('terminalLogin', true);
    await new TerminalState(views).start('/repo', 80, 24);
    expect(sent('terminal_open')[0]).toMatchObject({ shell: '/usr/bin/fish', login: true });
  });

  it('treats a shell field cleared back to spaces as no choice at all', async () => {
    // Otherwise the engine is asked to run a program with no name.
    const views = new ViewsState();
    views.set('terminalShell', '   ');
    await new TerminalState(views).start('/repo', 80, 24);
    expect(sent('terminal_open')[0]).toMatchObject({ shell: null });
  });

  it('keeps false apart from unset, since false is a choice', async () => {
    const views = new ViewsState();
    views.set('terminalLogin', false);
    await new TerminalState(views).start('/repo', 80, 24);
    expect(sent('terminal_open')[0]).toMatchObject({ login: false });
  });

  it('hands back the shell already running in a repository', async () => {
    // Showing the pane again must not start a second shell, or the first is left holding a
    // pseudo-terminal nothing can reach.
    const term = new TerminalState(new ViewsState());
    const first = await term.start('/repo', 80, 24);
    const second = await term.start('/repo', 80, 24);
    expect(second).toEqual(first);
    expect(sent('terminal_open')).toHaveLength(1);
  });

  it('gives each repository its own shell', async () => {
    const term = new TerminalState(new ViewsState());
    await term.start('/alpha', 80, 24);
    await term.start('/beta', 80, 24);
    expect(sent('terminal_open').map((c) => c.path)).toEqual(['/alpha', '/beta']);
  });

  it('starts the next one with the settings as they are now', async () => {
    // What the restart button in the pane relies on. Hiding the pane leaves the shell running
    // on purpose, so a changed shell only arrives once the running one has been ended.
    const views = new ViewsState();
    const term = new TerminalState(views);
    await term.start('/repo', 80, 24);

    views.set('terminalShell', '/usr/bin/fish');
    await term.start('/repo', 80, 24);
    expect(sent('terminal_open'), 'the running shell is reused, not restarted').toHaveLength(1);

    await term.stop('/repo');
    await term.start('/repo', 80, 24);
    const opens = sent('terminal_open');
    expect(opens).toHaveLength(2);
    expect(opens[1]).toMatchObject({ shell: '/usr/bin/fish' });
  });

  it('closes the shell it ends, and forgets it', async () => {
    const term = new TerminalState(new ViewsState());
    const opened = await term.start('/repo', 80, 24);
    await term.stop('/repo');
    expect(sent('terminal_close')).toEqual([{ id: opened?.id }]);
    // Ending it twice is not an error: the shell may have exited on its own first.
    await term.stop('/repo');
    expect(sent('terminal_close')).toHaveLength(1);
  });

  it('ends the shells of tabs that have closed, and only those', async () => {
    const term = new TerminalState(new ViewsState());
    const alpha = await term.start('/alpha', 80, 24);
    await term.start('/beta', 80, 24);
    await term.keepOnly(new Set(['/beta']));
    expect(sent('terminal_close')).toEqual([{ id: alpha?.id }]);
  });

  // A tab closed while its shell was starting: the shell came up after the tabs were read,
  // and ran on with no pane and no tab to end it.
  describe('with a shell that answers late', () => {
    let answer = () => {};
    beforeEach(() => {
      let next = 0;
      invoke.mockImplementation(async (cmd: string) => {
        if (cmd !== 'terminal_open') return undefined;
        next += 1;
        const id = next;
        await new Promise<void>((resolve) => (answer = resolve));
        return { id, shell: '/bin/zsh' };
      });
    });

    it('ends a shell whose tab closed while it was starting', async () => {
      const term = new TerminalState(new ViewsState());
      const starting = term.start('/beta', 80, 24);
      await term.keepOnly(new Set(['/alpha']));
      answer();

      expect(await starting).toBeNull();
      expect(sent('terminal_close')).toEqual([{ id: 1 }]);
      const again = term.start('/beta', 80, 24);
      answer();
      expect(await again).toEqual({ id: 2, shell: '/bin/zsh' });
    });

    it('keeps a shell whose tab came back while it was starting', async () => {
      const term = new TerminalState(new ViewsState());
      const starting = term.start('/beta', 80, 24);
      await term.keepOnly(new Set(['/alpha']));
      await term.keepOnly(new Set(['/alpha', '/beta']));
      answer();

      expect(await starting).toEqual({ id: 1, shell: '/bin/zsh' });
      expect(sent('terminal_close')).toEqual([]);
    });

    it('starts another for a tab back while the shell it left is being ended', async () => {
      // The start stayed under way while the shell no tab wanted was closed, and the pane that
      // asked then was handed that end: it showed no shell until it was hidden and shown again.
      let closing = () => {};
      const opening = invoke.getMockImplementation();
      invoke.mockImplementation(async (cmd: string, args: unknown) => {
        if (cmd !== 'terminal_close') return opening?.(cmd, args);
        await new Promise<void>((resolve) => (closing = resolve));
        return null;
      });
      const term = new TerminalState(new ViewsState());
      const starting = term.start('/beta', 80, 24);
      await term.keepOnly(new Set(['/alpha']));
      answer();
      await vi.waitFor(() => expect(sent('terminal_close')).toEqual([{ id: 1 }]));

      const again = term.start('/beta', 80, 24);
      await vi.waitFor(() => expect(sent('terminal_open')).toHaveLength(2));
      answer();
      closing();

      expect(await starting).toBeNull();
      expect(await again).toEqual({ id: 2, shell: '/bin/zsh' });
    });

    it('keeps a shell a pane asks for again while it was starting', async () => {
      const term = new TerminalState(new ViewsState());
      void term.start('/beta', 80, 24);
      await term.keepOnly(new Set(['/alpha']));
      const shown = term.start('/beta', 80, 24);
      answer();

      expect(await shown).toEqual({ id: 1, shell: '/bin/zsh' });
      expect(sent('terminal_close')).toEqual([]);
    });
  });

  it('reports a shell that could not be started rather than throwing', async () => {
    invoke.mockImplementation(async () => {
      throw new Error('could not start /usr/bin/fish: No such file or directory');
    });
    const term = new TerminalState(new ViewsState());
    expect(await term.start('/repo', 80, 24)).toBeNull();
    expect(term.error).toContain('No such file or directory');
  });
});

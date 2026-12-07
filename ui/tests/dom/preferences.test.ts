// @vitest-environment happy-dom
import { cleanup, render, waitFor } from '@testing-library/svelte';
import { fireEvent } from '@testing-library/dom';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('../../src/ipc/invoke', () => ({ invoke: vi.fn(), isPreview: () => false }));
vi.mock('@tauri-apps/api/event', () => ({ listen: async () => () => undefined }));
vi.mock('@tauri-apps/plugin-dialog', () => ({ open: vi.fn() }));
vi.mock('@tauri-apps/plugin-opener', () => ({ openUrl: vi.fn() }));

import Preferences from '../../src/app/Preferences.svelte';
import { ExperimentalState } from '../../src/state/experimental.svelte';
import { ProfilesState } from '../../src/state/profiles.svelte';
import { SigningState } from '../../src/state/signing.svelte';
import { SshState } from '../../src/state/ssh.svelte';
import { RepoConfigState } from '../../src/state/repoconfig.svelte';
import { ToolsState } from '../../src/state/tools.svelte';
import { ThemeState } from '../../src/state/theme.svelte';
import { ViewsState } from '../../src/state/views.svelte';
import { UpdateState } from '../../src/state/update.svelte';
import { AutoFetchState } from '../../src/state/autofetch.svelte';

afterEach(cleanup);

function prefs(over: Record<string, unknown> = {}) {
  const onClose = vi.fn();
  return {
    onClose,
    ...render(Preferences, {
      props: {
        updates: new UpdateState(),
        autoFetch: new AutoFetchState(),
        signing: new SigningState(),
        ssh: new SshState(),
    repoConfig: new RepoConfigState(),
    tools: new ToolsState(),
        experimental: new ExperimentalState(),
        profiles: new ProfilesState(),
        theme: new ThemeState(),
        views: new ViewsState(),
        identity: null,
        pane: null,
        repository: '/home/dev/coral',
        hasRepository: true,
        onClose,
        onCopied: vi.fn(),
        onPickGit: vi.fn(),
        onSwitchProfile: vi.fn(),
        onDeleteProfile: vi.fn(),
        onApplyProfileHere: vi.fn(),
        ...over,
      },
    }),
  };
}

describe('renaming a profile', () => {
  it('leaves Preferences open, and the name as it was, when Escape leaves the field', async () => {
    const profiles = new ProfilesState();
    profiles.all = [{ ...profiles.all[0], id: 'p1', name: 'Personal' } as (typeof profiles.all)[number]];
    const rename = vi.spyOn(profiles, 'rename').mockResolvedValue();
    const { container, onClose } = prefs({ profiles, pane: 'profiles' });
    const start = [...container.querySelectorAll('button.link')].find((b) => b.textContent?.trim() === 'Rename');
    await fireEvent.click(start as HTMLButtonElement);
    const field = container.querySelector('input.rename') as HTMLInputElement;
    field.value = 'Work';

    expect(await fireEvent.keyDown(field, { key: 'Escape' })).toBe(false);
    // WebKit blurs a focused field as it is taken away.
    await fireEvent.blur(field);

    expect(onClose).not.toHaveBeenCalled();
    expect(rename).not.toHaveBeenCalled();
    expect(container.querySelector('input.rename')).toBeNull();
  });
});

describe('the way out of preferences', () => {
  /**
   * This panel covers the whole window, so leaving it is the one thing somebody who opened it
   * by mistake needs, and the only way out used to be a text link at the top of the side nav —
   * the same size and shape as the pane buttons under it, in the corner nobody looks in.
   */
  it('offers it in the header, where every other panel that covers the window puts one', () => {
    const { container } = prefs();
    const shut = container.querySelector('header button.shut');
    expect(shut, 'a close control in the header').not.toBeNull();
    expect(shut?.textContent?.trim(), 'the word as well as the glyph').toContain('Close');
    expect(shut?.querySelector('svg'), 'and the glyph as well as the word').not.toBeNull();
  });

  it('says which key does the same thing', () => {
    const title = prefs().container.querySelector('header button.shut')?.getAttribute('title');
    expect(title).toContain('Esc');
  });

  it('closes when it is pressed, and when Escape is', async () => {
    const { container, onClose } = prefs();
    await fireEvent.click(container.querySelector('header button.shut') as HTMLButtonElement);
    expect(onClose).toHaveBeenCalledTimes(1);

    await fireEvent.keyDown(window, { key: 'Escape' });
    expect(onClose).toHaveBeenCalledTimes(2);
  });

  it('leaves the pane list as a list of panes, with nothing in it that leaves', () => {
    // The link used to sit above them and read as one more thing to open.
    const { container } = prefs();
    const panes = [...container.querySelectorAll('nav button')].map((b) => b.textContent?.trim());
    expect(panes.length).toBeGreaterThan(3);
    expect(panes.some((p) => p?.includes('Close'))).toBe(false);
  });

  it('names the repository beside the title, for the panes that are about one', () => {
    // Two panes here describe one repository, and with two open an ssh key on screen says
    // nothing about whose it is.
    const { container } = prefs();
    expect(container.querySelector('header .repo')?.textContent).toBe('coral');
  });

  it('paints the header, because it carries text', () => {
    // A surface with no background of its own drops to grayscale antialiasing under WebKit.
    const rule = [...document.styleSheets]
      .flatMap((sheet) => [...(sheet.cssRules ?? [])])
      .map((r) => r.cssText)
      .find((text) => /header[^{]*\{/u.test(text) && /background:/u.test(text));
    expect(rule).toBeDefined();
  });
});

describe('the Repository pane', () => {
  it('shows whether recorded resolutions are reused and changes it through the state', async () => {
    const repoConfig = new RepoConfigState();
    repoConfig.config = {
      rerere: false,
      caches: { untrackedCache: false, fsmonitor: false, fsmonitorSupported: false },
      sparse: { enabled: false, cone: true, folders: [] },
      tracker: null,
      autoFetch: null,
      signsOff: false,
    };
    const set = vi.spyOn(repoConfig, 'setRerere').mockResolvedValue();
    const { container } = prefs({ repoConfig, pane: 'repository' });

    expect(container.querySelector('.page h2')?.textContent).toBe('Repository');
    const box = [...container.querySelectorAll('label')].find((l) =>
      l.textContent?.includes('Reuse recorded resolutions'),
    )?.querySelector('input') as HTMLInputElement;
    expect(box.checked).toBe(false);
    await fireEvent.click(box);
    expect(set).toHaveBeenCalledWith(true);
  });

  it('is not offered without a repository', () => {
    const { container } = prefs({ hasRepository: false });
    const panes = [...container.querySelectorAll('nav .pane')].map((b) => b.textContent?.trim());
    expect(panes).not.toContain('Repository');
  });

  it('switches the untracked cache, and explains a monitor this git does not have', async () => {
    const repoConfig = new RepoConfigState();
    repoConfig.config = {
      rerere: false,
      caches: { untrackedCache: false, fsmonitor: false, fsmonitorSupported: false },
      sparse: { enabled: false, cone: true, folders: [] },
      tracker: null,
      autoFetch: null,
      signsOff: false,
    };
    const untracked = vi.spyOn(repoConfig, 'setUntrackedCache').mockResolvedValue();
    const { container } = prefs({ repoConfig, pane: 'repository' });
    const box = (text: string) =>
      [...container.querySelectorAll('label')].find((l) => l.textContent?.includes(text))
        ?.querySelector('input') as HTMLInputElement;

    await fireEvent.click(box('Remember which folders hold nothing new'));
    expect(untracked).toHaveBeenCalledWith(true);
    expect(box('Watch the working tree for changes').disabled).toBe(true);
    expect(container.textContent).toContain('built without its filesystem monitor');
  });

  it('lists the folders a sparse tree holds and puts everything back on request', async () => {
    const repoConfig = new RepoConfigState();
    repoConfig.config = {
      rerere: false,
      caches: { untrackedCache: false, fsmonitor: false, fsmonitorSupported: false },
      sparse: { enabled: true, cone: true, folders: ['drivers/gpu', 'kernel'] },
      tracker: null,
      autoFetch: null,
      signsOff: false,
    };
    const off = vi.spyOn(repoConfig, 'disableSparse').mockResolvedValue();
    const { container } = prefs({ repoConfig, pane: 'repository' });
    expect(container.textContent).toContain('2 folders and the files at the top');
    expect([...container.querySelectorAll('.folders code')].map((c) => c.textContent)).toEqual([
      'drivers/gpu',
      'kernel',
    ]);
    const all = [...container.querySelectorAll('.row button')].find(
      (b) => b.textContent?.trim() === 'Check out everything',
    ) as HTMLButtonElement;
    await fireEvent.click(all);
    expect(off).toHaveBeenCalledOnce();
  });
});

describe('the Tools pane', () => {
  it('stores the editor command and names the tools git has set', async () => {
    const tools = new ToolsState();
    tools.view = { settings: { editor: '', actions: [] }, external: { diff: 'meld', merge: null } };
    const set = vi.spyOn(tools, 'setEditor').mockResolvedValue();
    const { container } = prefs({ tools, pane: 'tools' });
    const field = container.querySelector('#editor') as HTMLInputElement;
    await fireEvent.change(field, { target: { value: 'code --goto {path}:{line}' } });
    expect(set).toHaveBeenCalledWith('code --goto {path}:{line}');
    expect(container.querySelector('dl')?.textContent).toContain('meld');
    expect(container.querySelector('dl')?.textContent).toContain('none set in this repository');
  });

  it('adds an action once it has a name and a command, and removes one', async () => {
    const tools = new ToolsState();
    tools.view = {
      settings: {
        editor: '',
        actions: [{ id: 'action-1', name: 'Show stat', command: 'git show --stat {commit}', on: 'commit' }],
      },
      external: { diff: null, merge: null },
    };
    const set = vi.spyOn(tools, 'setActions').mockResolvedValue();
    const { container } = prefs({ tools, pane: 'tools' });

    await fireEvent.click([...container.querySelectorAll('button')].find((b) => b.textContent?.trim() === 'Add an action') as HTMLButtonElement);
    const draft = container.querySelector('.draft') as HTMLElement;
    await fireEvent.input(draft.querySelector('.label') as HTMLInputElement, { target: { value: 'Lines' } });
    await fireEvent.input(draft.querySelector('.command') as HTMLInputElement, { target: { value: 'wc -l {path}' } });
    // The select is left at its default: happy-dom does not drive a bound select, and the real
    // window is where choosing another target is checked.
    await fireEvent.click(draft.querySelector('.save') as HTMLButtonElement);
    expect(set).toHaveBeenLastCalledWith([
      { id: 'action-1', name: 'Show stat', command: 'git show --stat {commit}', on: 'commit' },
      { id: 'action-2', name: 'Lines', command: 'wc -l {path}', on: 'commit' },
    ]);

    await fireEvent.click(container.querySelector('.actions .remove') as HTMLButtonElement);
    expect(set).toHaveBeenLastCalledWith([]);
  });
});

describe('drafting with Claude, in Experimental', () => {
  it('is off until turned on, keeps a key without showing it, and names the model', async () => {
    const { AssistState } = await import('../../src/state/assist.svelte');
    const assist = new AssistState();
    assist.view = { enabled: false, model: '', hasKey: false, defaultModel: 'claude-opus-5-5' };
    const set = vi.spyOn(assist, 'set').mockImplementation(async (enabled: boolean) => {
      assist.view = { enabled, model: '', hasKey: false, defaultModel: 'claude-opus-5-5' };
    });
    const keep = vi.spyOn(assist, 'setKey').mockResolvedValue();
    const { container } = prefs({ assist, pane: 'experimental' });
    expect(container.querySelector('#assist-key')).toBeNull();
    expect(container.textContent).toContain('Nothing is sent until you press it');

    const box = [...container.querySelectorAll('label')].find((l) =>
      l.textContent?.includes('Offer a Draft button'),
    )?.querySelector('input') as HTMLInputElement;
    await fireEvent.click(box);
    expect(set).toHaveBeenCalledWith(true, '');

    const key = await waitFor(() => {
      const k = container.querySelector('#assist-key') as HTMLInputElement | null;
      if (!k) throw new Error('no key field yet');
      return k;
    });
    expect(key.type).toBe('password');
    await fireEvent.change(key, { target: { value: 'sk-ant-test-not-real' } });
    expect(keep).toHaveBeenCalledWith('sk-ant-test-not-real');
    // Cleared once handed over, so the key does not sit in the page.
    expect(key.value).toBe('');
    expect((container.querySelector('#assist-model') as HTMLInputElement).placeholder).toBe(
      'claude-opus-5-5',
    );
  });
});

describe('spelling in the commit message', () => {
  beforeEach(() => localStorage.clear());

  it('chooses the English it is checked in under General, or none, and keeps it', async () => {
    const views = new ViewsState();
    const { container } = prefs({ views, pane: 'general' });
    const fieldset = [...container.querySelectorAll('.page fieldset')].find(
      (f) => f.querySelector('legend')?.textContent === 'Commit messages',
    );
    const select = fieldset?.querySelector('select') as HTMLSelectElement;
    expect(select.value).toBe('en-US');
    expect([...select.options].map((o) => o.textContent)).toEqual([
      'English (US)',
      'English (UK)',
      'Off',
    ]);

    await fireEvent.change(select, { target: { value: 'en-GB' } });
    expect(views.current.spelling).toBe('en-GB');
    await fireEvent.change(select, { target: { value: 'off' } });
    expect(views.current.spelling).toBe('off');
    expect(new ViewsState().current.spelling, 'and it is there next launch').toBe('off');

    // Nothing else is taken, however the select comes to say it.
    await fireEvent.change(select, { target: { value: 'fr-FR' } });
    expect(views.current.spelling).toBe('off');
  });
});

describe('fetching on a timer', () => {
  beforeEach(() => localStorage.clear());

  it('chooses the window’s interval under General and keeps it', async () => {
    const autoFetch = new AutoFetchState();
    const { container } = prefs({ autoFetch, pane: 'general' });
    expect(container.querySelector('.page h2')?.textContent).toBe('General');
    const select = container.querySelector('.page select') as HTMLSelectElement;
    expect(select.value).toBe('10');
    expect([...select.options].map((o) => o.textContent)).toEqual([
      'Never',
      'Every 5 minutes',
      'Every 10 minutes',
      'Every 30 minutes',
    ]);
    await fireEvent.change(select, { target: { value: '30' } });
    expect(autoFetch.minutes).toBe(30);
    expect(localStorage.getItem('coral.autoFetch')).toBe('30');
  });

  it('lets one repository ask for its own, and hand it back', async () => {
    const repoConfig = new RepoConfigState();
    repoConfig.config = {
      rerere: false,
      caches: { untrackedCache: false, fsmonitor: false, fsmonitorSupported: false },
      sparse: { enabled: false, cone: true, folders: [] },
      tracker: null,
      autoFetch: { kind: 'every', minutes: 1 },
      signsOff: false,
    };
    const set = vi.spyOn(repoConfig, 'setAutoFetch').mockResolvedValue();
    const { container } = prefs({ repoConfig, pane: 'repository' });
    const select = container.querySelector('#auto-fetch') as HTMLSelectElement;
    expect(select.value).toBe('1');
    expect(select.options[0]?.textContent).toBe('As under General: every 10 minutes');

    await fireEvent.change(select, { target: { value: 'off' } });
    expect(set).toHaveBeenLastCalledWith({ kind: 'off' });
    await fireEvent.change(select, { target: { value: 'window' } });
    expect(set).toHaveBeenLastCalledWith(null);
    await fireEvent.change(select, { target: { value: '60' } });
    expect(set).toHaveBeenLastCalledWith({ kind: 'every', minutes: 60 });
  });
});

// @vitest-environment happy-dom
import { cleanup, render } from '@testing-library/svelte';
import { fireEvent } from '@testing-library/dom';
import { afterEach, describe, expect, it } from 'vitest';
import { tick } from 'svelte';

/**
 * The key a submodule is reached with.
 *
 * A submodule is a separate repository and git clones it in its own configuration, so it reads
 * none of the superproject's. The panel is where that is stated and where the choice is made.
 */
import Submodule from '../../src/app/Submodule.svelte';
import type { SshKey, Submodule as Sub, SubmoduleSsh } from '../../src/ipc/types';

afterEach(cleanup);

const SUB: Sub = {
  name: 'external/dev-scripts',
  path: 'external/dev-scripts',
  url: 'git@example.com:team/dev-scripts.git',
  pinned: '3e88757dd4883b678cf708eaf79c02fc358cf18b',
  initialised: true,
};

const KEYS: SshKey[] = [
  {
    path: '/home/someone/.ssh/id_ed25519',
    publicPath: '/home/someone/.ssh/id_ed25519.pub',
    comment: 'someone@workstation',
    kind: 'ssh-ed25519',
    tooOpen: false,
  },
  {
    path: '/home/someone/.ssh/id_work',
    publicPath: '/home/someone/.ssh/id_work.pub',
    comment: 'someone@company',
    kind: 'ssh-ed25519',
    tooOpen: false,
  },
];

function panel(ssh: SubmoduleSsh | null, focusKey = false) {
  const chosen: (string | null)[] = [];
  const view = render(Submodule, {
    props: {
      submodule: SUB,
      revision: null,
      ssh,
      sshKeys: KEYS,
      everyRepository: 'What every repository uses: id_app',
      focusKey,
      busy: false,
      error: null,
      onClose: () => {},
      onSetUrl: () => {},
      onSetSshKey: (key: string | null) => chosen.push(key),
      onOpen: () => {},
      onUpdate: () => {},
      onRemove: () => {},
    },
  });
  const picker = view.container.querySelector('.sshkey select') as HTMLSelectElement;
  return { view, picker, chosen };
}

describe('which ssh key a submodule is reached with', () => {
  it('starts on what the repository uses, and names it', () => {
    const { picker } = panel({ key: null, inherited: { kind: 'key', path: '/home/someone/.ssh/id_work' } });

    expect(picker.value).toBe('');
    expect(picker.options[0]?.textContent).toContain('id_work');
    expect(picker.options[0]?.textContent).toContain("This repository's key");
  });

  it('says the app level decides when the repository sets nothing', () => {
    // A submodule handed nothing is reached as its own git reads the app level: a key pinned
    // for every repository, which "whatever the agent offers" was not.
    const { picker } = panel({ key: null, inherited: { kind: 'appLevel' } });

    expect(picker.options[0]?.textContent).toBe('What every repository uses: id_app');
  });

  it('says the agent when that is what the repository chose for itself', () => {
    const { picker } = panel({ key: null, inherited: { kind: 'command', command: 'ssh' } });

    expect(picker.options[0]?.textContent).toBe('This repository’s choice · the ssh agent');
  });

  it('shows the key this submodule was given, not the one it would inherit', () => {
    const { picker } = panel({
      key: '/home/someone/.ssh/id_ed25519',
      inherited: { kind: 'key', path: '/home/someone/.ssh/id_work' },
    });

    expect(picker.value).toBe('/home/someone/.ssh/id_ed25519');
  });

  it('sends the chosen key, and null to put it back on the repository’s', async () => {
    const { picker, chosen } = panel({ key: null, inherited: { kind: 'key', path: '/home/someone/.ssh/id_work' } });

    picker.value = '/home/someone/.ssh/id_ed25519';
    await fireEvent.change(picker);
    expect(chosen).toEqual(['/home/someone/.ssh/id_ed25519']);

    picker.value = '';
    await fireEvent.change(picker);
    expect(chosen).toEqual(['/home/someone/.ssh/id_ed25519', null]);
  });

  it('cannot be changed before the answer arrives', () => {
    // Null is "not read yet", and a picker sitting on the first option would be offering to
    // clear a pin nobody has seen.
    const { picker } = panel(null);

    expect(picker.disabled).toBe(true);
  });

  it('lands on the picker when that is what the menu was asked for', async () => {
    // Two menu entries that opened the same panel at the same place would be one entry with
    // two names; "Choose an ssh key…" puts the user on the key.
    const { view, picker } = panel({ key: null, inherited: { kind: 'appLevel' } }, true);
    await tick();

    expect(view.container.ownerDocument.activeElement).toBe(picker);
  });

  it('leaves the focus alone when the panel was opened to edit the submodule', async () => {
    const { view, picker } = panel({ key: null, inherited: { kind: 'appLevel' } });
    await tick();

    expect(view.container.ownerDocument.activeElement).not.toBe(picker);
  });

  it('says the price of pinning, as both other screens that offer the choice do', () => {
    const { view } = panel({ key: null, inherited: { kind: 'appLevel' } });
    const note = view.container.querySelector('.note')?.textContent ?? '';

    expect(note).toContain('~/.ssh/config');
    expect(note).toContain('passphrase');
  });
});

describe('a submodule with no working copy', () => {
  it('is called not initialised, and offers to initialise it', async () => {
    const updates: boolean[] = [];
    const view = render(Submodule, {
      props: {
        submodule: { ...SUB, initialised: false },
        revision: null,
        ssh: null,
        sshKeys: KEYS,
        everyRepository: 'What every repository uses: id_app',
        focusKey: false,
        busy: false,
        error: null,
        onClose: () => {},
        onSetUrl: () => {},
        onSetSshKey: () => {},
        onOpen: () => {},
        onUpdate: (remote: boolean) => updates.push(remote),
        onRemove: () => {},
      },
    });
    expect(view.container.textContent).toContain('not initialised');
    const initialise = [...view.container.querySelectorAll('button')].find(
      (b) => b.textContent?.trim() === 'Initialise this submodule',
    );
    expect(initialise, 'named for what it does').toBeDefined();
    await fireEvent.click(initialise as HTMLElement);
    expect(updates).toEqual([false]);
  });
});

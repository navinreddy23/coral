// @vitest-environment happy-dom
import { render, waitFor } from '@testing-library/svelte';
import { fireEvent } from '@testing-library/dom';
import { beforeEach, describe, expect, it, vi } from 'vitest';

const invoke = vi.hoisted(() => vi.fn());
vi.mock('@tauri-apps/api/core', () => ({ invoke }));
vi.mock('../../src/ipc/invoke', () => ({ invoke, isPreview: () => false }));
// The window subscribes to terminal output and to repository changes. Neither channel
// exists without the Tauri shell, and the real `listen` throws rather than returning.
vi.mock('@tauri-apps/api/event', () => ({ listen: async () => () => undefined }));
vi.mock('@tauri-apps/plugin-dialog', () => ({ open: vi.fn() }));
vi.mock('@tauri-apps/plugin-opener', () => ({ openUrl: vi.fn() }));

import CommitSigning from '../../src/app/CommitSigning.svelte';
import { repoForm, SigningState } from '../../src/state/signing.svelte';
import type { SigningKey, SigningScopes } from '../../src/ipc/types';
import { open } from '@tauri-apps/plugin-dialog';

const WORK = '0633C12121B1A10FADE103E39E9BC1B3B7C4AA29';
const PERSONAL = 'AAAA111122223333444455556666777788889999';
const OLD = 'BBBB111122223333444455556666777788889999';
/** Every format on git's default program, at both levels. */
const DEFAULTS = {
  effectivePrograms: { openpgp: '', x509: '', ssh: '' },
  globalPrograms: { openpgp: '', x509: '', ssh: '' },
};

const KEYS: SigningKey[] = [
  { id: WORK, label: 'Ada Lovelace <ada@work.example>', expires: 4_000_000_000n, expired: false },
  { id: PERSONAL, label: 'Ada Lovelace <ada@home.example>', expires: null, expired: false },
  { id: OLD, label: 'Old Laptop <old@home.example>', expires: 1_600_000_000n, expired: true },
];

/** The app level sets a personal key and no signing; nothing overridden yet. */
function scopes(over: Partial<SigningScopes> = {}): SigningScopes {
  return {
    effective: {
      format: 'openpgp',
      program: '',
      key: PERSONAL,
      signCommits: false,
      signTags: false,
    },
    global: {
      format: 'openpgp',
      program: '',
      key: PERSONAL,
      signCommits: false,
      signTags: false,
    },
    local: { format: null, program: null, key: null, signCommits: null, signTags: null },
    ...DEFAULTS,
    ...over,
  };
}

function pane(over: Partial<SigningScopes> = {}, keys = KEYS) {
  const signing = new SigningState();
  signing.scopes = scopes(over);
  signing.keys = keys;
  return { signing, ...render(CommitSigning, { props: { signing } }) };
}

function field<T extends HTMLElement>(container: HTMLElement, selector: string): T {
  const found = container.querySelector<T>(selector);
  expect(found, selector).not.toBeNull();
  return found as T;
}

describe('the commit signing pane', () => {
  beforeEach(() => {
    invoke.mockReset();
    // Answered per command, not with one shape for all of them: `signing_keys` returns a list,
    // and handing the scopes object back for it made the pane throw while rendering.
    invoke.mockImplementation(async (command: string) =>
      command === 'signing_keys' ? KEYS : scopes(),
    );
  });

  it('forgets a confirmation when another repository is opened', async () => {
    const signing = new SigningState();
    await signing.load('/work/one');
    await signing.saveRepo(scopes().local, 'openpgp');
    expect(signing.done).not.toBeNull();
    await signing.load('/work/one');
    expect(signing.done, 'the same repository read again').not.toBeNull();
    await signing.load('/work/two');
    expect(signing.done, 'another repository').toBeNull();
  });

  it('does not show a save of another repository once that one is left', async () => {
    const signing = new SigningState();
    await signing.load('/work/one');
    let finish: (v: unknown) => void = () => undefined;
    invoke.mockImplementationOnce(() => new Promise((resolve) => (finish = resolve)));
    const saving = signing.saveRepo({ ...scopes().local, key: WORK }, 'openpgp');
    await signing.load('/work/two');
    finish(scopes({ local: { ...scopes().local, key: WORK } }));
    await saving;
    expect(signing.scopes?.local.key).toBeNull();
    expect(signing.done).toBeNull();
    expect(signing.busy).toBe(false);
  });

  it('starts on this repository, because a key belongs to one', async () => {
    const { container } = pane();
    const on = [...container.querySelectorAll('.level button')].find((b) =>
      b.className.includes('on'),
    );
    expect(on?.textContent?.trim()).toBe('This repository');
  });

  it('lists the keys of the format picked, before it is saved', async () => {
    const { container } = pane();
    const format = field<HTMLSelectElement>(container, '#fmt');
    format.value = 'ssh';
    await fireEvent.change(format);
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith('signing_keys', { format: 'ssh', program: '' }),
    );
  });

  it('says when everything is inherited', async () => {
    const { container } = pane();
    expect(container.querySelector('.note')?.textContent).toContain('Inheriting everything');
  });

  it('says when the repository overrides, and offers to stop', async () => {
    const { signing, container } = pane({
      local: { format: null, program: null, key: WORK, signCommits: true, signTags: null },
      effective: {
        format: 'openpgp',
        program: '',
        key: WORK,
        signCommits: true,
        signTags: false,
      },
    });
    expect(container.querySelector('.note')?.textContent).toContain('Overriding');
    expect(signing.inheriting).toBe(false);

    await fireEvent.click(field<HTMLButtonElement>(container, '.note button'));
    await waitFor(() => {
      const call = invoke.mock.calls.find(([cmd]) => cmd === 'signing_set_repo');
      if (!call) throw new Error('nothing cleared');
      // Every field null: back to inheriting, not pinned to what it happened to inherit.
      expect(call[1]).toEqual({
        path: '',
        overrides: {
          format: null,
          program: null,
          key: null,
          signCommits: null,
          signTags: null,
        },
        // Asked for outright: every override goes, whatever was read.
        read: null,
        shown: 'openpgp',
      });
    });
  });

  it('shows the repository form seeded from what it would inherit', async () => {
    // So turning one thing on does not silently blank everything else.
    const { container } = pane();
    await waitFor(() => {
      expect(field<HTMLSelectElement>(container, '#key').value).toBe(PERSONAL);
    });
  });

  it('fills the repository form with what applies here, and sends only what was changed', async () => {
    // Signed through an include in the user's own file, which the app level, read where no
    // repository is, cannot see. Sent whole, the save wrote the app level's key over it and
    // turned commit signing off, where only the tags box was touched.
    const { container } = pane({
      effective: { format: 'openpgp', program: '', key: WORK, signCommits: true, signTags: false },
    });
    await waitFor(() => {
      expect(field<HTMLSelectElement>(container, '#key').value).toBe(WORK);
    });
    const boxes = [...container.querySelectorAll<HTMLInputElement>('input[type="checkbox"]')];
    expect(boxes[0]?.checked).toBe(true);

    await fireEvent.click(boxes[1] as HTMLInputElement);
    await fireEvent.click(
      [...container.querySelectorAll('footer button')].at(-1) as HTMLButtonElement,
    );

    await waitFor(() => {
      const call = invoke.mock.calls.find(([cmd]) => cmd === 'signing_set_repo');
      if (!call) throw new Error('not saved');
      const sent = call[1] as { overrides: unknown; read: unknown };
      expect(sent.overrides).toEqual({
        format: null,
        program: null,
        key: null,
        signCommits: null,
        signTags: true,
      });
      expect(sent.read).toEqual({
        format: null,
        program: null,
        key: null,
        signCommits: null,
        signTags: null,
      });
    });
  });

  it('says which format the form showed, which a program it does not name is for', async () => {
    // The format is inherited and so not sent; the app took the one in force at Save, and a
    // terminal that had set another since had the program filed under that format's name.
    const { container } = pane({
      effective: { format: 'ssh', program: '/opt/fido/ssh-keygen', key: WORK, signCommits: true, signTags: false },
    });
    await waitFor(() => {
      expect(field<HTMLSelectElement>(container, '#fmt').value).toBe('ssh');
    });
    const boxes = [...container.querySelectorAll<HTMLInputElement>('input[type="checkbox"]')];
    await fireEvent.click(boxes[1] as HTMLInputElement);
    await fireEvent.click(
      [...container.querySelectorAll('footer button')].at(-1) as HTMLButtonElement,
    );

    await waitFor(() => {
      const call = invoke.mock.calls.find(([cmd]) => cmd === 'signing_set_repo');
      if (!call) throw new Error('not saved');
      const sent = call[1] as { overrides: { format: unknown }; shown: unknown };
      expect(sent.overrides.format).toBeNull();
      expect(sent.shown).toBe('ssh');
    });
  });

  it('switching to the app level shows the app values', async () => {
    const { container } = pane({
      local: { format: null, program: null, key: WORK, signCommits: null, signTags: null },
      effective: {
        format: 'openpgp',
        program: '',
        key: WORK,
        signCommits: false,
        signTags: false,
      },
    });
    await waitFor(() => {
      expect(field<HTMLSelectElement>(container, '#key').value).toBe(WORK);
    });

    const app = [...container.querySelectorAll('.level button')].find((b) =>
      b.textContent?.includes('All repositories'),
    );
    await fireEvent.click(app as HTMLButtonElement);
    await waitFor(() => {
      expect(field<HTMLSelectElement>(container, '#key').value).toBe(PERSONAL);
    });
  });

  it('saves the repository form as overrides, with an empty program cleared', async () => {
    // Seeded through the scopes rather than by driving the select: happy-dom resets a
    // `<select>` when the change event fires, so the form is set up the way the engine would
    // hand it over and the mapping on the way out is what is checked.
    const { container } = pane({
      local: { format: null, program: null, key: WORK, signCommits: true, signTags: null },
      effective: {
        format: 'openpgp',
        program: '',
        key: WORK,
        signCommits: true,
        signTags: false,
      },
    });
    await waitFor(() => field<HTMLSelectElement>(container, '#key'));
    await fireEvent.click(
      [...container.querySelectorAll('footer button')].at(-1) as HTMLButtonElement,
    );

    await waitFor(() => {
      const call = invoke.mock.calls.find(([cmd]) => cmd === 'signing_set_repo');
      if (!call) throw new Error('not saved');
      const overrides = (call[1] as { overrides: Record<string, unknown> }).overrides;
      expect(overrides['key']).toBe(WORK);
      expect(overrides['signCommits']).toBe(true);
      // An empty program means "git's default", which is an absence, not an empty string git
      // would try to run.
      expect(overrides['program']).toBeNull();
    });
  });

  it('turns a typed program into an override rather than clearing it', async () => {
    const { container } = pane();
    const program = field<HTMLInputElement>(container, '#prog');
    await fireEvent.input(program, { target: { value: '/usr/local/bin/gpg2' } });
    await fireEvent.click(
      [...container.querySelectorAll('footer button')].at(-1) as HTMLButtonElement,
    );
    await waitFor(() => {
      const call = invoke.mock.calls.find(([cmd]) => cmd === 'signing_set_repo');
      if (!call) throw new Error('not saved');
      const overrides = (call[1] as { overrides: Record<string, unknown> }).overrides;
      expect(overrides['program']).toBe('/usr/local/bin/gpg2');
    });
  });

  it('still lists a key the program cannot see, rather than losing it', async () => {
    // Otherwise a key configured on another machine looks like it was forgotten.
    const { container } = pane(
      {
        effective: {
          format: 'openpgp',
          program: '',
          key: 'DEADBEEF00000000000000000000000000000000',
          signCommits: false,
          signTags: false,
        },
        local: {
          format: null,
          program: null,
          key: 'DEADBEEF00000000000000000000000000000000',
          signCommits: null,
          signTags: null,
        },
      },
      KEYS,
    );
    await waitFor(() => {
      const options = [...container.querySelectorAll('#key option')].map((o) => o.textContent);
      expect(options.some((o) => o?.includes('not in the keyring'))).toBe(true);
    });
  });

  it('warns about an expired key and offers a way to read about it', async () => {
    const { container } = pane({
      effective: { format: 'openpgp', program: '', key: OLD, signCommits: false, signTags: false },
      local: { format: null, program: null, key: OLD, signCommits: null, signTags: null },
    });
    await waitFor(() => {
      const warn = container.querySelector('.hint.warn');
      if (!warn) throw new Error('no warning');
      expect(warn.textContent).toContain('expired');
      expect(warn.querySelector('button')?.textContent).toContain('renew');
    });
  });

  it('sets a key generated for every repository on the app level as it is, not this one', async () => {
    // Started from what this repository does, it copied this repository's own overrides into
    // the settings every other repository inherits.
    const here = { format: 'openpgp' as const, program: '', key: WORK, signCommits: true, signTags: false };
    invoke.mockImplementation(async (command: string) => {
      if (command === 'signing_keys') return KEYS;
      if (command === 'signing_generate') return { id: OLD, label: 'New', expires: null, expired: false };
      return scopes({ effective: here, local: { format: null, program: null, key: WORK, signCommits: true, signTags: null } });
    });
    const { container, signing } = pane({
      effective: here,
      local: { format: null, program: null, key: WORK, signCommits: true, signTags: null },
    });
    signing.level = 'app';
    await waitFor(() => field(container, '#pass'));

    await fireEvent.click(field(container, 'button.generate'));

    await waitFor(() => {
      if (!invoke.mock.calls.some(([cmd]) => cmd === 'signing_set_app')) throw new Error('not set');
    });
    const set = invoke.mock.calls.find(([cmd]) => cmd === 'signing_set_app')?.[1] as {
      config: unknown;
      read: unknown;
    };
    expect(set.config).toEqual({ ...scopes().global, key: OLD });
    // Only what changed is written: the rest, read alone, reads a conditional include's
    // `commit.gpgsign` as off, and written back it turned signing off where that was on.
    expect(set.read).toEqual(scopes().global);
  });

  it('sets a generated key on the app level as it is when the key is made', async () => {
    // Another window turned signing on while the pane was open; writing the copy read
    // before that turned it off again.
    const signing = new SigningState();
    await signing.load('/work/one');
    signing.level = 'app';
    const since = { ...scopes().global, signCommits: true };
    invoke.mockImplementation(async (command: string) => {
      if (command === 'signing_keys') return KEYS;
      if (command === 'signing_generate') return { id: OLD, label: 'New', expires: null, expired: false };
      return scopes({ global: since, effective: since });
    });

    await signing.generate('', '');

    const set = invoke.mock.calls.find(([cmd]) => cmd === 'signing_set_app')?.[1] as { config: unknown };
    expect(set.config).toEqual({ ...since, key: OLD });
  });

  it('makes a generated key the openpgp one where ssh signing was saved', async () => {
    // The key is a gpg key: named as the key under an ssh format, git hands it to ssh-keygen.
    const ssh = { ...scopes().global, format: 'ssh' as const, key: '~/.ssh/id_ed25519.pub' };
    const signing = new SigningState();
    invoke.mockImplementation(async (command: string) => {
      if (command === 'signing_keys') return KEYS;
      if (command === 'signing_generate') return { id: OLD, label: 'New', expires: null, expired: false };
      return scopes({ global: ssh, effective: ssh });
    });
    await signing.load('/work/one');

    signing.level = 'app';
    await signing.generate('', '');
    signing.level = 'repo';
    await signing.generate('', '');

    const app = invoke.mock.calls.find(([cmd]) => cmd === 'signing_set_app')?.[1] as { config: unknown };
    expect(app.config).toEqual({ ...ssh, format: 'openpgp', key: OLD });
    const repo = invoke.mock.calls.find(([cmd]) => cmd === 'signing_set_repo')?.[1] as { overrides: unknown };
    expect(repo.overrides).toEqual({ ...scopes().local, format: 'openpgp', key: OLD });
  });

  it('writes the program that made the key, not the one kept for ssh', async () => {
    // Spread from the level as stored, op-ssh-sign went into gpg.openpgp.program, and every
    // signed commit after it failed.
    const ssh = { ...scopes().global, format: 'ssh' as const, program: 'op-ssh-sign', key: '~/.ssh/id_ed25519.pub' };
    const local = { ...scopes().local, program: 'op-ssh-sign' };
    const signing = new SigningState();
    invoke.mockImplementation(async (command: string) => {
      if (command === 'signing_keys') return KEYS;
      if (command === 'signing_generate') return { id: OLD, label: 'New', expires: null, expired: false };
      return scopes({ global: ssh, effective: ssh, local });
    });
    await signing.load('/work/one');

    signing.level = 'app';
    await signing.generate('gpg2', '');
    signing.level = 'repo';
    await signing.generate('', '');

    const app = invoke.mock.calls.find(([cmd]) => cmd === 'signing_set_app')?.[1] as { config: { program: string } };
    expect(app.config.program).toBe('gpg2');
    // Left as read, for which the core writes nothing: openpgp's own here is git's default.
    const repo = invoke.mock.calls.find(([cmd]) => cmd === 'signing_set_repo')?.[1] as {
      overrides: { program: string | null };
      read: { program: string | null };
    };
    expect(repo.overrides.program).toBe(repo.read.program);
  });

  it('lists the keys of the format the generated key is set under', async () => {
    // Listed before the format changed, they were the ssh keys, and the new key read as one
    // the program could not see.
    const ssh = { ...scopes().global, format: 'ssh' as const, key: '~/.ssh/id_ed25519.pub' };
    const openpgp = { ...ssh, format: 'openpgp' as const, key: OLD };
    let generated = false;
    const signing = new SigningState();
    invoke.mockImplementation(async (command: string) => {
      if (command === 'signing_keys') return KEYS;
      if (command === 'signing_generate') {
        generated = true;
        return { id: OLD, label: 'New', expires: null, expired: false };
      }
      if (command === 'signing_set_app') return scopes({ global: openpgp, effective: openpgp });
      const now = generated && invoke.mock.calls.some(([cmd]) => cmd === 'signing_set_app') ? openpgp : ssh;
      return scopes({ global: now, effective: now });
    });
    await signing.load('/work/one');
    signing.level = 'app';

    await signing.generate('', '');

    const listed = invoke.mock.calls.filter(([cmd]) => cmd === 'signing_keys').at(-1)?.[1] as { format: string };
    expect(listed.format).toBe('openpgp');
  });

  it('lists a key generated for every repository under that level, where this one overrides it', async () => {
    // The listing followed this repository's own ssh format, and the openpgp key just set for
    // every repository read as one the program could not see.
    const ssh = { ...scopes().global, format: 'ssh' as const, key: '~/.ssh/id_ed25519.pub' };
    const overrides = { format: 'ssh' as const, program: null, key: ssh.key, signCommits: null, signTags: null };
    const signing = new SigningState();
    invoke.mockImplementation(async (command: string) => {
      if (command === 'signing_keys') return KEYS;
      if (command === 'signing_generate') return { id: OLD, label: 'New', expires: null, expired: false };
      return scopes({ effective: ssh, local: overrides });
    });
    await signing.load('/work/one');
    signing.level = 'app';

    await signing.generate('', '');

    const listed = invoke.mock.calls.filter(([cmd]) => cmd === 'signing_keys').at(-1)?.[1] as { format: string };
    expect(listed.format).toBe('openpgp');
  });

  it('keeps a key made in one repository out of the next one opened while it is listed', async () => {
    let release: (keys: SigningKey[]) => void = () => undefined;
    let generated = false;
    const signing = new SigningState();
    invoke.mockImplementation(async (command: string, args: { path?: string } = {}) => {
      if (command === 'signing_generate') {
        generated = true;
        return { id: OLD, label: 'New', expires: null, expired: false };
      }
      if (command === 'signing_keys') {
        if (generated && signing.level === 'app') return new Promise<SigningKey[]>((r) => (release = r));
        return [];
      }
      return args.path === '/work/two' ? scopes({ effective: { ...scopes().global, format: 'ssh' } }) : scopes();
    });
    await signing.load('/work/one');
    signing.level = 'app';
    const made = signing.generate('', '');
    await vi.waitFor(() => {
      if (!generated || invoke.mock.calls.filter(([cmd]) => cmd === 'signing_keys').length < 2) {
        throw new Error('not listing yet');
      }
    });
    signing.level = 'repo';
    await signing.load('/work/two');

    release(KEYS);
    await made;

    expect(signing.keys).toEqual([]);
    expect(signing.done).toBeNull();
  });

  it('offers no key generation before the settings are read', async () => {
    const { container, signing } = pane();
    await waitFor(() => field(container, '#pass'));

    signing.scopes = null;

    await waitFor(() => {
      const button = container.querySelector<HTMLButtonElement>('button.generate');
      if (button !== null && !button.disabled) throw new Error('Generate is still offered');
    });
  });

  it('offers key generation only where it makes sense', async () => {
    const { container } = pane();
    await waitFor(() => field(container, '#pass'));

    // ssh keys are made with ssh-keygen against a file, not generated into a keyring here.
    const fmt = field<HTMLSelectElement>(container, '#fmt');
    fmt.selectedIndex = [...fmt.options].findIndex((o) => o.value === 'ssh');
    await fireEvent.change(fmt);
    await waitFor(() => {
      if (container.querySelector('#pass')) throw new Error('still offering to generate');
    });
  });

  it('re-reads the keys when the format changes', async () => {
    const { container } = pane();
    await waitFor(() => field(container, '#fmt'));
    invoke.mockClear();
    await fireEvent.change(field<HTMLSelectElement>(container, '#fmt'));
    await waitFor(() => {
      if (!invoke.mock.calls.some(([cmd]) => cmd === 'signing_keys')) {
        throw new Error('keys not re-read');
      }
    });
  });
});

describe('keys listed for a repository left meanwhile', () => {
  const SSH_KEY: SigningKey = { id: 'key::ssh-ed25519 AAAA', label: 'ssh key of one', expires: null, expired: false };
  const GPG_KEY: SigningKey = { id: 'ABCDEF', label: 'gpg key of two', expires: null, expired: false };
  const read = (format: 'ssh' | 'openpgp'): SigningScopes => {
    const config = { format, program: '', key: '', signCommits: false, signTags: false };
    return {
      effective: config,
      global: config,
      local: { format: null, program: null, key: null, signCommits: null, signTags: null },
      ...DEFAULTS,
    };
  };

  it('are not shown in the next one, when asked for again by hand', async () => {
    // "Look for keys again" in one repository's pane, then a tab changed with Preferences up:
    // the ssh keys of the first were listed for the second, whose format is openpgp.
    let release: (keys: SigningKey[]) => void = () => undefined;
    invoke.mockReset();
    invoke.mockImplementation(async (command: string, args: { path?: string; format?: string }) => {
      if (command === 'signing_read') return read(args.path === '/work/one' ? 'ssh' : 'openpgp');
      if (command === 'signing_keys') {
        return args.format === 'ssh' ? new Promise<SigningKey[]>((r) => (release = r)) : [GPG_KEY];
      }
      throw new Error(command);
    });
    const signing = new SigningState();
    const first = signing.load('/work/one');
    await vi.waitFor(() => expect(invoke.mock.calls.some(([c]) => c === 'signing_keys')).toBe(true));
    release([SSH_KEY]);
    await first;

    const again = signing.refreshKeys({ format: 'ssh', program: '' });
    await signing.load('/work/two');
    release([SSH_KEY]);
    await again;

    expect(signing.keys).toEqual([GPG_KEY]);
    expect(signing.loadingKeys).toBe(false);
  });

  it('do not leave the next one marked as still looking when it cannot be read', async () => {
    invoke.mockReset();
    invoke.mockImplementation(async (command: string, args: { path?: string }) => {
      if (command === 'signing_read') {
        if (args.path === '/work/two') throw new Error('not a git repository');
        return read('ssh');
      }
      if (command === 'signing_keys') return new Promise<SigningKey[]>(() => undefined);
      throw new Error(command);
    });
    const signing = new SigningState();
    void signing.load('/work/one');
    await vi.waitFor(() => expect(signing.loadingKeys).toBe(true));

    await signing.load('/work/two');

    expect(signing.loadingKeys).toBe(false);
  });

  it('do not leave anything marked as still looking once the repository is put away', async () => {
    invoke.mockReset();
    invoke.mockImplementation(async (command: string) => {
      if (command === 'signing_read') return read('ssh');
      if (command === 'signing_keys') return new Promise<SigningKey[]>(() => undefined);
      throw new Error(command);
    });
    const signing = new SigningState();
    void signing.load('/work/one');
    await vi.waitFor(() => expect(signing.loadingKeys).toBe(true));

    signing.clear();

    expect(signing.loadingKeys).toBe(false);
  });
});

const GPG_KEYS: SigningKey[] = [
  { id: 'AAAA111122223333444455556666777788889999', label: 'Ada <ada@home.example> (gpg)', expires: null, expired: false },
];
const SSH_KEYS: SigningKey[] = [
  { id: '/home/ada/.ssh/id_ed25519.pub', label: 'ssh-ed25519 ada@laptop', expires: null, expired: false },
];

/** The app level signs with OpenPGP; this repository overrides the format to SSH_KEYS. */
const SSH_HERE: SigningScopes = {
  effective: { format: 'ssh', program: '', key: '/home/ada/.ssh/id_ed25519.pub', signCommits: true, signTags: false },
  global: { format: 'openpgp', program: '', key: 'AAAA111122223333444455556666777788889999', signCommits: true, signTags: false },
  local: { format: 'ssh', program: null, key: '/home/ada/.ssh/id_ed25519.pub', signCommits: null, signTags: null },
  ...DEFAULTS,
};

describe('keys listed for the format the form shows', () => {
  beforeEach(() => {
    invoke.mockReset();
    invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
      if (cmd === 'signing_read' || cmd === 'signing_set_app' || cmd === 'signing_set_repo') return SSH_HERE;
      if (cmd === 'signing_keys') return args['format'] === 'ssh' ? SSH_KEYS : GPG_KEYS;
      throw new Error(`unstubbed ${cmd}`);
    });
  });

  it('lists the app level’s own format’s keys once All repositories is chosen', async () => {
    const signing = new SigningState();
    await signing.load('/work/repo');
    const { container } = render(CommitSigning, { props: { signing } });
    const all = [...container.querySelectorAll<HTMLButtonElement>('.level button')].find((b) =>
      b.textContent?.includes('All repositories'),
    ) as HTMLButtonElement;
    await fireEvent.click(all);
    await new Promise((r) => setTimeout(r, 30));

    const format = container.querySelector<HTMLSelectElement>('#fmt')?.value;
    const offered = [...container.querySelectorAll<HTMLOptionElement>('#key option')].map((o) => o.textContent?.trim());
    const asked = invoke.mock.calls.filter(([c]) => c === 'signing_keys').map(([, a]) => (a as { format: string }).format);
    expect({ format, offered, asked }).toEqual({
      format: 'openpgp',
      offered: ['<None>', GPG_KEYS[0]?.label],
      asked: ['ssh', 'openpgp'],
    });
  });

  it('keeps the list for the format shown when an older listing answers last', async () => {
    let slowGpg: (v: SigningKey[]) => void = () => undefined;
    invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
      if (cmd === 'signing_read') return { ...SSH_HERE, effective: SSH_HERE.global, local: { format: null, program: null, key: null, signCommits: null, signTags: null } };
      if (cmd === 'signing_keys') {
        if (args['format'] === 'ssh') return SSH_KEYS;
        return new Promise<SigningKey[]>((r) => (slowGpg = r));
      }
      throw new Error(`unstubbed ${cmd}`);
    });
    const signing = new SigningState();
    const loading = signing.load('/work/repo');
    const { container } = render(CommitSigning, { props: { signing } });
    const format = await waitFor(() => {
      const found = container.querySelector<HTMLSelectElement>('#fmt');
      if (!found) throw new Error('no form');
      return found;
    });
    format.value = 'ssh';
    await fireEvent.change(format);
    await waitFor(() => {
      if (signing.keys !== SSH_KEYS && signing.keys.length !== 1) throw new Error('ssh not listed');
    });
    slowGpg(GPG_KEYS);
    await loading;
    await new Promise((r) => setTimeout(r, 20));
    const offered = [...container.querySelectorAll<HTMLOptionElement>('#key option')].map((o) => o.textContent?.trim());
    // The form's own key stays offered, marked as not in the keyring, until another is picked.
    expect(offered).toContain(SSH_KEYS[0]?.label);
    expect(offered).not.toContain(GPG_KEYS[0]?.label);
  });
});

describe('keys listed for the form shown, whatever answers late', () => {
  const NONE = { format: null, program: null, key: null, signCommits: null, signTags: null };
  const APP_SSH = { ...SSH_HERE.effective };
  const PGP = { ...SSH_HERE.global };
  const settle = () => new Promise((r) => setTimeout(r, 30));
  const offered = (container: HTMLElement) =>
    [...container.querySelectorAll<HTMLOptionElement>('#key option')].map((o) => o.textContent?.trim());
  const button = (container: HTMLElement, text: string) => {
    const found = [...container.querySelectorAll<HTMLButtonElement>('button')].find((b) =>
      b.textContent?.includes(text),
    );
    if (!found) throw new Error(`no ${text} button`);
    return found;
  };

  beforeEach(() => {
    invoke.mockReset();
    vi.mocked(open).mockReset();
  });

  it('lists the keys of the level shown once a key made at the other one is set', async () => {
    const scopes: SigningScopes = {
      effective: PGP,
      global: APP_SSH,
      local: { ...NONE, format: 'openpgp', key: PGP.key },
      ...DEFAULTS,
    };
    let made: (key: SigningKey) => void = () => undefined;
    invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
      if (cmd === 'signing_read' || cmd === 'signing_set_repo') return scopes;
      if (cmd === 'signing_generate') return new Promise<SigningKey>((r) => (made = r));
      if (cmd === 'signing_keys') return args['format'] === 'ssh' ? SSH_KEYS : GPG_KEYS;
      throw new Error(`unstubbed ${cmd}`);
    });
    const signing = new SigningState();
    await signing.load('/work/repo');
    const { container } = render(CommitSigning, { props: { signing } });
    await settle();
    await fireEvent.click(button(container, 'Generate'));
    await fireEvent.click(button(container, 'All repositories'));
    await settle();

    made(GPG_KEYS[0] as SigningKey);
    await settle();
    await settle();

    expect(container.querySelector<HTMLSelectElement>('#fmt')?.value).toBe('ssh');
    expect(offered(container)).toContain(SSH_KEYS[0]?.label);
    expect(offered(container)).not.toContain(GPG_KEYS[0]?.label);
  });

  it('lists the inherited format’s keys once the repository inherits', async () => {
    const inherited: SigningScopes = { effective: PGP, global: PGP, local: NONE, ...DEFAULTS };
    invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
      if (cmd === 'signing_read') return SSH_HERE;
      if (cmd === 'signing_set_repo') return inherited;
      if (cmd === 'signing_keys') return args['format'] === 'ssh' ? SSH_KEYS : GPG_KEYS;
      throw new Error(`unstubbed ${cmd}`);
    });
    const signing = new SigningState();
    await signing.load('/work/repo');
    const { container } = render(CommitSigning, { props: { signing } });
    await settle();

    await fireEvent.click(button(container, 'Inherit instead'));
    await settle();

    expect(container.querySelector<HTMLSelectElement>('#fmt')?.value).toBe('openpgp');
    expect(offered(container)).toContain(GPG_KEYS[0]?.label);
    expect(offered(container)).not.toContain(SSH_KEYS[0]?.label);
  });

  it('keeps listing the shown format’s keys when an inherit is refused', async () => {
    invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
      if (cmd === 'signing_read') return SSH_HERE;
      // As core refuses it when an include ahead of the repository's own file sets the format.
      if (cmd === 'signing_set_repo') {
        throw { code: 'refused', message: 'cannot save: gpg.format is also set in .git/extra.inc' };
      }
      if (cmd === 'signing_keys') return args['format'] === 'ssh' ? SSH_KEYS : GPG_KEYS;
      throw new Error(`unstubbed ${cmd}`);
    });
    const signing = new SigningState();
    await signing.load('/work/repo');
    const { container } = render(CommitSigning, { props: { signing } });
    await settle();
    const format = container.querySelector<HTMLSelectElement>('#fmt') as HTMLSelectElement;
    format.value = 'openpgp';
    await fireEvent.change(format);
    await settle();

    await fireEvent.click(button(container, 'Inherit instead'));
    await settle();

    expect(signing.error).not.toBeNull();
    expect(format.value).toBe('openpgp');
    expect(offered(container)).toContain(GPG_KEYS[0]?.label);
    expect(offered(container)).not.toContain(SSH_KEYS[0]?.label);
  });

  it('cannot inherit while a key is being made, whose answer would be set over it', async () => {
    const scopes: SigningScopes = {
      effective: PGP,
      global: APP_SSH,
      local: { ...NONE, format: 'openpgp', key: PGP.key },
      ...DEFAULTS,
    };
    invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
      if (cmd === 'signing_read') return scopes;
      if (cmd === 'signing_generate') return new Promise<SigningKey>(() => undefined);
      if (cmd === 'signing_keys') return args['format'] === 'ssh' ? SSH_KEYS : GPG_KEYS;
      throw new Error(`unstubbed ${cmd}`);
    });
    const signing = new SigningState();
    await signing.load('/work/repo');
    const { container } = render(CommitSigning, { props: { signing } });
    await settle();

    await fireEvent.click(button(container, 'Generate'));
    await settle();

    expect(button(container, 'Inherit instead').disabled).toBe(true);
  });

  it('offers none of the last repository’s keys while the next one’s are being listed', async () => {
    const here: SigningScopes = { effective: APP_SSH, global: APP_SSH, local: NONE, ...DEFAULTS };
    const there: SigningScopes = { effective: PGP, global: APP_SSH, local: { ...NONE, format: 'openpgp' }, ...DEFAULTS };
    invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
      if (cmd === 'signing_read') return args['path'] === '/here' ? here : there;
      if (cmd === 'signing_keys') {
        return args['format'] === 'ssh' ? SSH_KEYS : new Promise<SigningKey[]>(() => undefined);
      }
      throw new Error(`unstubbed ${cmd}`);
    });
    const signing = new SigningState();
    await signing.load('/here');
    const { container } = render(CommitSigning, { props: { signing } });

    void signing.load('/there');
    await settle();

    expect(container.querySelector<HTMLSelectElement>('#fmt')?.value).toBe('openpgp');
    expect(offered(container)).not.toContain(SSH_KEYS[0]?.label);
  });

  it('puts a program picked for one level into neither once the other level is shown', async () => {
    const scopes: SigningScopes = { effective: PGP, global: PGP, local: NONE, ...DEFAULTS };
    let picked: (path: string) => void = () => undefined;
    vi.mocked(open).mockImplementation(() => new Promise((r) => (picked = r)));
    invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
      if (cmd === 'signing_read' || cmd === 'signing_set_app') return scopes;
      if (cmd === 'signing_keys') return args['format'] === 'ssh' ? SSH_KEYS : GPG_KEYS;
      throw new Error(`unstubbed ${cmd}`);
    });
    const signing = new SigningState();
    await signing.load('/work/repo');
    const { container } = render(CommitSigning, { props: { signing } });
    await settle();
    await fireEvent.click(button(container, 'Browse'));
    await fireEvent.click(button(container, 'All repositories'));
    await settle();

    picked('/opt/repo-only/gpg2');
    await settle();

    expect(container.querySelector<HTMLInputElement>('#prog')?.value).toBe('');
  });
});

describe('the program of the format the form is switched to', () => {
  const X509_KEYS: SigningKey[] = [{ id: 'CN=Ada', label: 'CN=Ada (x509)', expires: null, expired: false }];
  const settle = () => new Promise((r) => setTimeout(r, 30));
  const offered = (container: HTMLElement) =>
    [...container.querySelectorAll<HTMLOptionElement>('#key option')].map((o) => o.textContent?.trim());
  const button = (container: HTMLElement, text: string) => {
    const found = [...container.querySelectorAll<HTMLButtonElement>('button')].find((b) =>
      b.textContent?.includes(text),
    );
    if (!found) throw new Error(`no ${text} button`);
    return found;
  };
  const pick = async (container: HTMLElement, format: string) => {
    const select = container.querySelector<HTMLSelectElement>('#fmt') as HTMLSelectElement;
    select.value = format;
    await fireEvent.change(select);
  };
  const keysFor = (args: Record<string, unknown>) =>
    args['format'] === 'ssh' ? SSH_KEYS : args['format'] === 'x509' ? X509_KEYS : GPG_KEYS;

  beforeEach(() => {
    invoke.mockReset();
  });

  it('is that format’s own, which lists its keys and is left to it on Save', async () => {
    // The form kept gpg as the program for X.509: gpg's keys were offered, one picked was saved
    // as the X.509 key, and the save left gpg to OpenPGP while saying nothing of it.
    const app = { format: 'openpgp' as const, program: '/opt/homebrew/bin/gpg', key: '', signCommits: false, signTags: false };
    const programs = { openpgp: '/opt/homebrew/bin/gpg', x509: '/opt/gpgsm', ssh: '' };
    const read: SigningScopes = {
      ...scopes({ effective: app, global: app }),
      // This repository's own X.509 program, which is not the one every repository has.
      effectivePrograms: { ...programs, x509: '/work/repo/gpgsm' },
      globalPrograms: programs,
    };
    const sent: unknown[] = [];
    invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
      if (cmd === 'signing_read') return read;
      if (cmd === 'signing_set_app') {
        sent.push(args['config']);
        return read;
      }
      if (cmd === 'signing_keys') return keysFor(args);
      throw new Error(`unstubbed ${cmd}`);
    });
    const signing = new SigningState();
    await signing.load('/work/repo');
    const { container } = render(CommitSigning, { props: { signing } });
    await fireEvent.click(button(container, 'All repositories'));
    await settle();

    await pick(container, 'x509');
    await settle();

    expect(container.querySelector<HTMLInputElement>('#prog')?.value).toBe('/opt/gpgsm');
    expect(invoke).toHaveBeenLastCalledWith('signing_keys', { format: 'x509', program: '/opt/gpgsm' });
    expect(offered(container)).toContain('CN=Ada (x509)');
    expect(offered(container)).not.toContain(GPG_KEYS[0]?.label);

    await fireEvent.click(button(container, 'Save'));
    await settle();
    // As read: the core takes a program left as read for no change, so X.509 keeps its own.
    expect(sent).toEqual([{ ...app, format: 'x509' }]);
  });

  it('is the one a key is made with, not the one the old format signed with', async () => {
    // op-ssh-sign, kept for ssh, was run as gpg to make an OpenPGP key.
    const ssh = { format: 'ssh' as const, program: '/opt/1Password/op-ssh-sign', key: '', signCommits: false, signTags: false };
    const read: SigningScopes = {
      ...scopes({ effective: ssh, global: ssh }),
      effectivePrograms: { openpgp: '', x509: '', ssh: '/opt/1Password/op-ssh-sign' },
      globalPrograms: { openpgp: '', x509: '', ssh: '/opt/1Password/op-ssh-sign' },
    };
    invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
      if (cmd === 'signing_read') return read;
      if (cmd === 'signing_keys') return keysFor(args);
      if (cmd === 'signing_generate') return new Promise<SigningKey>(() => undefined);
      throw new Error(`unstubbed ${cmd}`);
    });
    const signing = new SigningState();
    await signing.load('/work/repo');
    const { container } = render(CommitSigning, { props: { signing } });
    await settle();

    await pick(container, 'openpgp');
    await settle();
    expect(invoke).toHaveBeenLastCalledWith('signing_keys', { format: 'openpgp', program: '' });
    await fireEvent.click(button(container, 'Generate'));
    await settle();

    expect(invoke).toHaveBeenCalledWith('signing_generate', expect.objectContaining({ program: '' }));
  });

  it('keeps a program typed before the switch, which is the one asked for', async () => {
    const signing = new SigningState();
    invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
      if (cmd === 'signing_read') return scopes();
      if (cmd === 'signing_keys') return keysFor(args);
      throw new Error(`unstubbed ${cmd}`);
    });
    await signing.load('/work/repo');
    const { container } = render(CommitSigning, { props: { signing } });
    await settle();
    const program = container.querySelector<HTMLInputElement>('#prog') as HTMLInputElement;
    program.value = '/opt/ssh-keygen';
    await fireEvent.input(program);

    await pick(container, 'ssh');
    await settle();

    expect(program.value).toBe('/opt/ssh-keygen');
    expect(invoke).toHaveBeenLastCalledWith('signing_keys', { format: 'ssh', program: '/opt/ssh-keygen' });
  });

  it('shows the program git runs where an include names it, and sends one typed over it', async () => {
    // An include after the repository's file names /opt/included/gpg, which git runs: shown the
    // repository's own, its keys were listed and generated with another program than git's.
    const local = { format: null, program: '/work/repo/gpg', key: null, signCommits: null, signTags: null };
    const read: SigningScopes = {
      ...scopes({ local }),
      effectivePrograms: { openpgp: '/opt/included/gpg', x509: '', ssh: '' },
    };
    const sent: unknown[] = [];
    invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
      if (cmd === 'signing_read') return read;
      if (cmd === 'signing_set_repo') {
        sent.push(args['overrides']);
        return read;
      }
      if (cmd === 'signing_keys') return keysFor(args);
      throw new Error(`unstubbed ${cmd}`);
    });
    const signing = new SigningState();
    await signing.load('/work/repo');
    const { container } = render(CommitSigning, { props: { signing } });
    await settle();
    const program = container.querySelector<HTMLInputElement>('#prog') as HTMLInputElement;
    expect(program.value).toBe('/opt/included/gpg');
    program.value = '/opt/other/gpg';
    await fireEvent.input(program);

    await fireEvent.click(button(container, 'Save'));
    await settle();

    expect(sent).toEqual([{ ...local, program: '/opt/other/gpg' }]);
  });

  describe('where the repository’s own program is not the one git runs', () => {
    // .git/config names gpg-own, and config.worktree, read after it, gpg-wt: the form shows the
    // one git runs, and a program left alone is still sent as the repository's own.
    const local = { format: null, program: 'gpg-own', key: null, signCommits: null, signTags: null };
    const read: SigningScopes = {
      ...scopes({
        local,
        effective: { format: 'openpgp', program: 'gpg-wt', key: '', signCommits: false, signTags: false },
      }),
      effectivePrograms: { openpgp: 'gpg-wt', x509: '', ssh: '' },
    };
    const saved = async (steps: (container: HTMLElement) => Promise<void>) => {
      const sent: unknown[] = [];
      invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
        if (cmd === 'signing_read') return read;
        if (cmd === 'signing_set_repo') {
          sent.push({ overrides: args['overrides'], read: args['read'] });
          return read;
        }
        if (cmd === 'signing_keys') return [];
        throw new Error(`unstubbed ${cmd}`);
      });
      const signing = new SigningState();
      await signing.load('/work/repo');
      const { container } = render(CommitSigning, { props: { signing } });
      await settle();
      await steps(container);
      await fireEvent.click(button(container, 'Save'));
      await settle();
      return sent;
    };

    it('takes a switch alone for no change of program', async () => {
      // Taken for a program typed, the repository's own OpenPGP program was saved as its SSH
      // one, and every signed commit failed.
      const sent = await saved(async (container) => {
        await pick(container, 'ssh');
        await settle();
        expect(container.querySelector<HTMLInputElement>('#prog')?.value).toBe('');
      });

      expect(sent).toEqual([{ overrides: { ...local, format: 'ssh' }, read: local }]);
    });

    it('shows the one git runs again when switched back, and changes nothing', async () => {
      const sent = await saved(async (container) => {
        await pick(container, 'ssh');
        await settle();
        await pick(container, 'openpgp');
        await settle();
        expect(container.querySelector<HTMLInputElement>('#prog')?.value).toBe('gpg-wt');
      });

      expect(sent).toEqual([{ overrides: local, read: local }]);
    });
  });

  it('fills a form whose format is overridden from above with the format git signs with', async () => {
    // .git/config says OpenPGP and config.worktree SSH: shown the repository's own format, the
    // form listed SSH's keys and ran SSH's program under it.
    const read: SigningScopes = {
      ...scopes({
        local: { format: 'openpgp', program: null, key: null, signCommits: null, signTags: null },
        effective: { format: 'ssh', program: '/opt/ssh-keygen', key: '', signCommits: false, signTags: false },
      }),
      effectivePrograms: { openpgp: '/opt/gpg', x509: '', ssh: '/opt/ssh-keygen' },
    };
    invoke.mockImplementation(async (cmd: string) => {
      if (cmd === 'signing_read') return read;
      if (cmd === 'signing_keys') return [];
      throw new Error(`unstubbed ${cmd}`);
    });
    const signing = new SigningState();
    await signing.load('/work/repo');
    const { container } = render(CommitSigning, { props: { signing } });
    await settle();

    expect(container.querySelector<HTMLSelectElement>('#fmt')?.value).toBe('ssh');
    expect(container.querySelector<HTMLInputElement>('#prog')?.value).toBe('/opt/ssh-keygen');
  });

  it('lists the saved format’s keys when another is picked while the save answers', async () => {
    // The form went back to the format saved, and kept offering the one picked meanwhile.
    const ssh = { format: 'ssh' as const, program: '', key: '', signCommits: false, signTags: false };
    let answer: (scopes: SigningScopes) => void = () => undefined;
    invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
      if (cmd === 'signing_read') return scopes();
      if (cmd === 'signing_set_repo') return new Promise<SigningScopes>((r) => (answer = r));
      if (cmd === 'signing_keys') return keysFor(args);
      throw new Error(`unstubbed ${cmd}`);
    });
    const signing = new SigningState();
    await signing.load('/work/repo');
    const { container } = render(CommitSigning, { props: { signing } });
    await settle();
    await pick(container, 'ssh');
    await settle();
    await fireEvent.click(button(container, 'Save'));
    await pick(container, 'x509');
    await settle();

    answer(scopes({ effective: ssh, local: { format: 'ssh', program: null, key: null, signCommits: null, signTags: null } }));
    await settle();
    await settle();

    expect(container.querySelector<HTMLSelectElement>('#fmt')?.value).toBe('ssh');
    expect(offered(container)).toContain(SSH_KEYS[0]?.label);
    expect(offered(container)).not.toContain('CN=Ada (x509)');
  });
  describe('changed after the switch', () => {
    const none = { format: null, program: null, key: null, signCommits: null, signTags: null };
    const type = async (container: HTMLElement, value: string) => {
      const program = container.querySelector<HTMLInputElement>('#prog') as HTMLInputElement;
      program.value = value;
      await fireEvent.input(program);
    };
    const mount = (read: SigningScopes) => {
      const calls: { cmd: string; args: Record<string, unknown> }[] = [];
      invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
        calls.push({ cmd, args });
        if (cmd === 'signing_read') return read;
        if (cmd === 'signing_set_app' || cmd === 'signing_set_repo') return read;
        if (cmd === 'signing_keys') return [];
        if (cmd === 'signing_generate') return { id: 'AAAA1111', label: 'New', expires: null, expired: false };
        throw new Error(`unstubbed ${cmd}`);
      });
      return (cmd: string) => calls.find((c) => c.cmd === cmd)?.args;
    };

    // Compared with the old format's program, a program emptied, or typed as the old one's, was
    // taken for one left alone: "Saved" was said and the old one stayed.
    it('is saved emptied, said to have been read as the program the form showed', async () => {
      const app = { format: 'openpgp' as const, program: '', key: '', signCommits: false, signTags: false };
      const programs = { openpgp: '', x509: '', ssh: '/opt/1password/op-ssh-sign' };
      const sent = mount({ effective: app, global: app, local: none, effectivePrograms: programs, globalPrograms: programs });
      const signing = new SigningState();
      await signing.load('/work/repo');
      const { container } = render(CommitSigning, { props: { signing } });
      await fireEvent.click(button(container, 'All repositories'));
      await settle();
      await pick(container, 'ssh');
      await settle();
      await type(container, '');
      await fireEvent.click(button(container, 'Save'));
      await settle();

      expect(sent('signing_set_app')).toEqual({
        path: '/work/repo',
        config: { ...app, format: 'ssh', program: '' },
        read: { ...app, program: '/opt/1password/op-ssh-sign' },
      });
    });

    it('is saved for this repository emptied, or typed as the old format’s', async () => {
      const effective = { format: 'openpgp' as const, program: 'gpg2', key: '', signCommits: false, signTags: false };
      for (const [typed, program] of [['', null], ['gpg2', 'gpg2']] as const) {
        invoke.mockReset();
        const sent = mount({
          effective,
          global: effective,
          local: none,
          effectivePrograms: { openpgp: 'gpg2', x509: '', ssh: '/work/ssh-sign' },
          globalPrograms: { openpgp: 'gpg2', x509: '', ssh: '' },
        });
        const signing = new SigningState();
        await signing.load('/work/repo');
        const { container, unmount } = render(CommitSigning, { props: { signing } });
        await settle();
        await pick(container, 'ssh');
        await settle();
        await type(container, typed);
        await fireEvent.click(button(container, 'Save'));
        await settle();

        expect(sent('signing_set_repo'), typed).toEqual({
          path: '/work/repo',
          overrides: { ...none, format: 'ssh', program },
          read: { ...none, program: '/work/ssh-sign' },
          shown: 'ssh',
        });
        unmount();
      }
    });

    it('leaves a program the repository inherits for that format out of a key generated', async () => {
      // Sent as this repository's own, gpg2 was pinned here and an app-level change no longer
      // reached it.
      const ssh = { format: 'ssh' as const, program: 'op-ssh-sign', key: '', signCommits: false, signTags: false };
      const programs = { openpgp: '/usr/bin/gpg2', x509: '', ssh: 'op-ssh-sign' };
      const sent = mount({ effective: ssh, global: ssh, local: none, effectivePrograms: programs, globalPrograms: programs });
      const signing = new SigningState();
      await signing.load('/work/repo');
      const { container } = render(CommitSigning, { props: { signing } });
      await settle();
      await pick(container, 'openpgp');
      await settle();
      await fireEvent.click(button(container, 'Generate'));
      await settle();
      await settle();

      expect(sent('signing_set_repo')).toMatchObject({
        overrides: { ...none, format: 'openpgp', key: 'AAAA1111' },
        read: none,
      });
    });

    it('is made the program of a key generated for every repository, emptied', async () => {
      const ssh = { format: 'ssh' as const, program: '', key: '', signCommits: false, signTags: false };
      const programs = { openpgp: '/usr/bin/gpg2', x509: '', ssh: '' };
      const sent = mount({ effective: ssh, global: ssh, local: none, effectivePrograms: programs, globalPrograms: programs });
      const signing = new SigningState();
      await signing.load('/work/repo');
      const { container } = render(CommitSigning, { props: { signing } });
      await fireEvent.click(button(container, 'All repositories'));
      await settle();
      await pick(container, 'openpgp');
      await settle();
      await type(container, '');
      await fireEvent.click(button(container, 'Generate'));
      await settle();
      await settle();

      expect(sent('signing_set_app')).toEqual({
        path: '/work/repo',
        config: { ...ssh, format: 'openpgp', program: '', key: 'AAAA1111' },
        read: { ...ssh, program: '/usr/bin/gpg2' },
      });
    });
  });
});

describe('a repository whose format is set after its own file', () => {
  // .git/config says OpenPGP, with a program for each format; config.worktree says SSH, which
  // git signs with. The engine reads the repository's program for that format.
  const read: SigningScopes = {
    ...scopes({
      local: { format: 'openpgp', program: '/repo/ssh-sign', key: null, signCommits: null, signTags: null },
      effective: { format: 'ssh', program: '/repo/ssh-sign', key: '', signCommits: false, signTags: false },
    }),
    effectivePrograms: { openpgp: '/repo/gpg', x509: '', ssh: '/repo/ssh-sign' },
  };
  const settle = () => new Promise((r) => setTimeout(r, 30));
  const button = (container: HTMLElement, text: string) => {
    const found = [...container.querySelectorAll<HTMLButtonElement>('button')].find((b) =>
      b.textContent?.includes(text),
    );
    if (!found) throw new Error(`no ${text} button`);
    return found;
  };
  const pick = async (container: HTMLElement, format: string) => {
    const select = container.querySelector<HTMLSelectElement>('#fmt') as HTMLSelectElement;
    select.value = format;
    await fireEvent.change(select);
  };
  const saves = () =>
    invoke.mock.calls
      .filter(([cmd]) => cmd === 'signing_set_repo')
      .map(([, args]) => args as { overrides: { program: string | null }; shown: string });
  const listed = () =>
    invoke.mock.calls.filter(([cmd]) => cmd === 'signing_keys').map(([, args]) => args as unknown);

  async function opened() {
    const signing = new SigningState();
    await signing.load('/work/repo');
    const view = render(CommitSigning, { props: { signing } });
    await settle();
    return { signing, ...view };
  }

  beforeEach(() => {
    invoke.mockReset();
    invoke.mockImplementation(async (cmd: string) => {
      if (cmd === 'signing_read' || cmd === 'signing_set_repo') return read;
      if (cmd === 'signing_keys') return [];
      if (cmd === 'signing_generate') return { id: WORK, label: 'New', expires: null, expired: false };
      throw new Error(`unstubbed ${cmd}`);
    });
  });

  it('shows the format git signs with, with that format’s program and keys', async () => {
    // Shown OpenPGP, the form showed SSH's program under it, ran it as gpg to generate a key,
    // and listed SSH's keys.
    const { container } = await opened();

    expect(container.querySelector<HTMLSelectElement>('#fmt')?.value).toBe('ssh');
    expect(container.querySelector<HTMLInputElement>('#prog')?.value).toBe('/repo/ssh-sign');
    expect(listed()).toEqual([{ format: 'ssh', program: '/repo/ssh-sign' }]);
  });

  it('empties the program it shows, for the format it shows', async () => {
    // Sent as OpenPGP's, the program emptied took gpg.program, which the form never showed.
    const { container } = await opened();
    const program = container.querySelector<HTMLInputElement>('#prog') as HTMLInputElement;

    await fireEvent.input(program, { target: { value: '' } });
    await fireEvent.click(button(container, 'Save'));
    await settle();

    expect(saves()).toEqual([expect.objectContaining({ shown: 'ssh' })]);
    expect(saves()[0]?.overrides.program).toBeNull();
  });

  it('says what format a switched form is for, which the engine weighs against the one in force', async () => {
    // Switched back to the repository's own format, the save read as no change of format, and
    // a key picked there went in under SSH.
    const { container } = await opened();

    await pick(container, 'openpgp');
    await settle();
    await fireEvent.click(button(container, 'Save'));
    await settle();

    expect(saves()).toEqual([expect.objectContaining({ shown: 'openpgp' })]);
  });

  it('says a key it generates is for OpenPGP', async () => {
    const { signing } = await opened();

    await signing.generate('/repo/gpg', '');

    expect(saves()).toEqual([expect.objectContaining({ shown: 'openpgp' })]);
  });

  it('drops a listing’s failure once another listing answers', async () => {
    // Switched to a format whose keys were listed, the form went on saying the old program
    // could not be started.
    invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
      if (cmd === 'signing_read') return read;
      if (cmd === 'signing_keys' && args['format'] === 'ssh') {
        throw { code: 'refused', message: 'cannot list signing keys: /repo/ssh-sign could not be started' };
      }
      if (cmd === 'signing_keys') return [];
      throw new Error(`unstubbed ${cmd}`);
    });
    const { container, signing } = await opened();
    expect(signing.error).toContain('could not be started');

    await pick(container, 'x509');
    await settle();

    expect(signing.error).toBeNull();
  });

  it('keeps a save’s refusal when the keys are looked for again', async () => {
    invoke.mockImplementation(async (cmd: string) => {
      if (cmd === 'signing_read') return read;
      if (cmd === 'signing_keys') return [];
      if (cmd === 'signing_set_repo') {
        throw { code: 'refused', message: "cannot save: gpg.format is set in this working tree's own config.worktree" };
      }
      throw new Error(`unstubbed ${cmd}`);
    });
    const { container, signing } = await opened();
    await pick(container, 'openpgp');
    await settle();
    await fireEvent.click(button(container, 'Save'));
    await settle();
    expect(signing.error).toContain('config.worktree');

    await fireEvent.click(container.querySelector('button[title="Look for keys again"]') as HTMLButtonElement);
    await settle();

    expect(signing.error).toContain('config.worktree');
  });
});

describe('a repository whose working tree sets the program it signs with', () => {
  // config.worktree sets OpenPGP and /wt/gpg over the repository's file, which names /repo/gpg:
  // the form showed /repo/gpg while its keys were listed with /wt/gpg, Look for keys again
  // listed /repo/gpg's, and Generate made a key with /repo/gpg that git handed to /wt/gpg.
  const read: SigningScopes = {
    effective: { format: 'openpgp', program: '/wt/gpg', key: 'WTKEY', signCommits: false, signTags: false },
    global: { format: 'openpgp', program: '', key: '', signCommits: false, signTags: false },
    local: { format: 'x509', program: '/repo/gpg', key: 'REPOKEY', signCommits: null, signTags: null },
    effectivePrograms: { openpgp: '/wt/gpg', x509: '', ssh: '' },
    globalPrograms: { openpgp: '', x509: '', ssh: '' },
  };
  const settle = () => new Promise((r) => setTimeout(r, 30));

  it('shows, lists and generates with the program and key git signs with', async () => {
    invoke.mockImplementation(async (cmd: string) => {
      if (cmd === 'signing_read' || cmd === 'signing_set_repo') return read;
      if (cmd === 'signing_keys') return [];
      if (cmd === 'signing_generate') return { id: 'NEWKEY', label: 'New', expires: null, expired: false };
      throw new Error(`unstubbed ${cmd}`);
    });
    const signing = new SigningState();
    await signing.load('/work/repo');
    const { container } = render(CommitSigning, { props: { signing } });
    await settle();
    const programs = (name: string) =>
      invoke.mock.calls
        .filter(([c]) => c === name)
        .map(([, a]) => (a as { program?: string }).program);

    expect(container.querySelector<HTMLInputElement>('#prog')?.value).toBe('/wt/gpg');
    expect(repoForm(read)).toEqual({
      format: 'openpgp',
      program: '/wt/gpg',
      key: 'WTKEY',
      signCommits: false,
      signTags: false,
    });
    await fireEvent.click(
      container.querySelector('button[title="Look for keys again"]') as HTMLButtonElement,
    );
    await settle();
    await signing.generate(container.querySelector<HTMLInputElement>('#prog')?.value ?? '', '');

    expect(programs('signing_keys').length).toBeGreaterThan(1);
    expect([...new Set(programs('signing_keys'))]).toEqual(['/wt/gpg']);
    expect(programs('signing_generate')).toEqual(['/wt/gpg']);
  });
});

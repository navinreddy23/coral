// @vitest-environment happy-dom
import { cleanup, render, waitFor } from '@testing-library/svelte';
import { tick } from 'svelte';
import { fireEvent } from '@testing-library/dom';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@tauri-apps/plugin-dialog', () => ({ open: vi.fn() }));
const invoke = vi.hoisted(() => vi.fn());
vi.mock('@tauri-apps/api/core', () => ({ invoke }));
vi.mock('../../src/ipc/invoke', () => ({ invoke, isPreview: () => false }));
vi.mock('@tauri-apps/plugin-opener', () => ({ openUrl: vi.fn() }));

import { open } from '@tauri-apps/plugin-dialog';
import Ssh from '../../src/app/Ssh.svelte';
import Profiles from '../../src/app/Profiles.svelte';
import { SshState } from '../../src/state/ssh.svelte';
import { ProfilesState } from '../../src/state/profiles.svelte';
import type { SshKey } from '../../src/ipc/types';

const dialog = vi.mocked(open);
afterEach(cleanup);

const FAR: SshKey = {
  path: 'D:\\keys\\work',
  publicPath: 'D:\\keys\\work.pub',
  comment: 'dev@company',
  kind: 'ssh-ed25519',
  tooOpen: false,
};

const AGENT = {
  useAgent: true,
  privateKey: '',
  publicKey: '',
  command: null,
  credentialHelper: '',
};

const PINNED = {
  useAgent: false,
  privateKey: '/keys/app',
  publicKey: '/keys/app.pub',
  command: "ssh -F none -i '/keys/app' -o IdentitiesOnly=yes",
  credentialHelper: '',
};

const SCOPES = {
  effective: AGENT,
  global: AGENT,
  local: { signsIn: { kind: 'inherit' }, publicKey: null, credentialHelper: null } as Record<string, unknown>,
  inherited: null as unknown,
  remotes: ['origin'],
};

const BLANK = {
  user: { name: 'Dev', email: 'dev@example.com' },
  ssh: { signsIn: { kind: 'inherit' }, publicKey: null, credentialHelper: 'store' },
  signing: { format: null, program: null, key: null, signCommits: null, signTags: null },
};

const calls: { cmd: string; args: unknown }[] = [];
/** What `ssh_read` and the saves answer with, changed by a test that needs another state. */
let scopes: Record<string, unknown> = SCOPES;
/** What `ssh_test` answers with, or throws. */
let tests: () => unknown = () => [];

function wire() {
  calls.length = 0;
  scopes = SCOPES;
  tests = () => [];
  invoke.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
    calls.push({ cmd, args });
    switch (cmd) {
      case 'ssh_read':
      case 'ssh_set_repo':
      case 'ssh_set_app':
        return scopes;
      case 'ssh_read_app':
        return (scopes as typeof SCOPES).global;
      case 'ssh_test':
        return tests();
      case 'ssh_trust_host_key':
        return undefined;
      case 'ssh_keys':
        return [];
      case 'ssh_directory':
        return 'C:\\Users\\Dev\\.ssh';
      case 'ssh_key_at':
        if (args?.path === FAR.path) return FAR;
        throw { code: 'refused', message: `${String(args?.path)} does not exist` };
      case 'profile_list':
      case 'profile_set_settings':
        return {
          current: 'work',
          profiles: [{ id: 'work', name: 'Work', colour: 'lane3', settings: BLANK }],
        };
      default:
        throw new Error(`unstubbed ${cmd}`);
    }
  });
}

beforeEach(() => {
  invoke.mockReset();
  dialog.mockReset();
  localStorage.clear();
  wire();
});

async function sshPane(askTrust?: (key: unknown) => Promise<boolean>) {
  const ssh = new SshState(askTrust);
  await ssh.load('/work/repo');
  const view = render(Ssh, { props: { ssh, onCopied: () => undefined } });
  return { view, ssh };
}

describe('the ssh settings pane', () => {
  it('browses for a private key and fills both halves', async () => {
    dialog.mockResolvedValue(FAR.path);
    const { view } = await sshPane();
    await fireEvent.click(view.getByLabelText('The key below'));
    await fireEvent.click(view.getByText('Browse…'));

    const [priv, pub] = [...view.container.querySelectorAll('.row input')] as HTMLInputElement[];
    await waitFor(() => {
      if (priv?.value !== FAR.path) throw new Error(`private is ${priv?.value}`);
    });
    expect(pub?.value).toBe(FAR.publicPath);
    expect(dialog.mock.calls[0]?.[0]).toMatchObject({ defaultPath: 'C:\\Users\\Dev\\.ssh' });

    await fireEvent.click(view.getByText('Save for this repository'));
    await waitFor(() => {
      if (!calls.some((c) => c.cmd === 'ssh_set_repo')) throw new Error('not saved');
    });
    expect(calls.find((c) => c.cmd === 'ssh_set_repo')?.args).toMatchObject({
      overrides: { signsIn: { kind: 'key', path: FAR.path }, publicKey: FAR.publicPath },
      // What the form was filled from, so a setting changed in a terminal since and left alone
      // here is not written back over.
      read: SCOPES.local,
    });
  });

  it('refuses to save a typed path that is not a key, and says why', async () => {
    const { view } = await sshPane();
    await fireEvent.click(view.getByLabelText('The key below'));
    const priv = view.container.querySelector('.row input') as HTMLInputElement;
    await fireEvent.input(priv, { target: { value: '/home/dev/.ssh/id_typo' } });
    await fireEvent.click(view.getByText('Save for this repository'));

    const alert = await view.findByRole('alert');
    expect(alert.textContent).toContain('/home/dev/.ssh/id_typo does not exist');
    expect(calls.some((c) => c.cmd === 'ssh_set_repo')).toBe(false);
  });

  it('sends the app level’s command back as read: unset, or set to nothing', async () => {
    // The two read alike once the form sent '' for both, and a save of anything unset a
    // command set to nothing, which git had been running.
    const nothing = { ...AGENT, useAgent: false, command: '' };
    for (const [global, sent] of [
      [AGENT, null],
      [nothing, ''],
    ] as const) {
      wire();
      scopes = { ...SCOPES, effective: global, global };
      const { view } = await sshPane();
      await fireEvent.click(view.getByText('Every repository'));
      if (global === nothing) {
        expect(view.container.textContent).toContain('is set to nothing, so git cannot start');
      }
      await fireEvent.click(view.getByText('Save for every repository'));
      await waitFor(() => {
        if (!calls.some((c) => c.cmd === 'ssh_set_app')) throw new Error('not saved');
      });
      expect(calls.find((c) => c.cmd === 'ssh_set_app')?.args).toMatchObject({
        config: { command: sent },
        read: global,
      });
      view.unmount();
    }
  });

  it('saves the agent without checking any file', async () => {
    const { view } = await sshPane();
    await fireEvent.click(view.getByText('Every repository'));
    await fireEvent.click(view.getByText('Save for every repository'));
    await waitFor(() => {
      if (!calls.some((c) => c.cmd === 'ssh_set_app')) throw new Error('not saved');
    });
    expect(calls.some((c) => c.cmd === 'ssh_key_at')).toBe(false);
  });
});

describe('the repository level’s three choices', () => {
  it('saves the agent here over a key every repository is pinned to', async () => {
    // Ticking the agent used to clear the override, so this repository went on inheriting
    // the pinned key under a pane that said it used the agent.
    scopes = { ...SCOPES, effective: PINNED, global: PINNED };
    const { view } = await sshPane();
    expect(view.getByLabelText(/What every repository uses: app/)).toHaveProperty('checked', true);
    await fireEvent.click(view.getByLabelText(/The local ssh agent, whatever/));
    await fireEvent.click(view.getByText('Save for this repository'));
    await waitFor(() => {
      if (!calls.some((c) => c.cmd === 'ssh_set_repo')) throw new Error('not saved');
    });
    expect(calls.find((c) => c.cmd === 'ssh_set_repo')?.args).toMatchObject({
      overrides: { signsIn: { kind: 'agent' } },
    });
  });

  it('reads the agent back as the agent, not as inheriting', async () => {
    scopes = {
      ...SCOPES,
      global: PINNED,
      local: { ...SCOPES.local, signsIn: { kind: 'agent' } },
    };
    const { view } = await sshPane();
    expect(view.getByLabelText(/The local ssh agent, whatever/)).toHaveProperty('checked', true);
    expect(view.container.textContent).toContain('overridden here');
  });

  it('says a command set to nothing is one git cannot run', async () => {
    // git runs whatever core.sshCommand says, even nothing; the pane said "its own ssh
    // command" and showed an empty line.
    const empty = { ...AGENT, useAgent: false };
    scopes = { ...SCOPES, effective: empty, local: { ...SCOPES.local, signsIn: { kind: 'command', command: '' } } };
    const { view } = await sshPane();
    const effective = view.container.querySelector('.effective');
    expect(effective?.textContent).toContain('set to nothing');
    expect(view.getByLabelText(/set to nothing, which git cannot run/)).toHaveProperty('checked', true);
  });

  it('starts afresh in another repository that reads the same', async () => {
    // Keyed on what it was seeded from alone, the form kept one repository's unsaved choice
    // in the next when both read alike, and Save wrote it there.
    const { view, ssh } = await sshPane();
    await fireEvent.click(view.getByLabelText('The key below'));
    const priv = view.container.querySelector('.row input') as HTMLInputElement;
    await fireEvent.input(priv, { target: { value: '/keys/meant-for-repo' } });

    await ssh.load('/work/other');
    await tick();

    expect(view.getByLabelText(/What every repository uses/)).toHaveProperty('checked', true);
    expect((view.container.querySelector('.row input') as HTMLInputElement).value).toBe('');
  });

  it('will not save a key that names no file', async () => {
    const { view } = await sshPane();
    await fireEvent.click(view.getByLabelText('The key below'));
    await fireEvent.click(view.getByText('Save for this repository'));
    const alert = await view.findByRole('alert');
    expect(alert.textContent).toContain('Choose the key');
    expect(calls.some((c) => c.cmd === 'ssh_set_repo')).toBe(false);
  });
});

describe('an ssh command Coral was started with', () => {
  it('is said above both levels, since git runs it over either', async () => {
    scopes = {
      ...SCOPES,
      inherited: { variable: 'GIT_SSH_COMMAND', command: 'ssh -i /keys/from-env' },
    };
    const { view } = await sshPane();
    const note = view.getByRole('note');
    expect(note.textContent).toContain('GIT_SSH_COMMAND');
    expect(note.textContent).toContain('ssh -i /keys/from-env');
  });

  it('is not mentioned when there is none', async () => {
    const { view } = await sshPane();
    expect(view.queryByRole('note')).toBeNull();
  });
});

const BOB = { name: '/keys/bob', kind: 'ED25519', fingerprint: 'SHA256:bob', agent: false, token: false };
const CAROL = { name: 'carol', kind: 'ED25519', fingerprint: 'SHA256:carol', agent: true, token: false };

describe('the app level', () => {
  it('is read with no repository open, and follows a save', async () => {
    // The clone and profile forms say what no key chosen comes to, and that is the app level.
    const ssh = new SshState();
    await ssh.loadApp();
    expect(ssh.app).toEqual(AGENT);
    await ssh.load('/work/repo');
    scopes = { ...SCOPES, global: PINNED, effective: PINNED };
    await ssh.saveApp(PINNED);
    expect(ssh.app).toEqual(PINNED);
  });
});

describe('another repository opened while something is under way', () => {
  it('does not leave the test button waiting on the other repository’s test', async () => {
    // Found by review: "Testing…" stayed until a profile switch, in both repositories.
    let finish: (v: unknown) => void = () => undefined;
    tests = () => new Promise((resolve) => (finish = resolve));
    const ssh = new SshState();
    await ssh.load('/work/a');
    const running = ssh.test({ kind: 'agent' });
    expect(ssh.testing).toBe(true);
    await ssh.load('/work/b');
    expect(ssh.testing, 'nothing is being tested here').toBe(false);
    finish([]);
    await running;
    expect(ssh.testing).toBe(false);
    expect(ssh.tested, 'and the other repository’s result is not shown here').toBeNull();
  });

  it('saves nothing into another repository opened while the key was checked', async () => {
    // A key on a slow mount: the check before the save outlasted a change of tab, and one
    // repository's form was saved into the next, its pinned key replaced.
    let found: (v: unknown) => void = () => undefined;
    const { view, ssh } = await sshPane();
    await fireEvent.click(view.getByLabelText('The key below'));
    const priv = view.container.querySelector('.row input') as HTMLInputElement;
    await fireEvent.input(priv, { target: { value: FAR.path } });
    invoke.mockImplementationOnce(() => new Promise((resolve) => (found = resolve)));
    await fireEvent.click(view.getByText('Save for this repository'));

    await ssh.load('/work/other');
    found(FAR);
    await new Promise((r) => setTimeout(r, 20));

    expect(calls.filter((c) => c.cmd === 'ssh_set_repo')).toEqual([]);
  });

  it('still saves when the key was checked with nothing else opened', async () => {
    const { view } = await sshPane();
    await fireEvent.click(view.getByLabelText('The key below'));
    const priv = view.container.querySelector('.row input') as HTMLInputElement;
    await fireEvent.input(priv, { target: { value: FAR.path } });
    await fireEvent.click(view.getByText('Save for this repository'));
    await waitFor(() => {
      if (!calls.some((c) => c.cmd === 'ssh_set_repo')) throw new Error('not saved');
    });
    expect(calls.find((c) => c.cmd === 'ssh_set_repo')?.args).toMatchObject({ path: '/work/repo' });
  });

  it('chooses no key made or picked for another repository into this one’s form', async () => {
    // Generate, or a file chosen with Browse…, answered once the next repository's pane was up:
    // its form, on the agent, turned to the key, and its next Save wrote the key there.
    const NEW: SshKey = { ...FAR, path: '/home/dev/.ssh/id_coral', publicPath: '/home/dev/.ssh/id_coral.pub' };
    for (const how of ['generate', 'browse']) {
      wire();
      let answer: (v: unknown) => void = () => undefined;
      let made = false;
      const base = invoke.getMockImplementation();
      invoke.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
        if (cmd === 'ssh_generate') {
          return new Promise((resolve) => {
            answer = (v) => {
              made = true;
              resolve(v);
            };
          });
        }
        if (cmd === 'ssh_keys') return made ? [NEW] : [];
        if (cmd === 'ssh_key_at' && args?.path === NEW.path) return NEW;
        return base?.(cmd, args);
      });
      dialog.mockImplementation(
        () =>
          new Promise((resolve) => {
            answer = () => resolve(NEW.path);
          }) as ReturnType<typeof open>,
      );
      const { view, ssh } = await sshPane();
      if (how === 'generate') {
        await fireEvent.click(view.getByText('Generate a new key pair'));
        await fireEvent.click(view.getByText('Generate'));
      } else {
        await fireEvent.click(view.getByLabelText('The key below'));
        await fireEvent.click(view.getByText('Browse…'));
      }
      scopes = { ...SCOPES, local: { ...SCOPES.local, signsIn: { kind: 'agent' } } };
      await ssh.load('/work/other');
      await tick();

      answer(NEW);
      await new Promise((r) => setTimeout(r, 20));

      const chosen = view.container.querySelector<HTMLInputElement>('input[name="ssh-choice"]:checked');
      expect(chosen?.value, how).toBe('agent');
      cleanup();
    }
  });

  it('does not show a save of the other repository here, nor save it into this one', async () => {
    // Shown here, the other repository's key reseeded this form, and the next Save wrote it.
    const theirs = { ...SCOPES, local: { ...SCOPES.local, signsIn: { kind: 'key', path: '/keys/theirs' } } };
    let finish: (v: unknown) => void = () => undefined;
    const ssh = new SshState();
    await ssh.load('/work/a');
    invoke.mockImplementationOnce(() => new Promise((resolve) => (finish = resolve)));
    const saving = ssh.saveRepo({
      signsIn: { kind: 'key', path: '/keys/theirs' },
      publicKey: null,
      credentialHelper: null,
    });
    await ssh.load('/work/b');
    finish(theirs);
    await saving;
    expect(ssh.scopes?.local.signsIn).toEqual({ kind: 'inherit' });
    expect(ssh.done).toBeNull();
    expect(ssh.busy).toBe(false);
  });
});

describe('a confirmation', () => {
  it('stays with the repository it was given for', async () => {
    // Seen in the window: "This repository’s ssh settings saved" under another repository,
    // which nothing had been saved for.
    const { view, ssh } = await sshPane();
    await fireEvent.click(view.getByLabelText(/The local ssh agent, whatever/));
    await fireEvent.click(view.getByText('Save for this repository'));
    await view.findByText('This repository’s ssh settings saved');
    await ssh.load('/work/other');
    await waitFor(() => {
      expect(view.queryByText('This repository’s ssh settings saved')).toBeNull();
    });
  });
});

describe('testing a key', () => {
  it('cannot be asked for where no remote is reached over ssh, and says why', async () => {
    scopes = { ...SCOPES, remotes: [] };
    const { view } = await sshPane();
    const button = view.getByText('Test this key') as HTMLButtonElement;
    expect(button.disabled).toBe(true);
    expect(view.container.textContent).toContain('No remote of this repository is reached over ssh');
  });

  it('tries the key typed in, unsaved, and lists what ssh offered', async () => {
    tests = () => [
      {
        remote: 'origin',
        url: 'git@example.org:team/project.git',
        command: "ssh -F none -i '/keys/bob' -o IdentitiesOnly=yes",
        connections: [
          {
            host: 'example.org',
            port: 22,
            user: 'git',
            command: "git-upload-pack 'team/project.git'",
            jumpTo: null,
            offered: [CAROL, BOB],
            outcome: { kind: 'signedIn', key: BOB },
          },
        ],
        verdict: { kind: 'reads', head: 'main' },
        detail: '',
      },
    ];
    const { view } = await sshPane();
    await fireEvent.click(view.getByLabelText('The key below'));
    const priv = view.container.querySelector('.row input') as HTMLInputElement;
    await fireEvent.input(priv, { target: { value: '/keys/bob' } });
    await fireEvent.click(view.getByText('Test this key'));

    await view.findByText('Signs in and can read it; HEAD is main');
    expect(calls.find((c) => c.cmd === 'ssh_test')?.args).toEqual({
      path: '/work/repo',
      remote: null,
      key: { kind: 'key', path: '/keys/bob' },
    });
    expect(calls.some((c) => c.cmd === 'ssh_set_repo'), 'nothing saved').toBe(false);
    const offered = view.getByRole('list', { name: /Keys ssh offered to origin/ });
    const items = [...offered.querySelectorAll('li')];
    expect(items.map((li) => li.textContent?.replace(/\s+/g, ' ').trim())).toEqual([
      'carol from the agent ED25519 SHA256:carol',
      '/keys/bob ED25519 SHA256:bob signed in',
    ]);
  });

  it('shows a result only while the form holds the key it tried', async () => {
    // Seen in the window: the agent's result stayed under a form that now named alice, beside
    // a hint saying alice would be tried.
    tests = () => [
      {
        remote: 'origin',
        url: 'git@example.org:team/project.git',
        command: "ssh -F none -i '/keys/bob' -o IdentitiesOnly=yes",
        connections: [],
        verdict: { kind: 'reads', head: 'main' },
        detail: '',
      },
    ];
    const said = 'Signs in and can read it; HEAD is main';
    const { view } = await sshPane();
    await fireEvent.click(view.getByLabelText('The key below'));
    const priv = view.container.querySelector('.row input') as HTMLInputElement;
    await fireEvent.input(priv, { target: { value: '/keys/bob' } });
    await fireEvent.click(view.getByText('Test this key'));
    await view.findByText(said);

    await fireEvent.input(priv, { target: { value: '/keys/alice' } });
    expect(view.queryByText(said), 'another key typed in').toBeNull();
    await fireEvent.click(view.getByLabelText(/The local ssh agent, whatever/));
    expect(view.queryByText(said), 'the agent chosen').toBeNull();

    await fireEvent.click(view.getByLabelText('The key below'));
    await fireEvent.input(priv, { target: { value: '/keys/bob' } });
    expect(view.getByText(said), 'the key it tried, again').toBeTruthy();
  });

  it('says when the account it signed in as cannot read the repository', async () => {
    tests = () => [
      {
        remote: 'origin',
        url: 'git@example.org:team/project.git',
        command: 'ssh',
        connections: [],
        verdict: { kind: 'cannotRead' },
        detail: 'ERROR: The project you were looking for could not be found.',
      },
    ];
    const { view } = await sshPane();
    await fireEvent.click(view.getByText('Test this key'));
    await view.findByText(/cannot read this repository/);
    expect(view.container.textContent).toContain('could not be found');
    // Inheriting as saved: what git runs here.
    expect(calls.find((c) => c.cmd === 'ssh_test')?.args).toMatchObject({
      key: { kind: 'asConfigured' },
    });
  });

  it('asks about a host ssh has not seen, and tries again once it is trusted', async () => {
    let asked = 0;
    tests = () => {
      if (!calls.some((c) => c.cmd === 'ssh_trust_host_key')) {
        throw {
          code: 'unknown_host_key',
          message: 'ssh has no record of this host',
          hostKey: { host: 'example.org', kind: 'ED25519', fingerprint: 'SHA256:host' },
        };
      }
      return [];
    };
    const { view } = await sshPane(() => {
      asked += 1;
      return Promise.resolve(true);
    });
    await fireEvent.click(view.getByText('Test this key'));
    await waitFor(() => {
      if (calls.filter((c) => c.cmd === 'ssh_test').length < 2) throw new Error('not retried');
    });
    expect(asked).toBe(1);
  });

  it('asks nothing about a host once the repository it was testing is put away', async () => {
    // The question came up over the start page, and Trust ran the test again in the
    // repository whose tab had closed.
    let fail: (e: unknown) => void = () => undefined;
    let asked = 0;
    tests = () =>
      new Promise((_, reject) => {
        fail = reject;
      });
    const { view, ssh } = await sshPane(() => {
      asked += 1;
      return Promise.resolve(true);
    });
    await fireEvent.click(view.getByText('Test this key'));
    await waitFor(() => {
      if (!calls.some((c) => c.cmd === 'ssh_test')) throw new Error('not tested');
    });
    ssh.clear();

    fail({
      code: 'unknown_host_key',
      message: 'ssh has no record of this host',
      hostKey: { host: 'example.org', kind: 'ED25519', fingerprint: 'SHA256:host' },
    });
    await new Promise((r) => setTimeout(r, 50));

    expect(asked).toBe(0);
    expect(calls.filter((c) => c.cmd === 'ssh_test')).toHaveLength(1);
  });
});

describe('a profile’s ssh key', () => {
  it('is chosen from anywhere and saved with the profile', async () => {
    dialog.mockResolvedValue(FAR.path);
    const profiles = new ProfilesState();
    await profiles.load();
    const ssh = new SshState();
    const view = render(Profiles, {
      props: {
        profiles,
        ssh,
        repository: null,
        identity: null,
        onSwitch: () => undefined,
        onDelete: () => undefined,
        onApplyHere: () => undefined,
      },
    });

    const save = view.getByText('Save') as HTMLButtonElement;
    expect(save.disabled).toBe(true);
    await fireEvent.click(view.getByText('Choose a key file…'));
    await waitFor(() => {
      if (save.disabled) throw new Error('nothing changed yet');
    });
    await fireEvent.click(save);

    await waitFor(() => {
      if (!calls.some((c) => c.cmd === 'profile_set_settings')) throw new Error('not saved');
    });
    expect(calls.find((c) => c.cmd === 'profile_set_settings')?.args).toEqual({
      id: 'work',
      settings: {
        ...BLANK,
        // Both halves change together; the credential helper is about the host and stays.
        ssh: {
          signsIn: { kind: 'key', path: FAR.path },
          publicKey: FAR.publicPath,
          credentialHelper: 'store',
        },
      },
    });
  });
});

describe('following the app level', () => {
  it('clears every override, whatever was read', async () => {
    // Asked for outright, not a form's edit: a command written in a terminal since goes too.
    const { ssh } = await sshPane();
    await ssh.inherit();
    expect(calls.find((c) => c.cmd === 'ssh_set_repo')?.args).toMatchObject({
      overrides: { signsIn: { kind: 'inherit' }, publicKey: null, credentialHelper: null },
      read: null,
    });
  });
});

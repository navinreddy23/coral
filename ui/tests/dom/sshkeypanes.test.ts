// @vitest-environment happy-dom
import { cleanup, render, waitFor } from '@testing-library/svelte';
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
  command: '',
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
  local: { privateKey: null, useAgent: false, publicKey: null, credentialHelper: null },
  inherited: null as unknown,
};

const BLANK = {
  user: { name: 'Dev', email: 'dev@example.com' },
  ssh: { privateKey: null, useAgent: false, publicKey: null, credentialHelper: 'store' },
  signing: { format: null, program: null, key: null, signCommits: null, signTags: null },
};

const calls: { cmd: string; args: unknown }[] = [];
/** What `ssh_read` and the saves answer with, changed by a test that needs another state. */
let scopes: Record<string, unknown> = SCOPES;

function wire() {
  calls.length = 0;
  scopes = SCOPES;
  invoke.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
    calls.push({ cmd, args });
    switch (cmd) {
      case 'ssh_read':
      case 'ssh_set_repo':
      case 'ssh_set_app':
        return scopes;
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

async function sshPane() {
  const ssh = new SshState();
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
      overrides: { privateKey: FAR.path, useAgent: false, publicKey: FAR.publicPath },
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
      overrides: { privateKey: null, useAgent: true },
    });
  });

  it('reads the agent back as the agent, not as inheriting', async () => {
    scopes = {
      ...SCOPES,
      global: PINNED,
      local: { ...SCOPES.local, useAgent: true },
    };
    const { view } = await sshPane();
    expect(view.getByLabelText(/The local ssh agent, whatever/)).toHaveProperty('checked', true);
    expect(view.container.textContent).toContain('overridden here');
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

const BOB = { name: '/keys/bob', kind: 'ED25519', fingerprint: 'SHA256:bob', agent: false };
const CAROL = { name: 'carol', kind: 'ED25519', fingerprint: 'SHA256:carol', agent: true };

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
          privateKey: FAR.path,
          useAgent: false,
          publicKey: FAR.publicPath,
          credentialHelper: 'store',
        },
      },
    });
  });
});

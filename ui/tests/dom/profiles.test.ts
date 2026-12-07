// @vitest-environment happy-dom
// A key file chosen for one profile, answering once another profile is current, went into that
// one's form, and its Save stamped the key on every repository cloned under it.
import { cleanup, render } from '@testing-library/svelte';
import { tick } from 'svelte';
import { fireEvent } from '@testing-library/dom';
import { afterEach, expect, it, vi } from 'vitest';

vi.mock('@tauri-apps/plugin-dialog', () => ({ open: vi.fn() }));
const invoke = vi.hoisted(() => vi.fn());
vi.mock('@tauri-apps/api/core', () => ({ invoke }));
vi.mock('../../src/ipc/invoke', () => ({ invoke, isPreview: () => false }));
vi.mock('@tauri-apps/plugin-opener', () => ({ openUrl: vi.fn() }));

import { open } from '@tauri-apps/plugin-dialog';
import Profiles from '../../src/app/Profiles.svelte';
import { SshState } from '../../src/state/ssh.svelte';
import { ProfilesState } from '../../src/state/profiles.svelte';

afterEach(cleanup);

const FAR = {
  path: '/media/usb/work_key',
  publicPath: '/media/usb/work_key.pub',
  comment: 'dev@company',
  kind: 'ssh-ed25519',
  tooOpen: false,
};
const settings = (name: string) => ({
  user: { name, email: `${name}@example.invalid` },
  ssh: { signsIn: { kind: 'inherit' }, publicKey: null, credentialHelper: null },
  signing: { format: null, program: null, key: null, signCommits: null, signTags: null },
});
const PROFILES = [
  { id: 'work', name: 'Work', colour: 'lane3', settings: settings('work') },
  { id: 'home', name: 'Home', colour: 'lane1', settings: settings('home') },
];

it('puts a key chosen for the Work profile into neither profile once Home is current', async () => {
  const calls: { cmd: string; args: unknown }[] = [];
  let current = 'work';
  invoke.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
    calls.push({ cmd, args });
    switch (cmd) {
      case 'profile_list':
      case 'profile_set_settings':
        return { current, profiles: PROFILES };
      case 'profile_switch':
        current = String(args?.id);
        return { registry: { current, profiles: PROFILES }, session: { tabs: [] }, recents: [] };
      case 'ssh_keys':
        return [];
      case 'ssh_directory':
        return '/home/alice/.ssh';
      case 'ssh_key_at':
        return FAR;
      default:
        throw new Error(`unstubbed ${cmd}`);
    }
  });
  let answer: (v: string) => void = () => undefined;
  vi.mocked(open).mockImplementation(
    () => new Promise((resolve) => (answer = (v) => resolve(v))) as ReturnType<typeof open>,
  );
  const profiles = new ProfilesState();
  await profiles.load();
  const ssh = new SshState();
  const view = render(Profiles, {
    props: {
      profiles, ssh, repository: null, identity: null,
      onSwitch: (id: string) => void profiles.switchTo(id),
      onDelete: () => undefined, onApplyHere: () => undefined,
    },
  });
  await fireEvent.click(view.getByText('Choose a key file…'));
  // While the picker is up, another profile becomes the current one.
  await profiles.switchTo('home');
  await tick();
  expect(profiles.current.id).toBe('home');
  answer(FAR.path);
  await new Promise((r) => setTimeout(r, 20));
  await tick();

  const save = view.getByText('Save') as HTMLButtonElement;
  const select = view.container.querySelector('select') as HTMLSelectElement;
  expect(select.value).toBe('');
  expect(save.disabled).toBe(true);
});

// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from 'vitest';

const invoke = vi.fn();
vi.mock('../src/ipc/invoke', () => ({
  invoke: (...a: unknown[]) => invoke(...a),
  isPreview: () => false,
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));

import { HostingState } from '../src/state/hosting.svelte';

const HOST = {
  kind: 'gitlab',
  origin: 'https://gitlab.com',
  owner: 'group',
  repo: 'thing',
};

beforeEach(() => {
  invoke.mockReset();
});

/** A repository whose host refuses the stored token. */
function rejecting() {
  invoke.mockImplementation((name: string) => {
    if (name === 'hosting_status') {
      return Promise.resolve({ host: HOST, detail: null, token: 'profile' });
    }
    if (name === 'hosting_pull_requests') {
      return Promise.reject(new Error('the host refused the request (401)'));
    }
    return Promise.resolve({ host: HOST, detail: null, token: 'none' });
  });
}

describe('the hosting panel', () => {
  it('forgets the refusal along with the token it was about', async () => {
    // Signing out left "the host refused the request (401)" up, about a token that was no
    // longer there to be refused.
    rejecting();
    const hosting = new HostingState();
    await hosting.load('/repo');
    expect(hosting.error).toContain('401');

    await hosting.signOut();
    expect(hosting.error).toBeNull();
    expect(hosting.view?.token).toBe('none');
  });
});

describe('a server placed while another tab came to the front', () => {
  it('keeps the tab in front showing its own host', async () => {
    let declared: (view: unknown) => void = () => undefined;
    invoke.mockImplementation((name: string, args: { path?: string } = {}) => {
      if (name === 'hosting_status' && args.path === '/x') {
        return Promise.resolve({ host: null, detail: null, token: 'none', unplaced: 'git.example.invalid' });
      }
      if (name === 'hosting_status') return Promise.resolve({ host: HOST, detail: null, token: 'none', unplaced: null });
      if (name === 'hosting_declare') return new Promise((r) => (declared = r));
      return Promise.resolve([]);
    });
    const hosting = new HostingState();
    await hosting.load('/x');
    const placing = hosting.declare('gitea');
    await hosting.load('/y');

    declared({
      host: { kind: 'gitea', origin: 'https://git.example.invalid', owner: 'ada', repo: 'notes' },
      detail: null,
      token: 'none',
      unplaced: null,
    });
    await placing;

    expect(hosting.view?.host?.origin).toBe(HOST.origin);
  });
});

describe('a sign-in or sign-out answering after another tab came to the front', () => {
  const OTHER = { kind: 'github', origin: 'https://github.com', owner: 'bob', repo: 'other' };

  for (const step of ['signIn', 'signOut'] as const) {
    it(`keeps the tab in front showing its own host after ${step}`, async () => {
      let answer: (view: unknown) => void = () => undefined;
      invoke.mockImplementation((name: string, args: { path?: string } = {}) => {
        if (name === 'hosting_status') {
          return Promise.resolve({ host: args.path === '/x' ? HOST : OTHER, detail: null, token: 'none', unplaced: null });
        }
        if (name === 'hosting_login' || name === 'hosting_logout') return new Promise((r) => (answer = r));
        return Promise.resolve([]);
      });
      const hosting = new HostingState();
      await hosting.load('/x');
      const asked = step === 'signIn' ? hosting.signIn('tok') : hosting.signOut();
      await hosting.load('/y');

      answer({ host: HOST, detail: null, token: step === 'signIn' ? 'own' : 'none', unplaced: null });
      await asked;

      expect(hosting.view?.host?.origin).toBe(OTHER.origin);
    });
  }
});

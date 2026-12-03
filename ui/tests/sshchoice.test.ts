import { describe, expect, it } from 'vitest';
import { choiceOf, everyRepository, keyInForm, sameKey } from '../src/app/sshchoice';
import type { SshConfig } from '../src/ipc/types';

const PINNED: SshConfig = {
  useAgent: false,
  privateKey: '/keys/app',
  publicKey: '',
  command: "ssh -F none -i '/keys/app' -o IdentitiesOnly=yes",
  credentialHelper: '',
};
const AGENT: SshConfig = { ...PINNED, useAgent: true, privateKey: '', command: '' };

const local = (over: Partial<{ privateKey: string | null; useAgent: boolean }> = {}) => ({
  privateKey: null,
  useAgent: false,
  publicKey: null,
  credentialHelper: null,
  ...over,
});

describe('the repository level’s three choices', () => {
  it('reads back what was saved', () => {
    expect(choiceOf(local())).toBe('inherit');
    expect(choiceOf(local({ useAgent: true }))).toBe('agent');
    expect(choiceOf(local({ privateKey: '/keys/here' }))).toBe('key');
    // The agent wins over a key named beside it, as it does when it is written.
    expect(choiceOf(local({ useAgent: true, privateKey: '/keys/here' }))).toBe('agent');
    expect(choiceOf(local({ privateKey: '' }))).toBe('inherit');
  });
});

describe('the key a test tries', () => {
  const form = (over: Partial<Parameters<typeof keyInForm>[0]>) => ({
    level: 'repo' as const,
    useAgent: false,
    choice: 'inherit' as const,
    privateKey: '',
    ...over,
  });

  it('is what the form holds, saved or not', () => {
    expect(keyInForm(form({ choice: 'key', privateKey: ' /keys/typed ' }), PINNED)).toEqual({
      kind: 'key',
      path: '/keys/typed',
    });
    expect(keyInForm(form({ choice: 'agent', privateKey: '/keys/typed' }), PINNED)).toEqual({
      kind: 'agent',
    });
  });

  it('is every repository’s when this one inherits', () => {
    expect(keyInForm(form({ choice: 'inherit' }), PINNED)).toEqual({
      kind: 'key',
      path: '/keys/app',
    });
    expect(keyInForm(form({ choice: 'inherit' }), AGENT)).toEqual({ kind: 'agent' });
  });

  it('follows the tick box at the app level', () => {
    expect(keyInForm(form({ level: 'app', useAgent: true, privateKey: '/k' }), PINNED)).toEqual({
      kind: 'agent',
    });
    expect(keyInForm(form({ level: 'app', useAgent: false, privateKey: '/k' }), AGENT)).toEqual({
      kind: 'key',
      path: '/k',
    });
  });

  it('is nothing when a key is asked for and none is named', () => {
    expect(keyInForm(form({ choice: 'key', privateKey: '  ' }), PINNED)).toBeNull();
    expect(keyInForm(form({ level: 'app', useAgent: false }), PINNED)).toBeNull();
  });
});

describe('whether two keys tried are the same', () => {
  it('compares a key by its path and the rest by kind', () => {
    expect(sameKey({ kind: 'key', path: '/k/bob' }, { kind: 'key', path: '/k/bob' })).toBe(true);
    expect(sameKey({ kind: 'key', path: '/k/bob' }, { kind: 'key', path: '/k/alice' })).toBe(false);
    expect(sameKey({ kind: 'agent' }, { kind: 'agent' })).toBe(true);
    expect(sameKey({ kind: 'agent' }, { kind: 'key', path: '/k/bob' })).toBe(false);
    expect(sameKey({ kind: 'asConfigured' }, { kind: 'agent' })).toBe(false);
  });
});

describe('what a form with no key chosen comes to', () => {
  it('names the app level key, the agent, or neither before it is read', () => {
    expect(everyRepository(PINNED)).toBe('What every repository uses: app');
    expect(everyRepository(AGENT)).toBe('What every repository uses: the ssh agent');
    expect(everyRepository(null)).toBe('What every repository uses');
  });
});

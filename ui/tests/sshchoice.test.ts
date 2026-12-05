import { describe, expect, it } from 'vitest';
import {
  appLevelNamed,
  choiceOf,
  everyRepository,
  keyInForm,
  keyOf,
  sameKey,
  signsInFrom,
} from '../src/app/sshchoice';
import type { SignsIn, SshConfig, SshOverrides } from '../src/ipc/types';

const PINNED: SshConfig = {
  useAgent: false,
  privateKey: '/keys/app',
  publicKey: '',
  command: "ssh -F none -i '/keys/app' -o IdentitiesOnly=yes",
  credentialHelper: '',
};
const AGENT: SshConfig = { ...PINNED, useAgent: true, privateKey: '', command: null };
// `core.sshCommand` set, to nothing: git runs it and fails.
const NOTHING_APP: SshConfig = { ...PINNED, useAgent: false, privateKey: '', command: '' };
const OWN_APP: SshConfig = { ...PINNED, useAgent: false, privateKey: '', command: 'ssh -p 2222' };

const local = (signsIn: SignsIn = { kind: 'inherit' }): SshOverrides => ({
  signsIn,
  publicKey: null,
  credentialHelper: null,
});
const OWN: SignsIn = { kind: 'command', command: 'ssh -o ServerAliveInterval=30' };

describe('the repository level’s choices', () => {
  it('reads back what was saved', () => {
    expect(choiceOf(local())).toBe('inherit');
    expect(choiceOf(local({ kind: 'agent' }))).toBe('agent');
    expect(choiceOf(local({ kind: 'key', path: '/keys/here' }))).toBe('key');
    expect(choiceOf(local(OWN))).toBe('command');
    expect(keyOf(local({ kind: 'key', path: '/keys/here' }))).toBe('/keys/here');
    expect(keyOf(local(OWN))).toBeNull();
  });

  it('saves a command of the user’s own as it was read, and the others as chosen', () => {
    expect(signsInFrom('command', '', OWN)).toEqual(OWN);
    expect(signsInFrom('agent', '/keys/typed', OWN)).toEqual({ kind: 'agent' });
    expect(signsInFrom('key', ' /keys/typed ', OWN)).toEqual({ kind: 'key', path: '/keys/typed' });
    expect(signsInFrom('inherit', '', OWN)).toEqual({ kind: 'inherit' });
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
  const none: SignsIn = { kind: 'inherit' };
  const PINNED_HERE: SignsIn = { kind: 'key', path: '/keys/here' };

  it('is what the form holds, saved or not', () => {
    expect(keyInForm(form({ choice: 'key', privateKey: ' /keys/typed ' }), PINNED, none)).toEqual({
      kind: 'key',
      path: '/keys/typed',
    });
    expect(keyInForm(form({ choice: 'agent', privateKey: '/keys/typed' }), PINNED, none)).toEqual({
      kind: 'agent',
    });
  });

  it('is the repository’s own command, not the agent, when that is what it runs', () => {
    expect(keyInForm(form({ choice: 'command' }), PINNED, OWN)).toEqual(OWN);
  });

  // The app level read for every repository is not what git runs in one an `includeIf` in it
  // names: the test ran a bare ssh where git ran the work key.
  it('is what git runs here when this one inherits as saved', () => {
    for (const app of [PINNED, AGENT, OWN_APP, NOTHING_APP]) {
      expect(keyInForm(form({ choice: 'inherit' }), app, none)).toEqual({ kind: 'asConfigured' });
    }
  });

  it('is every repository’s when the choice has just been changed to it', () => {
    expect(keyInForm(form({ choice: 'inherit' }), PINNED, PINNED_HERE)).toEqual({
      kind: 'key',
      path: '/keys/app',
    });
    expect(keyInForm(form({ choice: 'inherit' }), AGENT, PINNED_HERE)).toEqual({ kind: 'agent' });
    expect(keyInForm(form({ choice: 'inherit' }), OWN_APP, OWN)).toEqual({
      kind: 'command',
      command: 'ssh -p 2222',
    });
  });

  it('follows the tick box at the app level', () => {
    expect(keyInForm(form({ level: 'app', useAgent: true, privateKey: '/k' }), PINNED, none)).toEqual({
      kind: 'agent',
    });
    expect(keyInForm(form({ level: 'app', useAgent: false, privateKey: '/k' }), AGENT, none)).toEqual({
      kind: 'key',
      path: '/k',
    });
    expect(keyInForm(form({ level: 'app', useAgent: false }), OWN_APP, none)).toEqual({
      kind: 'command',
      command: 'ssh -p 2222',
    });
  });

  it('is every repository’s command when it is set to nothing, which fails as git would', () => {
    expect(keyInForm(form({ choice: 'inherit' }), NOTHING_APP, PINNED_HERE)).toEqual({
      kind: 'command',
      command: '',
    });
    expect(keyInForm(form({ level: 'app', useAgent: false }), NOTHING_APP, none)).toEqual({
      kind: 'command',
      command: '',
    });
  });

  it('is nothing when a key is asked for and none is named', () => {
    expect(keyInForm(form({ choice: 'key', privateKey: '  ' }), PINNED, none)).toBeNull();
    expect(keyInForm(form({ level: 'app', useAgent: false }), PINNED, none)).toBeNull();
  });
});

describe('what every repository uses, by name', () => {
  it('names a command of the user’s own rather than calling it the agent', () => {
    expect(appLevelNamed(OWN_APP)).toBe('ssh -p 2222');
    expect(appLevelNamed(AGENT)).toBe('the ssh agent');
    expect(appLevelNamed(PINNED)).toBe('app');
  });

  it('says a command set to nothing is one, not the agent', () => {
    expect(appLevelNamed(NOTHING_APP)).toBe('a command set to nothing, which git cannot run');
    expect(everyRepository(NOTHING_APP)).toBe(
      'What every repository uses: a command set to nothing, which git cannot run',
    );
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

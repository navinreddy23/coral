import type { KeyToTry, SignsIn, SshConfig, SshOverrides } from '../ipc/types';
import type { Level } from '../state/ssh.svelte';
import { baseName } from './path';

/**
 * What the repository level asks for: what every repository uses, the agent whatever that is,
 * one key, or a command of the user's own, which can be kept but not written from here.
 */
export type RepoChoice = SignsIn['kind'];

export function choiceOf(local: SshOverrides): RepoChoice {
  return local.signsIn.kind;
}

/** The key a repository or profile is pinned to, or null when it is not pinned to one. */
export function keyOf(overrides: SshOverrides): string | null {
  return overrides.signsIn.kind === 'key' ? overrides.signsIn.path : null;
}

/**
 * A command of the user's own at the app level, or null; Coral's pin and the agent are not.
 * Empty when it is set to nothing, which git runs, and fails on.
 */
export function ownCommand(config: SshConfig): string | null {
  return !config.useAgent && config.privateKey === '' ? config.command : null;
}

/** What the form's choice saves as. A command of the user's own goes back as it was read. */
export function signsInFrom(choice: RepoChoice, privateKey: string, read: SignsIn): SignsIn {
  switch (choice) {
    case 'inherit':
      return { kind: 'inherit' };
    case 'agent':
      return { kind: 'agent' };
    case 'key':
      return { kind: 'key', path: privateKey.trim() };
    case 'command':
      return read;
  }
}

/** The settings form, as far as which key it names. */
export type KeyForm = {
  level: Level;
  /** The app level's tick box. */
  useAgent: boolean;
  /** The repository level's choice. */
  choice: RepoChoice;
  privateKey: string;
};

/**
 * The key the form holds, as a test tries it: as it stands on screen, saved or not.
 *
 * Null when the form asks for a key and names none, which there is nothing to test with.
 */
export function keyInForm(form: KeyForm, global: SshConfig, local: SignsIn): KeyToTry | null {
  const path = form.privateKey.trim();
  const named: KeyToTry | null = path === '' ? null : { kind: 'key', path };
  const appLevel = (): KeyToTry => {
    const own = ownCommand(global);
    if (own !== null) return { kind: 'command', command: own };
    return global.useAgent || global.privateKey === ''
      ? { kind: 'agent' }
      : { kind: 'key', path: global.privateKey };
  };
  if (form.level === 'app') {
    if (form.useAgent) return { kind: 'agent' };
    return named ?? (ownCommand(global) === null ? null : appLevel());
  }
  switch (form.choice) {
    case 'agent':
      return { kind: 'agent' };
    case 'key':
      return named;
    case 'command':
      return local.kind === 'command' ? { kind: 'command', command: local.command } : null;
    case 'inherit':
      // Saved as it is, what git runs here, which an `includeIf` for this repository in the
      // app level's file decides; the app level read for every repository stands in only for
      // a choice not saved yet.
      return local.kind === 'inherit' ? { kind: 'asConfigured' } : appLevel();
  }
}

export function sameKey(a: KeyToTry, b: KeyToTry): boolean {
  if (a.kind === 'key' && b.kind === 'key') return a.path === b.path;
  if (a.kind === 'command' && b.kind === 'command') return a.command === b.command;
  return a.kind === b.kind;
}

/** The app level's key by name, or the agent; empty while it has not been read. */
export function appLevelNamed(global: SshConfig | null): string {
  if (global === null) return '';
  const own = ownCommand(global);
  if (own !== null) return own === '' ? 'a command set to nothing, which git cannot run' : own;
  return global.useAgent || global.privateKey === '' ? 'the ssh agent' : baseName(global.privateKey);
}

/**
 * What a form's empty key choice means: nothing written, so what every repository uses.
 *
 * Not "whatever the agent offers", which it is only while the app level pins no key.
 */
export function everyRepository(global: SshConfig | null): string {
  const named = appLevelNamed(global);
  return named === '' ? 'What every repository uses' : `What every repository uses: ${named}`;
}

import type { KeyToTry, SshConfig, SshOverrides } from '../ipc/types';
import type { Level } from '../state/ssh.svelte';

/**
 * What the repository level asks for: what every repository uses, the agent whatever that is,
 * or one key.
 */
export type RepoChoice = 'inherit' | 'agent' | 'key';

export function choiceOf(local: SshOverrides): RepoChoice {
  if (local.useAgent) return 'agent';
  return local.privateKey !== null && local.privateKey !== '' ? 'key' : 'inherit';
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
export function keyInForm(form: KeyForm, global: SshConfig): KeyToTry | null {
  const path = form.privateKey.trim();
  const named: KeyToTry | null = path === '' ? null : { kind: 'key', path };
  if (form.level === 'app') return form.useAgent ? { kind: 'agent' } : named;
  switch (form.choice) {
    case 'agent':
      return { kind: 'agent' };
    case 'key':
      return named;
    case 'inherit':
      return global.useAgent || global.privateKey === ''
        ? { kind: 'agent' }
        : { kind: 'key', path: global.privateKey };
  }
}

export function sameKey(a: KeyToTry, b: KeyToTry): boolean {
  if (a.kind === 'key' && b.kind === 'key') return a.path === b.path;
  return a.kind === b.kind;
}

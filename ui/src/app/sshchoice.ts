import type { SshOverrides } from '../ipc/types';

/**
 * What the repository level asks for: what every repository uses, the agent whatever that is,
 * or one key.
 */
export type RepoChoice = 'inherit' | 'agent' | 'key';

export function choiceOf(local: SshOverrides): RepoChoice {
  if (local.useAgent) return 'agent';
  return local.privateKey !== null && local.privateKey !== '' ? 'key' : 'inherit';
}

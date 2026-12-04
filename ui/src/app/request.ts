import type { Host } from '../ipc/commands';
import type { GitRef } from '../ipc/types';

/**
 * How a pull or merge request is quoted on its host. GitLab keeps `#` for issues and writes a
 * merge request as `!42`, so `#42` there names something else entirely.
 */
export function quoteRequest(kind: Host['kind'] | undefined, number: number): string {
  return `${kind === 'gitlab' || kind === 'azure' ? '!' : '#'}${number}`;
}

/**
 * Whether the remote, as last read, has the branch as it is here: what a request is opened
 * from. A push turned away and answered with a pull fetched the remote's branch, and its being
 * there was taken for the push having gone through.
 */
export function holdsBranch(refs: readonly GitRef[], remote: string, branch: string): boolean {
  const target = (name: string) => refs.find((r) => r.name === name)?.target;
  const here = target(`refs/heads/${branch}`);
  return here !== undefined && target(`refs/remotes/${remote}/${branch}`) === here;
}

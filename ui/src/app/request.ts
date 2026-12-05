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
 * Whether the remote, as last read, has every commit of the branch here: what a request is
 * opened from. A push turned away and answered with a pull fetched the remote's branch, and its
 * being there was taken for the push having gone through. Behind it is held, as git's count
 * against the branch it follows says, where a push would only be refused.
 */
export function holdsBranch(refs: readonly GitRef[], remote: string, branch: string): boolean {
  const here = refs.find((r) => r.name === `refs/heads/${branch}`);
  const there = refs.find((r) => r.name === `refs/remotes/${remote}/${branch}`)?.target;
  if (here === undefined || there === undefined) return false;
  return there === here.target || (here.upstream === `${remote}/${branch}` && here.ahead === 0);
}

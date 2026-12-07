import type { Action } from '../ipc/commands';

export type Push = Extract<Action, { kind: 'push' }>;

/**
 * A push of `branch` to the remote's branch of the same name, named at both ends.
 *
 * Named at one end, git picks the other (https://git-scm.com/docs/git-push, `<refspec>`): a
 * `remote.<name>.push` mapping sends it where the mapping says, forced with no lease where the
 * mapping has a `+`, and under `push.default=upstream` it goes to the branch's upstream, so
 * `feature` following `origin/main` fast-forwarded main. A branch name holds no colon, so
 * [`pushedBranch`] reads it back whole.
 */
export function branchPush(remote: string, branch: string, setUpstream: boolean): Push {
  const ref = `refs/heads/${branch}`;
  return {
    kind: 'push',
    remote,
    setUpstream,
    refspec: `${ref}:${ref}`,
    tags: false,
    forceWithLease: false,
    delete: false,
  };
}

/** The local branch a push's refspec sends. */
export function pushedBranch(refspec: string): string {
  const [source] = refspec.split(':');
  return (source ?? refspec).replace(/^refs\/heads\//u, '');
}

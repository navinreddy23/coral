import type { Choice } from './Ask.svelte';
import type { ForcePlan } from '../ipc/types';

/** Why a branch with a merge the remote has not seen is better pulled by merging. */
export const MERGE_KEPT =
  'This branch has a merge the remote has not seen. Rebasing would replay what it brought ' +
  'in as new commits and ask its conflicts again; merging keeps it.';

/**
 * Whether a force answers this refusal: the branch the plan read was turned away for being
 * behind, and there is a remote-tracking ref for the lease to stand on.
 *
 * Only git's exact line for it. "fetch first" means the remote has commits this clone has
 * never seen, which a lease read here cannot meet; a refusal at another destination is a push
 * git sent somewhere the plan would not. A remote that, as last fetched, had nothing the
 * branch lacks has moved since, or the push would have gone through: that lease is stale too.
 */
export function forceOffered(message: string, plan: ForcePlan | null): boolean {
  if (plan === null || plan.lease.expect === null || plan.replaces.kind === 'nothing') {
    return false;
  }
  const ref = `refs/heads/${plan.lease.branch}`;
  const line = `${ref} -> ${ref} [rejected] (non-fast-forward)`;
  return message.split('\n').some((l) => l.trim() === line);
}

function commits(n: number): string {
  return n === 1 ? 'the commit this branch had' : `the ${n} commits this branch had`;
}

/**
 * The question asked about a branch push git would not take.
 *
 * Forcing leads only for the toolbar's push of a branch whose replaced commits were all pushed
 * from here, by this identity, and replaced since: a branch rebased or amended after pushing,
 * where pulling would bring the old commits back beside their replacements. Even then no
 * choice is the Enter key's, so a key pressed to dismiss the dialog replaces nothing.
 */
export function branchRefusal(
  message: string,
  plan: ForcePlan | null,
  merged: boolean,
  fromToolbar: boolean,
): { detail: string; choices: Choice[] } {
  const offered = forceOffered(message, plan);
  const replaces = offered && plan !== null ? plan.replaces : null;
  const leads = fromToolbar && replaces?.kind === 'ownOnly';
  const pulls: Choice[] = [
    { id: 'rebase', label: 'Pull and rebase', primary: !leads && !merged },
    { id: 'merge', label: 'Pull and merge', primary: !leads && merged },
  ];
  if (merged) pulls.reverse();
  const force: Choice = { id: 'force', label: 'Force push', danger: true };

  const why =
    replaces?.kind === 'ownOnly' && leads
      ? `The remote still has ${commits(replaces.commits)} before it was rebased or amended ` +
        `here, pushed from here and by you. Forcing puts the branch as it is now in ` +
        `${replaces.commits === 1 ? 'its' : 'their'} place. Pulling would bring ` +
        `${replaces.commits === 1 ? 'the old one back beside its replacement' : 'the old ones back beside their replacements'}.`
      : 'The remote has commits this branch does not. Pulling brings them in and keeps them.' +
        (offered ? ' Forcing replaces them with what is here.' : '');
  const lease = offered
    ? ' git refuses the force if anything else reaches the remote branch after Coral read it.'
    : '';
  return {
    detail: `${message.trim()}\n\n${why}${lease}${merged ? `\n\n${MERGE_KEPT}` : ''}`,
    choices: leads ? [force, ...pulls] : offered ? [...pulls, force] : pulls,
  };
}

/** The question before a force asked for outright, from the push button's menu. */
export function forceQuestion(plan: ForcePlan): { title: string; detail: string } {
  const { remote, branch, expect } = plan.lease;
  const what =
    expect === null
      ? `The remote does not have ${branch}, as far as Coral last read it. It is created only ` +
        'if that is still so.'
      : plan.replaces.kind === 'ownOnly'
        ? `The remote branch is replaced by this one. It loses ${commits(plan.replaces.commits)} ` +
          'there, all pushed from here, by you, and replaced since.'
        : plan.replaces.kind === 'nothing'
          ? `As Coral last fetched it, the remote's ${branch} has nothing this branch does not, so ` +
            'a plain push would do as well.'
          : 'The remote branch is replaced by this one. Commits on it that are not here are lost ' +
            'to anyone who has not already fetched them.';
  return {
    title: `Force push ${branch} to ${remote}?`,
    detail:
      `${what} git refuses if the remote has moved since Coral read it, so this cannot ` +
      'overwrite a change it has not seen.',
  };
}

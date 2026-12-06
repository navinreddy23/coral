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

/**
 * Where a refused push came from, which decides what may lead and whether a pull reaches the
 * branch at all: a pull goes into the branch checked out, whichever branch was pushed.
 */
export type PushedFrom =
  | { kind: 'toolbar' }
  | { kind: 'checkedOut' }
  | { kind: 'elsewhere'; branch: string };

/**
 * The refs a push named that git turned away, read from its per-ref lines.
 *
 * `[remote rejected]` too: a hook said no, which neither a pull nor a force answers, but the
 * push still did not land.
 */
export function refusedRefs(message: string): string[] {
  return message.split('\n').flatMap((line) => {
    const said = /^\S+ -> (\S+) \[(?:remote )?rejected\]/u.exec(line.trim());
    return said?.[1] === undefined ? [] : [said[1]];
  });
}

/**
 * The refs git turned away because the remote has commits they lack, the one refusal a pull
 * answers. A hook's `[remote rejected]` is the remote's own reason, and a tag that already
 * exists is not behind anything: asking about either offered a pull that brought nothing.
 */
export function behindRefs(message: string): string[] {
  return message.split('\n').flatMap((line) => {
    const said = /^\S+ -> (\S+) \[rejected\] \((?:non-fast-forward|fetch first)\)$/u.exec(line.trim());
    return said?.[1] === undefined ? [] : [said[1]];
  });
}

/** A branch on a remote: `origin` and `main` for `origin/main`. */
export interface RemoteBranch {
  remote: string;
  branch: string;
}

/**
 * The pull that brings in what a refused push lacked, or null when no pull from here does.
 *
 * A pull goes into the branch checked out, from the named remote's branch of the same name. It
 * answers only a refusal of that branch. A push of every matching branch can be turned away for
 * another one, and a branch can follow one name and be pushed to another: the pull rebased it
 * onto its upstream and called the refusal settled. A toolbar plan is of git's own push, so when
 * there is one it says where the push went; with none, nothing here does, and a fork's branch
 * following `upstream` and pushed to `origin` was pulled from `upstream`, which brought nothing,
 * and the refusal called settled. The remote is named even when the branch follows that very
 * branch: a bare pull reads the upstream when it runs, and one set in a terminal since the
 * window read it was pulled instead. Nor does a pull answer a remote that pushes to a URL of
 * its own: it reads the other one. The branch is named too, so the pull is refused where
 * another is checked out by the time it runs.
 */
export function pullAnswering(
  message: string,
  plan: ForcePlan | null,
  from: PushedFrom,
  pushedTo: string | null,
  head: string | null,
  pullsWherePushed: (remote: string) => boolean,
): { remote: string; into: string } | null {
  if (from.kind === 'elsewhere' || head === null) return null;
  const behind = behindRefs(message);
  const turnedAway = (branch: string) => behind.includes(`refs/heads/${branch}`);
  if (from.kind === 'checkedOut' && pushedTo !== null) {
    return turnedAway(head) && pullsWherePushed(pushedTo) ? { remote: pushedTo, into: head } : null;
  }
  if (plan !== null) {
    const { remote, branch } = plan.lease;
    if (branch !== head || !turnedAway(branch) || !pullsWherePushed(remote)) return null;
    return { remote, into: branch };
  }
  return null;
}

function noLongerHas(n: number): string {
  return n === 1
    ? 'the commit this branch no longer has, pushed from here and by you'
    : `the ${n} commits this branch no longer has, all pushed from here and by you`;
}

/**
 * The question asked about a branch push git would not take.
 *
 * Forcing leads only for the toolbar's push of a branch whose replaced commits were all pushed
 * from here, by this identity, and replaced since: a branch rebased, amended or reset after
 * pushing, where pulling would bring the old commits back. Even then no choice is the Enter
 * key's, so a key pressed to dismiss the dialog replaces nothing. A branch that is not checked
 * out is offered no pull: one would go into the branch that is. Nor is one that no pull from
 * here answers, as [`pullAnswering`] reads it.
 */
export function branchRefusal(
  message: string,
  plan: ForcePlan | null,
  merged: boolean,
  from: PushedFrom,
  pullable: boolean,
): { detail: string; choices: Choice[] } {
  const offered = forceOffered(message, plan);
  const replaces = offered && plan !== null ? plan.replaces : null;
  const leads = from.kind === 'toolbar' && replaces?.kind === 'ownOnly';
  const pulls: Choice[] = [
    { id: 'rebase', label: 'Pull and rebase', primary: !leads && !merged },
    { id: 'merge', label: 'Pull and merge', primary: !leads && merged },
  ];
  if (merged) pulls.reverse();
  const force: Choice = { id: 'force', label: 'Force push', danger: true };
  const forcing = offered ? ' Forcing replaces them with what is here.' : '';

  const why =
    from.kind === 'elsewhere'
      ? `The remote has commits ${from.branch} does not. A pull brings them into the branch ` +
        `checked out, so check ${from.branch} out to pull them in.${forcing}`
      : !pullable
        ? `The remote has commits this branch does not, and a pull here would not bring them in.${forcing}`
        : replaces?.kind === 'ownOnly' && leads
        ? `The remote still has ${noLongerHas(replaces.commits)}: it was rebased, amended or ` +
          `reset since. Forcing puts the branch as it is now in ` +
          `${replaces.commits === 1 ? 'its place; pulling would bring it back' : 'their place; pulling would bring them back'}.`
        : `The remote has commits this branch does not. Pulling brings them in and keeps them.${forcing}`;
  const lease = offered
    ? ' git refuses the force if anything else reaches the remote branch after Coral read it.'
    : '';
  const kept = merged && from.kind !== 'elsewhere' ? `\n\n${MERGE_KEPT}` : '';
  const choices =
    from.kind === 'elsewhere' || !pullable
      ? offered
        ? [force]
        : []
      : leads
        ? [force, ...pulls]
        : offered
          ? [...pulls, force]
          : pulls;
  return { detail: `${message.trim()}\n\n${why}${lease}${kept}`, choices };
}

/** The question before a force asked for outright, from the push button's menu. */
export function forceQuestion(plan: ForcePlan): { title: string; detail: string } {
  const { remote, branch, expect } = plan.lease;
  const what =
    expect === null
      ? `The remote does not have ${branch}, as far as Coral last read it. It is created only ` +
        'if that is still so.'
      : plan.replaces.kind === 'ownOnly'
        ? `The remote branch is replaced by this one. It loses ${noLongerHas(plan.replaces.commits)}.`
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

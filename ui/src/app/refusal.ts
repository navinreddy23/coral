/** One way past a push the remote refused, as the question puts it. */
export interface WayOut {
  id: 'rebase' | 'merge' | 'force';
  label: string;
  primary: boolean;
}

export const MERGE_KEPT =
  'This branch has a merge the remote has not seen. Rebasing would replay what it brought ' +
  'in as new commits and ask its conflicts again; merging keeps it.';

/**
 * What a refused push of a branch says, and which way past it leads.
 *
 * `said` is git's refusal. `merged` is whether the branch has a merge the remote lacks, which a
 * rebase would flatten. `rewritten` is whether the branch was rebased, amended or reset after
 * it was pushed: then the remote's commits are the ones it replaced, and pulling them in put
 * the old versions back beside the new — a rebase pull asked the same conflicts again on top of
 * them. Forcing leads then, unless git says the remote has commits never fetched here, which
 * are somebody else's whatever this branch did.
 */
export function refusedBranch(
  said: string,
  merged: boolean,
  rewritten: boolean,
): { detail: string; choices: WayOut[] } {
  const replaced = rewritten && !/fetch first/iu.test(said);
  const force: WayOut = { id: 'force', label: 'Force push', primary: replaced };
  const rebase: WayOut = { id: 'rebase', label: 'Pull and rebase', primary: !replaced && !merged };
  const merge: WayOut = { id: 'merge', label: 'Pull and merge', primary: !replaced && merged };
  if (replaced) {
    return {
      detail:
        `${said.trim()}\n\n` +
        'This branch was rebased, amended or reset after it was pushed, and the remote still ' +
        'has the commits it replaced. Forcing puts what is here in their place, and git allows ' +
        'it only while nobody else has moved the branch since Coral last fetched it. Pulling ' +
        'would bring the replaced commits back beside the new ones.',
      choices: [force, rebase, merge],
    };
  }
  return {
    detail:
      `${said.trim()}\n\n` +
      'The remote has commits this branch does not. Pulling brings them in and keeps them. ' +
      'Forcing replaces them with what is here, and git allows it only while nobody else has ' +
      'moved the branch since Coral last fetched it.' +
      (merged ? `\n\n${MERGE_KEPT}` : ''),
    choices: merged ? [merge, rebase, force] : [rebase, merge, force],
  };
}

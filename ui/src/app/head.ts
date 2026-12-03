import type { Action } from '../ipc/commands';

/**
 * Whether an action moves HEAD, and the view with it.
 *
 * Leaving the view where it was after one is the commonest way to end up reading the branch
 * that was just left, or the commit a branch was just reset away from: "Reset master to
 * origin/master" left the selection on master's old commit, and the details beside it
 * described a commit the branch no longer had.
 */
export function movesHead(action: Action): boolean {
  return action.kind === 'checkout' || action.kind === 'reset';
}

import { describe, expect, it } from 'vitest';

import { refusedBranch } from '../src/app/refusal';

const rejected =
  'refs/heads/feature/settle-up -> refs/heads/feature/settle-up [rejected] (non-fast-forward)';
const fetchFirst =
  'refs/heads/feature/settle-up -> refs/heads/feature/settle-up [rejected] (fetch first)';

function primary(choices: { id: string; primary: boolean }[]): string[] {
  return choices.filter((c) => c.primary).map((c) => c.id);
}

describe('a refused push of a branch', () => {
  it('leads with a rebase pull when the remote has commits this branch lacks', () => {
    const asked = refusedBranch(fetchFirst, false, false);
    expect(primary(asked.choices)).toEqual(['rebase']);
    expect(asked.choices.map((c) => c.id)).toEqual(['rebase', 'merge', 'force']);
    expect(asked.detail).toContain('The remote has commits this branch does not.');
  });

  it('leads with a merge pull when a rebase would flatten a merge', () => {
    const asked = refusedBranch(rejected, true, false);
    expect(primary(asked.choices)).toEqual(['merge']);
    expect(asked.detail).toContain('merging keeps it');
  });

  /**
   * Rebased in the window, then pushed: the remote's commits were this branch's own, replaced.
   * The question said the remote had commits this branch did not, and led with a rebase pull,
   * which replayed them on top and stopped on the conflicts the rebase had just settled.
   */
  it('leads with forcing when the branch was rewritten after it was pushed', () => {
    const asked = refusedBranch(rejected, false, true);
    expect(primary(asked.choices)).toEqual(['force']);
    expect(asked.choices[0]?.id).toBe('force');
    expect(asked.detail).toContain('the commits it replaced');
    expect(asked.detail).not.toContain('The remote has commits this branch does not.');
  });

  it('never leads with forcing over commits that were never fetched here', () => {
    const asked = refusedBranch(fetchFirst, false, true);
    expect(primary(asked.choices)).toEqual(['rebase']);
  });
});

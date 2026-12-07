import { describe, expect, it } from 'vitest';
import { branchRefusal, forceOffered, forceQuestion, pullAnswering, refusedRefs } from '../src/app/refusal';

// Every remote pulls from where it pushes.
const SAME = (): boolean => true;
import type { ForcePlan } from '../src/ipc/types';

const BEHIND = 'refs/heads/feature -> refs/heads/feature [rejected] (non-fast-forward)';
const X = 'a'.repeat(40);
const TIP = 'b'.repeat(40);

function plan(replaces: ForcePlan['replaces'], expect: string | null = X): ForcePlan {
  return { lease: { remote: 'origin', branch: 'feature', expect, tip: TIP, urls: ['/srv/origin.git'] }, replaces };
}
const OWN = plan({ kind: 'ownOnly', commits: 2 });
const UNPROVEN = plan({ kind: 'unproven' });
const TOOLBAR = { kind: 'toolbar' } as const;
const CHECKED_OUT = { kind: 'checkedOut' } as const;

const ids = (r: { choices: { id: string }[] }) => r.choices.map((c) => c.id);
const primary = (r: { choices: { id: string; primary?: boolean }[] }) =>
  r.choices.filter((c) => c.primary === true).map((c) => c.id);

describe('forceOffered', () => {
  it('is offered for the branch the plan read, refused for being behind', () => {
    expect(forceOffered(BEHIND, OWN)).toBe(true);
    expect(forceOffered(BEHIND, UNPROVEN)).toBe(true);
  });

  it('is not offered without a plan, or without a remote-tracking ref to stand on', () => {
    expect(forceOffered(BEHIND, null)).toBe(false);
    expect(forceOffered(BEHIND, plan({ kind: 'unproven' }, null))).toBe(false);
  });

  it('is not offered when git refused the push for having nothing to compare with', () => {
    // "fetch first": the remote has commits this clone has never seen, so a lease read here
    // cannot be met. Forcing would only be refused again.
    expect(
      forceOffered('refs/heads/feature -> refs/heads/feature [rejected] (fetch first)', OWN),
    ).toBe(false);
  });

  it('is not offered when the remote, as last fetched, has nothing the branch lacks', () => {
    // Refused all the same, so the remote has moved past what was read: the lease is stale.
    expect(forceOffered(BEHIND, plan({ kind: 'nothing' }))).toBe(false);
  });

  it('is not offered when the refused destination is not the branch the plan would force', () => {
    // push.default=upstream sent feature to main: forcing feature would answer another refusal.
    const elsewhere = 'refs/heads/feature -> refs/heads/main [rejected] (non-fast-forward)';
    expect(forceOffered(elsewhere, OWN)).toBe(false);
    const other = 'refs/heads/feature-2 -> refs/heads/feature-2 [rejected] (non-fast-forward)';
    expect(forceOffered(other, OWN)).toBe(false);
  });
});

describe('branchRefusal', () => {
  it('leads with forcing, and lets no key choose, when only this clone pushed what it replaces', () => {
    const r = branchRefusal(BEHIND, OWN, false, TOOLBAR, true);
    expect(ids(r)).toEqual(['force', 'rebase', 'merge']);
    expect(primary(r)).toEqual([]);
    expect(r.choices[0]).toMatchObject({ danger: true });
    expect(r.detail).toContain('2 commits');
    expect(r.detail).toContain('rebased, amended or reset');
    expect(r.detail).toContain('pulling would bring them back');
  });

  it('says one commit as one, all the way through', () => {
    const { detail } = branchRefusal(BEHIND, plan({ kind: 'ownOnly', commits: 1 }), false, TOOLBAR, true);
    expect(detail).toContain('the commit this branch no longer has');
    expect(detail).toContain('pulling would bring it back');
    expect(detail).not.toMatch(/commits|all pushed|them/);
    expect(forceQuestion(plan({ kind: 'ownOnly', commits: 1 })).detail).not.toMatch(/commits|all pushed/);
  });

  it('leads with pulling when the commits it would replace are not shown to be this clones own', () => {
    const r = branchRefusal(BEHIND, UNPROVEN, false, TOOLBAR, true);
    expect(ids(r)).toEqual(['rebase', 'merge', 'force']);
    expect(primary(r)).toEqual(['rebase']);
  });

  it('leads with pulling from anywhere but the toolbar', () => {
    const r = branchRefusal(BEHIND, OWN, false, CHECKED_OUT, true);
    expect(ids(r)).toEqual(['rebase', 'merge', 'force']);
    expect(primary(r)).toEqual(['rebase']);
  });

  it('puts the merging pull first when the branch has a merge the remote has not seen', () => {
    const r = branchRefusal(BEHIND, UNPROVEN, true, TOOLBAR, true);
    expect(ids(r)).toEqual(['merge', 'rebase', 'force']);
    expect(primary(r)).toEqual(['merge']);
    expect(r.detail).toContain('merging keeps it');
  });

  it('offers no pull for a branch that is not checked out, which would pull into another', () => {
    const r = branchRefusal(BEHIND, UNPROVEN, false, { kind: 'elsewhere', branch: 'feature' }, true);
    expect(ids(r)).toEqual(['force']);
    expect(primary(r)).toEqual([]);
    expect(r.detail).toContain('check feature out');
    expect(branchRefusal(BEHIND, null, false, { kind: 'elsewhere', branch: 'feature' }, true).choices).toEqual([]);
  });

  it('offers no force when there is nothing it could stand on', () => {
    const r = branchRefusal(BEHIND, null, false, TOOLBAR, true);
    expect(ids(r)).toEqual(['rebase', 'merge']);
    expect(r.detail).not.toContain('Forcing');
  });
});

describe('refusedRefs', () => {
  it('names each destination git turned away, and nothing it took', () => {
    const said = [
      'refs/heads/master -> refs/heads/master [up to date]',
      'refs/tags/v1.0 -> refs/tags/v1.0 [rejected] (already exists)',
      'refs/heads/topic -> refs/heads/topic [remote rejected] (pre-receive hook declined)',
    ].join('\n');
    expect(refusedRefs(said)).toEqual(['refs/tags/v1.0', 'refs/heads/topic']);
    expect(refusedRefs(BEHIND)).toEqual(['refs/heads/feature']);
  });
});

describe('forceQuestion', () => {
  it('says how many of its own commits a force replaces, when that is all it replaces', () => {
    const q = forceQuestion(OWN);
    expect(q.title).toBe('Force push feature to origin?');
    expect(q.detail).toContain('2 commits');
  });

  it('warns that commits on the remote are lost when it cannot say whose they are', () => {
    expect(forceQuestion(UNPROVEN).detail).toContain('lost to anyone who has not already fetched');
  });

  it('loses nothing, when the remote has nothing the branch does not', () => {
    const { detail } = forceQuestion(plan({ kind: 'nothing' }));
    expect(detail).not.toContain('lost');
    expect(detail).toContain('nothing this branch does not');
  });

  it('says a branch the remote does not have is created only while it still does not', () => {
    expect(forceQuestion(plan({ kind: 'unproven' }, null)).detail).toContain('does not have');
  });
});

describe('pullAnswering', () => {
  const FEATURE = { remote: 'origin', branch: 'feature' };

  it('names the remote the push went to even when the branch follows it', () => {
    // A bare pull reads the upstream as it is when the pull runs: one set in the terminal since
    // the window read it, `git branch -u upstream/feature`, rebased onto that and took the
    // refusal down while the push was still turned away.
    expect(pullAnswering(BEHIND, OWN, TOOLBAR, null, 'feature', SAME)).toEqual({ remote: 'origin', into: 'feature' });
  });

  it('names the remote when the branch follows another name than the one it was pushed to', () => {
    // feature follows origin/main and goes to origin/feature: a bare pull rebased it onto main.
    const main = { remote: 'origin', branch: 'main' };
    expect(pullAnswering(BEHIND, OWN, TOOLBAR, null, 'feature', SAME)).toEqual({ remote: 'origin', into: 'feature' });
  });

  it('offers none when another branch the push sent was turned away', () => {
    // push.default=matching sent main and feature; main was refused, feature went through.
    const main = 'refs/heads/main -> refs/heads/main [rejected] (non-fast-forward)';
    expect(pullAnswering(main, OWN, TOOLBAR, null, 'feature', SAME)).toBeNull();
    expect(pullAnswering(main, null, TOOLBAR, null, 'feature', SAME)).toBeNull();
    expect(pullAnswering(main, OWN, CHECKED_OUT, 'origin', 'feature', SAME)).toBeNull();
  });

  it('with no plan, offers none: nothing says where the push went', () => {
    // A fork's branch following upstream and pushed to origin was pulled from upstream.
    expect(pullAnswering(BEHIND, null, TOOLBAR, null, 'feature', SAME)).toBeNull();
  });

  it('offers none from a remote that pushes somewhere other than it pulls from', () => {
    // origin fetches upstream and pushes to a fork: the pull brought nothing the fork had.
    const split = (remote: string): boolean => remote !== 'origin';
    expect(pullAnswering(BEHIND, null, CHECKED_OUT, 'origin', 'feature', split)).toBeNull();
    expect(pullAnswering(BEHIND, OWN, TOOLBAR, null, 'feature', split)).toBeNull();
    expect(pullAnswering(BEHIND, null, CHECKED_OUT, 'mine', 'feature', split)).toEqual({
      remote: 'mine',
      into: 'feature',
    });
  });

  it('offers none for a branch a hook turned away', () => {
    const declined = 'refs/heads/feature -> refs/heads/feature [remote rejected] (pre-receive hook declined)';
    expect(pullAnswering(declined, OWN, TOOLBAR, null, 'feature', SAME)).toBeNull();
  });

  it('pulls from the remote named for the branch checked out', () => {
    expect(pullAnswering(BEHIND, OWN, CHECKED_OUT, 'origin', 'feature', SAME)).toEqual({ remote: 'origin', into: 'feature' });
  });

  it('offers none for a branch that is not checked out, or with none checked out', () => {
    expect(pullAnswering(BEHIND, OWN, { kind: 'elsewhere', branch: 'feature' }, 'origin', 'main', SAME)).toBeNull();
    expect(pullAnswering(BEHIND, OWN, TOOLBAR, null, null, SAME)).toBeNull();
  });
});

describe('branchRefusal with no pull that answers it', () => {
  it('asks nothing when nothing answers it', () => {
    expect(branchRefusal(BEHIND, null, false, TOOLBAR, false).choices).toEqual([]);
  });

  it('offers the force alone, and says why there is no pull', () => {
    const r = branchRefusal(BEHIND, UNPROVEN, false, TOOLBAR, false);
    expect(ids(r)).toEqual(['force']);
    expect(r.detail).toContain('a pull here would not bring them in');
  });
});

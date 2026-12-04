import { describe, expect, it } from 'vitest';
import { holdsBranch, quoteRequest } from '../src/app/request';
import type { GitRef } from '../src/ipc/types';

describe('quoting a request number', () => {
  it('writes a merge request the way GitLab does, and a pull request the way GitHub does', () => {
    expect(quoteRequest('gitlab', 42)).toBe('!42');
    expect(quoteRequest('github', 42)).toBe('#42');
    expect(quoteRequest(undefined, 7)).toBe('#7');
  });
});

describe('whether the remote holds the branch a request opens from', () => {
  const at = (name: string, target: string): GitRef => ({
    name,
    short: name.replace(/^refs\/(heads|remotes)\//u, ''),
    kind: name.startsWith('refs/heads/')
      ? { kind: 'local_branch' }
      : { kind: 'remote_branch', remote: 'origin' },
    target,
    peeled: null,
    upstream: null,
    ahead: 0,
    behind: 0,
    gone: false,
  });
  const MINE = 'a'.repeat(40);
  const THEIRS = 'b'.repeat(40);

  it('holds it when the remote-tracking ref is where the branch is', () => {
    const refs = [at('refs/heads/feature', MINE), at('refs/remotes/origin/feature', MINE)];
    expect(holdsBranch(refs, 'origin', 'feature')).toBe(true);
  });

  it('does not when the remote has the name at another commit', () => {
    // A push refused and answered with a pull: the remote's branch is fetched now, and is
    // not this one.
    const refs = [at('refs/heads/feature', MINE), at('refs/remotes/origin/feature', THEIRS)];
    expect(holdsBranch(refs, 'origin', 'feature')).toBe(false);
  });

  it('does not when either side is missing', () => {
    expect(holdsBranch([at('refs/heads/feature', MINE)], 'origin', 'feature')).toBe(false);
    expect(holdsBranch([at('refs/remotes/origin/feature', MINE)], 'origin', 'feature')).toBe(false);
  });
});

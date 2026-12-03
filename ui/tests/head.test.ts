import { describe, expect, it } from 'vitest';
import { movesHead } from '../src/app/head';

describe('the actions the view follows HEAD after', () => {
  it('follows a checkout', () => {
    expect(movesHead({ kind: 'checkout', rev: 'main' })).toBe(true);
  });

  it('follows a reset of every kind, the one a branch is reset to its remote with among them', () => {
    for (const mode of ['soft', 'mixed', 'hard'] as const) {
      expect(movesHead({ kind: 'reset', rev: 'origin/master', mode })).toBe(true);
    }
  });

  it('stays put for one that leaves HEAD where it is', () => {
    expect(movesHead({ kind: 'fetch', remote: null })).toBe(false);
    expect(movesHead({ kind: 'tagCreate', name: 'v1', at: null, message: null })).toBe(false);
  });
});

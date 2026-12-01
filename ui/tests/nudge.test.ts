import { describe, expect, it } from 'vitest';

import { Nudge } from '../src/app/nudge';

describe('Nudge', () => {
  it('leaves alone a request made before it was there', () => {
    // A panel mounted again — the sidebar each time a tab is chosen, the staging panel each
    // time the working copy is — must not answer the last request ever made.
    const nudge = new Nudge(3);
    expect(nudge.fresh(3)).toBe(false);
  });

  it('answers a request made after it was there, once', () => {
    const nudge = new Nudge(3);
    expect(nudge.fresh(4)).toBe(true);
    expect(nudge.fresh(4)).toBe(false);
  });

  it('answers each later request', () => {
    const nudge = new Nudge(0);
    expect(nudge.fresh(1)).toBe(true);
    expect(nudge.fresh(2)).toBe(true);
    expect(nudge.fresh(2)).toBe(false);
  });
});

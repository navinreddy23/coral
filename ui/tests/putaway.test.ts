import { describe, expect, it } from 'vitest';
import { PutAway } from '../src/state/putaway';

function counted() {
  const told: string[] = [];
  return { away: new PutAway((path) => told.push(path)), told };
}

describe('a repository whose last known tab closed', () => {
  it('is put away at once where every tab left open is known', () => {
    const { away, told } = counted();
    away.lost('/repo', []);
    expect(away.count('/repo')).toBe(1);
    expect(told).toEqual(['/repo']);
  });

  it('was never put away when a tab open then turns out to show it', () => {
    // Through a link, on its `.git` folder or a subfolder: the push begun there lost its
    // question as the other tab closed.
    const { away, told } = counted();
    away.lost('/repo', ['/link/repo', '/other']);
    away.found('/link/repo', '/repo');
    expect(away.count('/repo')).toBe(0);
    expect(told).toEqual([]);
    away.found('/other', '/other');
    expect(away.count('/repo')).toBe(0);
  });

  it('is put away once every tab open turns out to show another', () => {
    const { away, told } = counted();
    away.lost('/repo', ['/a', '/b']);
    away.found('/a', '/a');
    expect(away.count('/repo')).toBe(0);
    away.found('/b', '/b');
    expect(away.count('/repo')).toBe(1);
    expect(told).toEqual(['/repo']);
  });

  it('is put away once the tabs it waited on close unseen', () => {
    const { away } = counted();
    away.lost('/repo', ['/a', '/b']);
    away.kept(new Set(['/b', '/c']));
    expect(away.count('/repo')).toBe(0);
    away.kept(new Set(['/c']));
    expect(away.count('/repo')).toBe(1);
  });

  it('is put away when opened again in a tab of its own first', () => {
    // A wait begun before the close then asks nothing in the tab reopened.
    const { away } = counted();
    away.lost('/repo', ['/a']);
    away.found('/repo', '/repo');
    expect(away.count('/repo')).toBe(1);
    away.found('/a', '/repo');
    expect(away.count('/repo')).toBe(1);
  });

  it('counts each time it is put away', () => {
    const { away } = counted();
    away.lost('/repo', []);
    away.lost('/repo', ['/a']);
    away.kept(new Set());
    expect(away.count('/repo')).toBe(2);
    expect(away.count('/other')).toBe(0);
  });
});

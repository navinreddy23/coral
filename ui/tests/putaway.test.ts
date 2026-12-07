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

  it('is put away once a tab it waited on turns out to show none', () => {
    // A tab on a folder gone shows no repository, and waited on, it never answered.
    const { away } = counted();
    away.lost('/repo', ['/gone']);
    away.found('/gone', null);
    expect(away.count('/repo')).toBe(1);
  });

  it('is settled at once while it waits on nothing', async () => {
    const { away } = counted();
    let settled = false;
    void away.settled('/repo').then(() => (settled = true));
    await Promise.resolve();
    expect(settled).toBe(true);
  });

  it('is settled when its wait ends, and counted by then', async () => {
    // A question asked meanwhile waits for this: asked at once, it went over another tab for a
    // repository that, the wait done, had been put away all along.
    for (const end of [
      (away: PutAway) => away.found('/a', '/a'),
      (away: PutAway) => away.kept(new Set()),
      (away: PutAway) => away.found('/a', '/repo'),
    ]) {
      const { away } = counted();
      away.lost('/repo', ['/a']);
      let count = -1;
      const settled = away.settled('/repo').then(() => (count = away.count('/repo')));
      await Promise.resolve();
      expect(count).toBe(-1);
      end(away);
      await settled;
      expect(count).toBe(away.count('/repo'));
    }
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

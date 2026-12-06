import { describe, expect, it } from 'vitest';

import { beside, elidePath, elideRef, nameFromUrl } from '../src/app/path';

describe('elidePath', () => {
  it('leaves a path that fits alone', () => {
    expect(elidePath('/home/dev/coral', 40)).toBe('/home/dev/coral');
  });

  it('keeps the leading slash where it belongs', () => {
    // `direction: rtl` draws `/home/x` as `home/x/`, which is the whole reason this exists.
    expect(elidePath('/home/dev/coral', 40).startsWith('/')).toBe(true);
  });

  it('drops whole segments from the front', () => {
    // Half a directory name identifies nothing.
    expect(elidePath('/home/dev/projects/coral/ui/src', 20)).toBe('…/coral/ui/src');
  });

  it('always keeps the last segment, which is what names the thing', () => {
    expect(elidePath('/a/b/c/d/e/file.rs', 12)).toContain('file.rs');
  });

  it('cuts into a last segment too long to keep whole', () => {
    const out = elidePath('/some/dir/an-extremely-long-file-name.rs', 14);
    expect(out.length).toBeLessThanOrEqual(14);
    expect(out.endsWith('name.rs')).toBe(true);
  });

  it('never returns more than it was asked for', () => {
    const path = '/home/dev/projects/coral/crates/coral-core/src/graph/lanes.rs';
    for (const max of [8, 12, 20, 30, 50]) {
      expect(elidePath(path, max).length, `max ${max}`).toBeLessThanOrEqual(max);
    }
  });

  it('handles a relative path and a bare name', () => {
    expect(elidePath('ui/src/app/App.svelte', 60)).toBe('ui/src/app/App.svelte');
    // A bare name with no room keeps its end, which is where a suffix lives.
    expect(elidePath('README', 3)).toBe('…ME');
  });
});

describe('elideRef', () => {
  it('leaves a name that fits alone', () => {
    expect(elideRef('main', 20)).toBe('main');
    expect(elideRef('origin/main', 20)).toBe('origin/main');
  });

  it('keeps the branch and the remote, dropping what is between them', () => {
    // Cut from the right, `origin/feature/audio-ringbuffer` becomes `origin/feature/audio-r…`,
    // which is every branch on that feature. This keeps the half that names exactly one.
    const short = elideRef('origin/feature/audio-ringbuffer', 26);
    expect(short).toBe('origin/…/audio-ringbuffer');
  });

  it('gives up the remote before it gives up the branch', () => {
    // One character narrower than the pair needs. The branch is what identifies the ref, so
    // it is the half that survives.
    expect(elideRef('origin/feature/audio-ringbuffer', 24)).toBe('…/audio-ringbuffer');
  });

  it('drops the remote too when even that will not fit', () => {
    const short = elideRef('someverylongremote/feature/audio-ringbuffer', 20);
    expect(short).toBe('…/audio-ringbuffer');
    expect(short.length).toBeLessThanOrEqual(20);
  });

  it('cuts a single long segment from the right, since it has no parts to drop', () => {
    const short = elideRef('averyveryverylongbranchnamewithnoslashes', 12);
    expect(short.length).toBeLessThanOrEqual(12);
    expect(short.endsWith('…')).toBe(true);
  });

  it('never returns more than it was asked for', () => {
    for (const name of [
      'origin/main',
      'origin/feature/a/b/c/d/e/audio',
      'v1.24.0-preview',
      'refs/remotes/upstream/release/2026.1',
    ]) {
      for (const max of [6, 10, 18, 24]) {
        expect(elideRef(name, max).length).toBeLessThanOrEqual(max);
      }
    }
  });
});

describe('a branch name whose own last segment is too long', () => {
  it('keeps the start of that segment, not the shared prefix', () => {
    // Cut from the right, `origin/bugfix/REAN2-6063-discard-triplog` reads
    // `origin/bugfix/REAN2-6…`, which every branch on that ticket shares. What identifies
    // one branch is the start of its own last segment.
    const short = elideRef('origin/bugfix/REAN2-6063-discard-unhandlable-triplog', 26);
    expect(short).toBe('…/REAN2-6063-discard-unha…');
    expect(short.length).toBeLessThanOrEqual(26);
  });

  it('still fits whatever it is given', () => {
    for (const max of [6, 8, 12, 22, 26, 40]) {
      const short = elideRef('origin/maintenance/code-savings-ddiv-dmul-removal', max);
      expect(short.length, `max ${max}: ${short}`).toBeLessThanOrEqual(max);
    }
  });
});

/**
 * A new working tree may not be made inside the repository it belongs to, so the repository
 * itself is the one place its picker must not start. Its parent is where people keep them.
 */
describe('the directory something sits in', () => {
  it('is the one above it', () => {
    expect(beside('/home/dev/journal')).toBe('/home/dev');
    expect(beside('/home/dev/journal/')).toBe('/home/dev');
  });

  it('is nothing at the root, and nothing without a path at all', () => {
    expect(beside('/journal')).toBeUndefined();
    expect(beside(undefined)).toBeUndefined();
  });
});

describe('the name at the end of a path', () => {
  it('reads a Windows path as well as a Unix one', async () => {
    const { baseName } = await import('../src/app/path');
    expect(baseName('/home/dev/.ssh/id_work')).toBe('id_work');
    // What a Windows file dialog returns; splitting on `/` alone showed the whole path.
    expect(baseName('C:\\Users\\Dev\\Documents\\keys\\work')).toBe('work');
    expect(baseName('C:/Users/Dev/keys/')).toBe('keys');
  });
});

describe('nameFromUrl', () => {
  it('is the last component of the URL, as git chooses it', () => {
    expect(nameFromUrl('https://github.com/owner/lib.git')).toBe('lib');
    expect(nameFromUrl('https://github.com/owner/lib')).toBe('lib');
    expect(nameFromUrl('ssh://git@host:2222/owner/lib.git')).toBe('lib');
  });

  it('treats the colon of a scp-style URL as a separator', () => {
    expect(nameFromUrl('git@github.com:owner/lib.git')).toBe('lib');
    expect(nameFromUrl('host:lib.git')).toBe('lib');
  });

  it('drops trailing slashes and a trailing .git directory', () => {
    expect(nameFromUrl('/srv/git/lib.git/')).toBe('lib');
    expect(nameFromUrl('/srv/git/lib/.git')).toBe('lib');
    expect(nameFromUrl('C:\\repos\\lib.git')).toBe('lib');
  });

  it('follows a relative URL to its last step', () => {
    expect(nameFromUrl('../lib.git')).toBe('lib');
  });

  it('drops the port after a host with no path, as git does', () => {
    expect(nameFromUrl('host:2222')).toBe('host');
    expect(nameFromUrl('/foo/bar:2222.git')).toBe('2222');
  });

  it('skips everything up to the last @ before the path', () => {
    expect(nameFromUrl('ssh://someone@host')).toBe('host');
    expect(nameFromUrl('ssh://a@b@host')).toBe('host');
  });

  it('turns control characters and runs of spaces into one space, as git does', () => {
    expect(nameFromUrl('/x/my  repo.git')).toBe('my repo');
    expect(nameFromUrl('/x/\ttab.git')).toBe('tab');
    expect(nameFromUrl('/x/a\u0001b.git')).toBe('a b');
  });

  it("takes off the end only git's own spaces, ASCII and without \\v or \\f", () => {
    expect(nameFromUrl('/x/nb.git\u00a0')).toBe('nb.git\u00a0');
    expect(nameFromUrl('/x/nel\u0085')).toBe('nel\u0085');
    expect(nameFromUrl('/x/sub/.git\u00a0')).toBe('.git\u00a0');
    expect(nameFromUrl('/x/x3.git\u000b')).toBe('x3.git');
    expect(nameFromUrl('/x/y.git\r\n')).toBe('y');
  });

  it('is empty for a last part after a colon, which git refuses', () => {
    expect(nameFromUrl('/path/a:')).toBe('');
  });

  it('is empty for nothing yet typed', () => {
    expect(nameFromUrl('')).toBe('');
    expect(nameFromUrl('   ')).toBe('');
  });
});

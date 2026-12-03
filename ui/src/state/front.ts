/**
 * The repository in front: the only one a per-repository store may fill itself from.
 *
 * Each store already dropped an answer that came back for a path other than the last one it
 * was asked about. That is not enough, because the last one asked wins: a load of the
 * repository being left that was still walking when a profile or a tab changed went on to ask
 * every store about that repository again, after the new one had been read, and the sidebar of
 * the repository in front then listed another repository's tags, branches and remotes. The
 * window says here which repository it is showing, and a store asked about any other path does
 * nothing.
 *
 * Ungoverned until the window first says: a store used on its own, as the tests use them, has
 * no front and takes whatever it is asked about.
 */

let governed = false;
/** The path the tab asked for, and the one the engine opened it as, which can differ. */
let wanted: string[] = [];

export const front = {
  /** Puts `path` in front, or nothing when it is empty: a profile being changed. */
  set(path: string): void {
    governed = true;
    wanted = path === '' ? [] : [path];
  },

  /** Adds the path the engine resolved the one in front to, when it is spelt differently. */
  alias(path: string): void {
    if (wanted.length > 0 && !wanted.includes(path)) wanted = [...wanted, path];
  },

  /** True when a store may load, or keep what it read, for `path`. */
  admits(path: string): boolean {
    return !governed || (path !== '' && wanted.includes(path));
  },

  /** Back to ungoverned. For tests, which share one module between cases. */
  reset(): void {
    governed = false;
    wanted = [];
  },
};

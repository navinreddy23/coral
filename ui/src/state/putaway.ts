/**
 * How many times each repository has been put away by the last tab showing it closing, as the
 * window counts it.
 *
 * A tab not yet shown this session is known only by the path it holds, and the repository
 * there only once it is shown: through a link, on its `.git` folder or a subfolder, a
 * repository still open in such a tab was counted put away as its other tab closed, and a push
 * begun there lost its question. So its going waits on those tabs: one shown as it, it never
 * went; every one shown as another, or none, or closed, it went. Opened again in a tab of its
 * own first, it went, which is how it was counted before. The window asks the engine what each
 * such tab holds at once, and a question for the repository waits until it is settled.
 */
export class PutAway {
  readonly #counts = new Map<string, number>();
  readonly #waiting = new Map<string, Set<string>>();
  readonly #settling = new Map<string, { done: Promise<void>; end: () => void }>();
  readonly #onAway: (path: string) => void;

  constructor(onAway: (path: string) => void) {
    this.#onAway = onAway;
  }

  count(path: string): number {
    return this.#counts.get(path) ?? 0;
  }

  /** The last tab known to show `path` closed, leaving open `unknown`, whose repositories are not known yet. */
  lost(path: string, unknown: string[]): void {
    if (unknown.length === 0) {
      this.#away(path);
      return;
    }
    const waiting = this.#waiting.get(path) ?? new Set<string>();
    for (const tab of unknown) waiting.add(tab);
    this.#waiting.set(path, waiting);
  }

  /** git found the repository a tab holding `tab` shows at `repo`, or none there. */
  found(tab: string, repo: string | null): void {
    for (const [path, waiting] of this.#waiting) {
      if (path === repo) {
        if (!waiting.has(tab)) this.#away(path);
        this.#end(path);
      } else if (waiting.delete(tab) && waiting.size === 0) {
        this.#away(path);
        this.#end(path);
      }
    }
  }

  /** Once `path` waits on no tab, put away or not. */
  settled(path: string): Promise<void> {
    if (!this.#waiting.has(path)) return Promise.resolve();
    let settling = this.#settling.get(path);
    if (settling === undefined) {
      let end = () => undefined as void;
      const done = new Promise<void>((resolve) => (end = resolve));
      settling = { done, end };
      this.#settling.set(path, settling);
    }
    return settling.done;
  }

  /** The tabs open now hold `open`. */
  kept(open: Set<string>): void {
    for (const [path, waiting] of this.#waiting) {
      for (const tab of waiting) if (!open.has(tab)) waiting.delete(tab);
      if (waiting.size === 0) {
        this.#away(path);
        this.#end(path);
      }
    }
  }

  #end(path: string): void {
    this.#waiting.delete(path);
    this.#settling.get(path)?.end();
    this.#settling.delete(path);
  }

  #away(path: string): void {
    this.#counts.set(path, this.count(path) + 1);
    this.#onAway(path);
  }
}

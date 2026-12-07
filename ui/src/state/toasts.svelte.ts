/** How a toast reads: what happened, and whether it needs attention. */
export type ToastKind = 'ok' | 'info' | 'warn' | 'error';

export interface Toast {
  id: number;
  kind: ToastKind;
  title: string;
  /** git's own words, when there are any. Shown under the title. */
  detail: string;
  /**
   * The repository it is about, or null for one about the window itself. A push left running
   * in one tab can fail after another is in front, and a warning waits to be dismissed.
   */
  repo: string | null;
}

/** How long each kind stays before dismissing itself, in milliseconds. */
const LIFETIME: Record<ToastKind, number> = {
  ok: 4000,
  info: 5000,
  // A failure has to survive looking away from the window, so it waits to be dismissed.
  warn: 0,
  error: 0,
};

/**
 * The notifications stacked in the corner.
 *
 * They stack rather than replace: a fetch of three remotes reports three times, and the second
 * answer overwriting the first would lose the one that failed.
 */
export class ToastsState {
  items = $state<Toast[]>([]);
  #next = 1;
  #timers = new Map<number, ReturnType<typeof setTimeout>>();

  /**
   * How many are shown at once. Older ones fall off the top rather than filling the window:
   * those that go by themselves first, since one that waits to be dismissed went unread, and
   * the newest too when it is the only one that would go by itself.
   */
  static readonly MAX = 5;

  push(kind: ToastKind, title: string, detail = '', repo: string | null = null): number {
    const id = this.#next++;
    const items = [...this.items, { id, kind, title, detail, repo }];
    while (items.length > ToastsState.MAX) {
      const passing = items.findIndex((t) => LIFETIME[t.kind] > 0);
      const [gone] = items.splice(passing === -1 ? 0 : passing, 1);
      if (gone !== undefined) this.#forget(gone.id);
    }
    this.items = items;

    const life = LIFETIME[kind];
    if (life > 0 && items.some((t) => t.id === id)) {
      this.#timers.set(
        id,
        setTimeout(() => this.dismiss(id), life),
      );
    }
    return id;
  }

  dismiss(id: number): void {
    this.#forget(id);
    this.items = this.items.filter((t) => t.id !== id);
  }

  #forget(id: number): void {
    const timer = this.#timers.get(id);
    if (timer !== undefined) {
      clearTimeout(timer);
      this.#timers.delete(id);
    }
  }

  clear(): void {
    for (const timer of this.#timers.values()) clearTimeout(timer);
    this.#timers.clear();
    this.items = [];
  }
}

/**
 * Reads an outcome git reported and decides what to say about it.
 *
 * "Already up to date" is the case worth naming: it is a success, but reporting it as one
 * indistinguishable from a pull that brought commits leaves the user unsure whether anything
 * happened.
 */
export function describe(
  what: string,
  message: string,
  conflicted: boolean,
  /** It stopped with nothing conflicted: a patch that did not apply, a rebase at an `edit`. */
  stopped = false,
): { kind: ToastKind; title: string; detail: string } {
  const text = message.trim();
  if (stopped && !conflicted) {
    // Called complete, in green, over git's error, for a patch that had not applied at all.
    // Here git's error lines are the reason, so only the hints go, and a stop git explains
    // with commands to type is said the way the merge tool beside it says it.
    return { kind: 'warn', title: `${what} stopped`, detail: withoutHints(plainly(text)) };
  }
  if (conflicted) {
    // A push that comes back rejected has not conflicted with anything: the branch moved on
    // the remote while this one was being written, and the answer is to fetch, not to resolve.
    // A lease refused as stale is the force doing its job: the remote moved after it was
    // read, perhaps while the question about it was open, and nothing was overwritten.
    if (/\(stale info\)/i.test(text)) {
      return {
        kind: 'warn',
        title: `${what} was refused`,
        detail:
          'The remote moved after Coral read it, so nothing there was replaced. Fetch to see ' +
          'what arrived, then push again.',
      };
    }
    const rejected = /\[rejected]|\[remote rejected]|non-fast-forward/i.test(text);
    if (rejected) return { kind: 'warn', title: `${what} was rejected`, detail: text };
    return { kind: 'warn', title: `${what} stopped on conflicts`, detail: whatIsLeftToSay(text) };
  }
  // git has two wordings for "nothing happened": merge and pull say "Already up to date.",
  // push says "Everything up-to-date". Both mean the same thing to the person reading it.
  if (/(?:already|everything) up[- ]to[- ]date/i.test(text)) {
    return { kind: 'info', title: `${what}: already up to date`, detail: '' };
  }
  // The engine's wording for a patch that was already there: git exits 0 for it and says
  // nothing that reads as "nothing happened".
  if (/^already applied: nothing changed/i.test(text)) {
    return { kind: 'info', title: `${what}: already applied`, detail: 'Nothing changed.' };
  }
  return { kind: 'ok', title: `${what} complete`, detail: text };
}

/**
 * What to say about an action that has finished.
 *
 * Undo and redo answer with a whole sentence — "undid commit" — where every other action
 * answers with a noun this completes. Put through the same wording they read "undid commit
 * complete".
 */
export function outcomeToast(
  action: string,
  what: string,
  message: string,
  conflicted: boolean,
  stopped = false,
): { kind: ToastKind; title: string; detail: string } {
  if (action === 'undo' || action === 'redo') {
    return { kind: 'ok', title: what, detail: '' };
  }
  // A verdict's news is where the search has got to, which the engine has put in a sentence;
  // "mark this commit bad complete" said only that a button had been pressed.
  if (action === 'bisectMark' && message !== '') {
    return { kind: 'ok', title: message, detail: '' };
  }
  return describe(what, message, conflicted, stopped);
}

/** git's account without the lines that tell somebody at a terminal which command to type. */
export function withoutHints(text: string): string {
  return text
    .split('\n')
    .filter((line) => !/^\s*hint:/iu.test(line))
    .join('\n')
    .trim();
}

/**
 * What is worth keeping from git's account of a stop on conflicts.
 *
 * The window answers a stop by opening the merge tool on the files that caused it, so the
 * toast beside it does not need `error: could not revert 02c9e47… Add a page about coffee` —
 * a failure reported where there was none, in git's words, restating the title above it. What
 * survives is what the title does not carry, which in practice is git's CONFLICT lines naming
 * the files.
 */
function whatIsLeftToSay(text: string): string {
  return text
    .split('\n')
    .filter((line) => !/^\s*(?:error|hint|fatal):/iu.test(line))
    .join('\n')
    .trim();
}

/**
 * A cherry-pick or revert whose change is already here ends up with nothing to record.
 *
 * git answers that with two commands to type — `git commit --allow-empty` to keep an empty
 * commit, or `--skip` to move on. This window has a button for the second, a button for
 * abandoning the whole thing, and no terminal in the way, so the advice names the one thing
 * the reader cannot do here and hides the two they can.
 */
export function plainly(message: string): string {
  if (/is now empty/iu.test(message)) {
    return (
      'There is nothing left to record: this change is already here. Skip commit moves past ' +
      'it, and Abort undoes the whole thing.'
    );
  }
  // A rebase at an `edit` the user asked for, where git's advice is two commands to type.
  const edit = /Stopped at ([0-9a-f]{4,})\.{3}\s+([^\n]*)\n\s*You can amend the commit now/u.exec(
    message,
  );
  if (edit !== null) {
    const [, oid = '', summary = ''] = edit;
    return (
      `Stopped at ${oid} ${summary.trim()}, as asked, so it can be changed. Commit with ` +
      '\u201cAmend the previous commit\u201d ticked to change it, or commit after it to add to ' +
      'it, then Continue.'
    );
  }
  return message;
}

/** True when the stop is one that continuing cannot answer. */
export function emptied(message: string): boolean {
  return /is now empty/iu.test(message);
}

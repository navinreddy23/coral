import { rebaseStart, rebaseTodo, type ActionOutcome } from '../ipc/commands';
import type { Step, Todo, TodoItem } from '../ipc/types';
import { messageOf } from '../ipc/error';

/**
 * An interactive rebase being composed.
 *
 * Nothing is started until the user says so: the list is built by reading the range, not by
 * beginning a rebase and reading the file git writes, so backing out costs nothing and leaves
 * no rebase to abort.
 */
export class RebaseState {
  /** The revision being rebased onto, or null when the picker is closed. */
  onto = $state<string | null>(null);
  items = $state<TodoItem[]>([]);
  loading = $state(false);
  error = $state<string | null>(null);
  /**
   * Whether `fixup!` and `squash!` commits are put under the commits they name, which is what
   * making one was for. On unless turned off; it only shows when the range holds one.
   */
  folded = $state(true);
  /** Whether the range holds a `fixup!` or `squash!` commit at all. */
  foldable = $state(false);

  #path = $state('');
  /** The repositories whose list is running, one entry a run. */
  #running = $state<string[]>([]);
  /**
   * Whether this picker's repository has a list running: another's running blocked closing
   * this one, Cancel and Escape doing nothing until it ended.
   */
  busy = $derived(this.#running.includes(this.#path));
  /**
   * Which read of the range is the current one. An older answer arriving after a newer one,
   * or after the picker closed, filled the list with another range's commits under the new
   * `onto`, and Start rebased with them.
   */
  #asked = 0;

  /** The repository the list was read from, which a stop it ends in belongs to. */
  get path(): string {
    return this.#path;
  }

  open = $derived(this.onto !== null);

  /**
   * Why the list would be refused, or null when it is ready to run.
   *
   * Whether a squash has anything to fold into is a question about the first commit git keeps,
   * not the first row: dropping the row above a squash leaves the squash first, and git stops
   * with "cannot 'squash' without a previous commit" — halfway in, with the branch detached and
   * a todo file to repair. Only the topmost row was ever checked.
   */
  whyNotReady = $derived.by(() => {
    const first = this.items.find((i) => i.step !== 'drop');
    if (first?.step === 'squash' || first?.step === 'fixup') {
      return 'The first commit kept has nothing above it to fold into.';
    }
    if (this.items.some((i) => i.step === 'reword' && (i.message ?? '').trim() === '')) {
      return 'A reworded commit needs a message.';
    }
    return null;
  });

  /** True when the list would be refused. */
  invalid = $derived(this.whyNotReady !== null);

  /** Commits that will survive, for the summary line. */
  remaining = $derived(this.items.filter((i) => i.step !== 'drop').length);

  async load(path: string, onto: string): Promise<void> {
    const asked = ++this.#asked;
    this.#path = path;
    this.onto = onto;
    this.items = [];
    this.error = null;
    this.loading = true;
    try {
      const todo = await rebaseTodo(path, onto, this.folded);
      if (asked !== this.#asked) return;
      this.items = todo.items;
      this.foldable = todo.items.some((i) => /^(?:fixup|squash)! /u.test(i.summary));
      if (todo.items.length === 0) this.error = `Nothing to rebase onto ${onto}.`;
    } catch (e) {
      if (asked === this.#asked) this.error = messageOf(e);
    } finally {
      if (asked === this.#asked) this.loading = false;
    }
  }

  /**
   * Closes the picker the user is done with, unless its list is running: closed then and opened
   * again, the list read mid-run stayed up once the run ended, offering to start it again.
   */
  dismiss(): void {
    if (!this.busy) this.close();
  }

  /**
   * Folds the fixups in or lays them out as plain picks again. The list is read afresh, so
   * any steps already chosen go back to what the range says.
   */
  async setFolded(on: boolean): Promise<void> {
    const onto = this.onto;
    // Not while the list is running: read again, it was another read than the run's, which
    // left the picker up when the run ended, offering to start the list again.
    if (this.busy || on === this.folded || onto === null) return;
    this.folded = on;
    await this.load(this.#path, onto);
  }

  close(): void {
    this.#asked += 1;
    this.loading = false;
    this.onto = null;
    this.folded = true;
    this.foldable = false;
    this.items = [];
    this.error = null;
  }

  setStep(index: number, step: Step): void {
    this.items = this.items.map((item, i) => {
      if (i !== index) return item;
      // A reword starts from the message it has, since it is usually an edit of it rather
      // than a replacement; anything else has no message to carry.
      const message =
        step === 'reword' ? (item.message ?? item.summary) : null;
      return { ...item, step, message };
    });
  }

  /** The replacement message for a reworded commit. */
  setMessage(index: number, message: string): void {
    this.items = this.items.map((item, i) => (i === index ? { ...item, message } : item));
  }

  /** Moves one commit, keeping the rest in order. */
  move(from: number, to: number): void {
    if (from === to || from < 0 || to < 0) return;
    if (from >= this.items.length || to >= this.items.length) return;
    const next = [...this.items];
    const [moved] = next.splice(from, 1);
    if (moved === undefined) return;
    next.splice(to, 0, moved);
    this.items = next;
  }

  /**
   * Starts the rebase. Returns how it went, or null when it did not start.
   *
   * Refuses a list git would fail partway through, which would leave a rebase to abort rather
   * than the branch where it was.
   */
  async start(): Promise<ActionOutcome | null> {
    const onto = this.onto;
    if (onto === null || this.invalid) return null;
    // Answered once the picker was closed and opened again, in another repository say, the
    // list up is that one's: closed, how it was arranged went with it.
    const asked = this.#asked;
    const path = this.#path;
    this.#running = [...this.#running, path];
    this.error = null;
    try {
      const todo: Todo = { items: this.items };
      const outcome = await rebaseStart(path, onto, todo);
      // One opened again in this repository while the list ran, after a tab switch closed it,
      // was read from commits the run has since rewritten: left up, it offered to rebase them
      // back, steps the user had dropped included.
      if (asked === this.#asked || this.#path === path) this.close();
      return outcome;
    } catch (e) {
      // Refused once the picker is another's, it is said by whoever asked, naming where: in the
      // picker up, it read as that repository's.
      if (asked !== this.#asked) throw e;
      this.error = messageOf(e);
      return null;
    } finally {
      const at = this.#running.indexOf(path);
      this.#running = this.#running.filter((_, i) => i !== at);
    }
  }
}

import type { WorktreeState } from './worktree.svelte';
import { recentAuthors } from '../ipc/commands';
import type { Person } from '../ipc/types';

/** `Name <email>`, which is the shape a `Co-authored-by` trailer takes. */
const NAMED = /^[^<>]+ <[^<>\s@]+@[^<>\s]+>$/u;

/**
 * The commit being written.
 *
 * Held here rather than inside the staging panel, for two reasons. The panel is unmounted the
 * moment the selection moves off the working copy, so a half-written message was lost by
 * clicking a commit to check what it said — which is exactly when somebody looks. And a
 * keyboard shortcut has to be able to reach it: Ctrl+Enter commits, and neither the shortcut
 * nor the window could see a field that lived inside the panel.
 */
export class CommitState {
  summary = $state('');
  description = $state('');
  /** Whether this replaces the last commit rather than adding one. */
  amend = $state(false);
  /** Others who wrote it, each as `Name <email>`. Cleared with the message, once committed. */
  coAuthors = $state<string[]>([]);
  /** Who has written here lately, offered as co-authors; read the first time it is wanted. */
  people = $state<Person[]>([]);
  #peopleOf: string | null = null;

  /** Reads who has written in `path` lately, once per repository. */
  async loadPeople(path: string): Promise<void> {
    if (this.#peopleOf === path) return;
    this.#peopleOf = path;
    try {
      this.people = await recentAuthors(path);
    } catch {
      // Nothing to offer is not a failure worth a word: a name can still be typed in full.
      this.people = [];
    }
  }

  /**
   * Adds a co-author from what was typed: `Name <email>` as it stands, or the name or address
   * of somebody who has written here lately. Answers whether anybody was added.
   */
  addCoAuthor(typed: string): boolean {
    const text = typed.trim();
    if (text === '') return false;
    const lower = text.toLowerCase();
    const known = this.people.find(
      (p) => p.email.toLowerCase() === lower || p.name.toLowerCase() === lower,
    );
    const who = NAMED.test(text) ? text : known ? `${known.name} <${known.email}>` : null;
    if (who === null || this.coAuthors.includes(who)) return false;
    this.coAuthors = [...this.coAuthors, who];
    return true;
  }

  removeCoAuthor(who: string): void {
    this.coAuthors = this.coAuthors.filter((w) => w !== who);
  }

  /**
   * The caret has been asked for in the summary field and the panel has not put it there yet.
   *
   * Pending until answered rather than a counter: a counter the panel compared with what it
   * had seen answered the last request ever made each time the panel appeared again, and a
   * counter it seeded on appearing missed the request that made it appear.
   */
  caretWanted = $state(false);

  /** Subject, blank line, body — which is the shape every git tool expects. */
  message = $derived(
    this.description.trim() === ''
      ? this.summary.trim()
      : `${this.summary.trim()}\n\n${this.description.trim()}`,
  );

  /**
   * The repository's commit template as a message, when it has one.
   *
   * Where the box starts instead of empty. As at git's own editor, a message left exactly as
   * the template is no message: a template like `[TICKET-] ` committed unread is the mistake
   * it exists to prevent.
   */
  #template = $state<string | null>(null);

  /** True while the box holds the template untouched, which is no message yet. */
  templated = $derived(this.#template !== null && this.message === this.#template);

  /** Nothing typed: empty, or only what the template put there. */
  get untouched(): boolean {
    return this.message === '' || this.templated;
  }

  /** Takes the repository's template, and starts the box from it if nothing is typed yet. */
  useTemplate(text: string | null): void {
    const wasUntouched = this.untouched;
    this.#template = text === null ? null : asMessage(text);
    if (wasUntouched) this.#blank();
  }

  /** Back to where a new message starts: the template, or nothing. */
  #blank(): void {
    this.#fill(this.#template ?? '');
  }

  #fill(message: string): void {
    const [summary, ...rest] = message.split('\n');
    this.summary = summary ?? '';
    this.description = rest.join('\n').trim();
  }

  /** Whether there is something to record. Amending needs no staged file; committing does. */
  ready(worktree: WorktreeState): boolean {
    return (
      this.summary.trim().length > 0 &&
      !this.templated &&
      (worktree.staged.length > 0 || this.amend) &&
      !worktree.busy
    );
  }

  /**
   * The message an amend was filled in with, so unticking can take back what it put there
   * without taking away anything the user typed on top of it.
   */
  #seeded: string | null = null;

  /** Fills the draft in from a commit's own message, which is where an amend starts. */
  seed(summary: string, body: string): void {
    this.summary = summary;
    this.description = body.trim();
    this.#seeded = this.message;
  }

  /**
   * Fills the draft in from the message git prepared for the next commit.
   *
   * Not [`seed`]: that message is put there by ticking amend and taken away by unticking it,
   * where this one is the starting point for a commit that is going to be made either way.
   */
  prepare(message: string): void {
    this.#fill(message);
    this.#prepared = this.message;
  }

  /**
   * Fills the draft in from git's prepared message, unless the box holds something of the
   * user's: it is empty, holds the template, or holds the message git prepared before this one
   * as git wrote it. That last one is git's, not the user's — an operation that stops at one
   * commit after another prepares each one's message in turn.
   */
  offer(message: string): void {
    const asPrepared = this.#prepared !== null && this.message === this.#prepared;
    if (this.untouched || asPrepared) this.prepare(message);
  }

  /**
   * Takes a prepared message back when the operation it belonged to is over.
   *
   * A merge finished from the conflict tool never passes through this panel, so nothing
   * cleared the draft and the box was left holding "Merge branch 'side'" over a commit that
   * had already been made. Left alone if it has been edited since: that is somebody's own
   * message now, whatever it started as.
   */
  withdraw(): void {
    if (this.#prepared !== null && this.message === this.#prepared) this.#blank();
    this.#prepared = null;
  }

  /** What `prepare` put there, so it can be told from something typed over it. */
  #prepared: string | null = null;

  /**
   * The message, when it was prepared by git and then edited here; null otherwise.
   *
   * What continuing a stopped operation should commit with. Unedited, git's own file already
   * says the same, and an empty box is not a message to send.
   */
  edited(): string | null {
    const message = this.message;
    if (this.#prepared === null || message === '' || message === this.#prepared) return null;
    return message;
  }

  /** Empties a seeded message again, unless it has been edited since it was put there. */
  unseed(): void {
    if (this.#seeded !== null && this.message === this.#seeded) this.#blank();
    this.#seeded = null;
  }

  focus(): void {
    this.caretWanted = true;
  }

  caretTaken(): void {
    this.caretWanted = false;
  }

  clear(): void {
    this.#blank();
    this.amend = false;
    this.coAuthors = [];
    this.#seeded = null;
    this.#prepared = null;
  }
}

/** A template's text in the shape `message` gives a draft, so the two can be compared. */
function asMessage(text: string): string {
  const [summary, ...rest] = text.split('\n');
  const body = rest.join('\n').trim();
  return body === '' ? (summary ?? '').trim() : `${(summary ?? '').trim()}\n\n${body}`;
}

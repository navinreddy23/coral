/**
 * A counter one part of the window bumps to ask another to do something once: put the caret
 * in a field, bring a section into view.
 *
 * It starts from the counter's value when the part answering it appears. Started from zero,
 * every panel mounted again answered the last request ever made: once the branch filter had
 * been asked for, each tab chosen afterwards put the caret in it, and once the commit message
 * had been, each look at the working copy did, so the keys meant for the graph or the file
 * list went into a text field.
 */
export class Nudge {
  #seen: number;

  constructor(now: number) {
    this.#seen = now;
  }

  /** Whether `now` is a request not answered yet, which this then counts as answered. */
  fresh(now: number): boolean {
    if (now === this.#seen) return false;
    this.#seen = now;
    return true;
  }
}

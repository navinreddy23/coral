import { repoRefs, repoSubmodules, type PlacedRef } from '../ipc/commands';
import type { Submodule } from '../ipc/types';
import { messageOf } from '../ipc/error';
import { front } from './front';

export type { PlacedRef };

/** Refs grouped the way the sidebar shows them. */
export interface RefGroups {
  local: PlacedRef[];
  remote: PlacedRef[];
  tags: PlacedRef[];
  stashes: PlacedRef[];
}

/**
 * The repository's refs, and which row each labels.
 *
 * Rows are resolved in Rust, where the store already holds a sorted index; doing it here would
 * mean shipping every object id to JavaScript to build a map.
 */
export class RefsState {
  all = $state<PlacedRef[]>([]);
  submodules = $state<Submodule[]>([]);
  error = $state<string | null>(null);

  groups = $derived<RefGroups>({
    local: this.all.filter((r) => r.kind.kind === 'local_branch'),
    remote: this.all.filter((r) => r.kind.kind === 'remote_branch'),
    tags: this.all.filter((r) => r.kind.kind === 'tag'),
    stashes: this.all.filter((r) => r.kind.kind === 'stash'),
  });

  /** Labels for each row, so the graph can look them up without scanning every ref. */
  byRow = $derived.by(() => {
    const map = new Map<number, PlacedRef[]>();
    for (const r of this.all) {
      if (r.row === null) continue;
      const at = map.get(r.row);
      if (at) at.push(r);
      else map.set(r.row, [r]);
    }
    return map;
  });

  /** Which repository is wanted, so an answer for the one being left can be dropped. */
  #path = '';

  async load(path: string): Promise<void> {
    if (!front.admits(path)) return;
    this.#path = path;
    this.error = null;
    try {
      const all = await repoRefs(path);
      if (this.#path !== path || !front.admits(path)) return;
      this.all = all;
    } catch (e) {
      if (this.#path !== path || !front.admits(path)) return;
      this.error = messageOf(e);
      this.all = [];
    }
    await this.loadSubmodules(path);
  }

  /**
   * Reads the submodules again, and nothing else.
   *
   * A separate read and a separate failure: a repository whose .gitmodules is unreadable should
   * still show its branches. Separate as well because whether one is cloned is a fact about the
   * working tree rather than the refs, so a `git submodule update --init` in a terminal moves no
   * ref and has to be noticed as a change to the files.
   */
  async loadSubmodules(path: string): Promise<void> {
    if (this.#path !== path || !front.admits(path)) return;
    try {
      const submodules = await repoSubmodules(path);
      if (this.#path !== path || !front.admits(path)) return;
      this.submodules = submodules;
    } catch {
      if (this.#path === path && front.admits(path)) this.submodules = [];
    }
  }

  /** Empties the panel, for a repository being left. */
  clear(): void {
    this.#path = '';
    this.all = [];
    this.submodules = [];
    this.error = null;
  }
}

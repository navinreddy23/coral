import { remoteEdit, remoteList, type RemoteEdit } from '../ipc/commands';
import type { Remote } from '../ipc/types';
import { messageOf } from '../ipc/error';
import { front } from './front';

/**
 * The repository's remotes.
 *
 * Every edit answers with the whole list, so nothing here applies a change locally and then
 * hopes it matches what git did.
 */
export class RemotesState {
  list = $state<Remote[]>([]);
  busy = $state(false);
  error = $state<string | null>(null);
  /**
   * Whether the list has been read at all.
   *
   * An empty list means two different things before and after that, and the panel has to tell
   * them apart: it opens on the add form when a repository has no remotes, and opened on it in
   * repositories that had two, because it decided before the answer arrived.
   */
  read = $state(false);
  #path = '';

  async load(path: string): Promise<void> {
    if (!front.admits(path)) return;
    this.#path = path;
    this.read = false;
    await this.#run(() => remoteList(path), path);
    if (this.#path === path) this.read = true;
  }

  /** The repository whose remotes these are. */
  get path(): string {
    return this.#path;
  }

  /**
   * Makes one edit, to the repository named, which an edit of several steps reads once: read
   * again for the next step, it was whichever repository was in front by then, and a URL meant
   * for this one's remote was written into another's.
   */
  async edit(edit: RemoteEdit, path = this.#path): Promise<boolean> {
    if (!path) return false;
    return this.#run(() => remoteEdit(path, edit), path);
  }

  /** True when the call succeeded, so a dialog knows whether to close. */
  async #run(action: () => Promise<Remote[]>, path: string): Promise<boolean> {
    this.busy = true;
    this.error = null;
    // Another repository's remotes, landing once that one has been left, would be edited and
    // pruned from this one's window.
    const current = () => this.#path === path && front.admits(path);
    try {
      const list = await action();
      if (current()) this.list = list;
      return true;
    } catch (e) {
      if (current()) this.error = messageOf(e);
      return false;
    } finally {
      this.busy = false;
    }
  }

  /** Empties the list, for a repository being left. */
  clear(): void {
    this.#path = '';
    this.list = [];
    this.read = false;
    this.error = null;
  }
}

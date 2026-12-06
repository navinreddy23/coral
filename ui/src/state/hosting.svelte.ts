import { messageOf } from '../ipc/error';
import { front } from './front';
import {
  hostingChecks,
  hostingDeclare,
  hostingIssue,
  hostingLogin,
  hostingLogout,
  hostingPullRequests,
  hostingStatus,
  type Checks,
  type HostView,
  type IssueView,
  type PullRequest,
} from '../ipc/commands';

/** How many proposals have their checks asked for: the ones a sidebar shows without scrolling. */
const CHECKED = 20;
/** How many of those asks are out at once, so twenty proposals are not twenty open requests. */
const AT_ONCE = 4;

/**
 * The hosting provider behind the repository's remote.
 *
 * Nothing here is on the graph's critical path and every failure degrades to plain git: a
 * repository whose remote is not GitHub or GitLab, or that has no token, simply shows no
 * section rather than an error the user cannot act on.
 */
export class HostingState {
  view = $state<HostView | null>(null);
  pullRequests = $state<PullRequest[]>([]);
  /** What each open proposal's checks came to, by number, as the answers arrive. */
  checks = $state<Record<number, Checks>>({});
  loading = $state(false);
  /** A refusal worth showing — an expired token, most often — as opposed to no host at all. */
  error = $state<string | null>(null);

  #path = '';
  #reading = 0;

  /** True once there is a host to talk to and a token to talk with. */
  available = $derived(this.view?.host != null && this.view.token !== 'none');

  /**
   * True when the token in use is the shared one rather than this profile's own.
   *
   * The window says so, because signing out of it signs every other profile out too.
   */
  shared = $derived(this.view?.token === 'shared');

  /**
   * One issue on the host, or null when it cannot be read: no token, a tracker switched off, a
   * number that names a pull request on a host that keeps the two apart.
   */
  async issue(number: number): Promise<IssueView | null> {
    if (!this.available || this.#path === '') return null;
    try {
      return await hostingIssue(this.#path, number);
    } catch {
      return null;
    }
  }

  /**
   * Says what kind of server the remote is on, for one that could not be told from its name,
   * and reads the host again as that kind.
   */
  async declare(
    kind: Exclude<HostView['host'], null>['kind'],
    asked: () => boolean = () => true,
  ): Promise<void> {
    const server = this.view?.unplaced;
    const path = this.#path;
    if (!server || path === '') return;
    const current = () => this.#path === path && asked();
    try {
      const view = await hostingDeclare(path, server, kind);
      // Kept for the server whichever tab is in front now, but shown only in its own: written
      // over another tab's view, that tab was offered this server's sign-in, and the token
      // given there was sent to its own host. Under another profile, the same repository's is
      // read again with that profile's token: the asking one's was shown as its own.
      if (!current()) {
        if (this.#path === path) await this.load(path);
        return;
      }
      this.view = view;
      this.error = null;
    } catch (e) {
      if (current()) this.error = messageOf(e);
      return;
    }
    if (this.available) await this.refresh();
  }

  async load(path: string): Promise<void> {
    if (!front.admits(path)) return;
    this.#path = path;
    this.error = null;
    this.pullRequests = [];
    const current = () => this.#path === path && front.admits(path);
    try {
      const view = await hostingStatus(path);
      if (!current()) return;
      this.view = view;
    } catch {
      // A repository with no remotes, or a keyring that cannot be reached. Neither is worth
      // interrupting the window for.
      if (current()) this.view = null;
      return;
    }
    if (this.available) await this.refresh();
  }

  /** Forgets the host, for a repository being left: its proposals are that repository's. */
  clear(): void {
    this.#path = '';
    this.#reading += 1;
    this.view = null;
    this.pullRequests = [];
    this.checks = {};
    this.loading = false;
    this.error = null;
  }

  async refresh(): Promise<void> {
    const path = this.#path;
    if (!path) return;
    const current = () => this.#path === path && front.admits(path);
    this.loading = true;
    this.error = null;
    try {
      const found = await hostingPullRequests(path);
      if (!current()) return;
      this.pullRequests = found;
    } catch (e) {
      if (!current()) return;
      this.error = messageOf(e);
      this.pullRequests = [];
    } finally {
      if (this.#path === path) this.loading = false;
    }
    void this.readChecks(path, this.pullRequests);
  }

  /**
   * Asks for the checks on each open proposal, a few at a time.
   *
   * After the list rather than with it: a host slow to answer for twenty commits must not keep
   * the proposals themselves off the screen. A proposal whose checks cannot be read just shows
   * none; the list already says whether the host is reachable.
   */
  async readChecks(path: string, proposals: PullRequest[]): Promise<void> {
    // Each reading is its own: a refresh after a push starts another while the first is still
    // out, and the first's late answer is about a commit that is no longer the tip.
    const reading = ++this.#reading;
    const current = () => reading === this.#reading && path === this.#path;
    this.checks = {};
    const queue = proposals
      .filter((p) => (p.state === 'open' || p.state === 'draft') && p.headSha !== '')
      .slice(0, CHECKED);
    const next = async (): Promise<void> => {
      const pr = queue.shift();
      if (pr === undefined || !current()) return;
      try {
        const found = await hostingChecks(path, pr.number, pr.headSha);
        if (current()) this.checks = { ...this.checks, [pr.number]: found };
      } catch {
        // Nothing to show for this one.
      }
      await next();
    };
    await Promise.all(Array.from({ length: AT_ONCE }, next));
  }

  /**
   * Stores a token for the profile at the window. Never touches the shared one.
   *
   * `asked` says whether the window is still where it was asked: the same repository may be
   * in front under another profile by the answer, which the token is not that profile's.
   */
  async signIn(tokenValue: string, asked: () => boolean = () => true): Promise<void> {
    const path = this.#path;
    // Stored for this repository's server whichever tab is in front by the answer, and shown
    // only in its own: written over another tab's view, that tab named this server, and its
    // Sign out then dropped its own token.
    const current = () => this.#path === path && front.admits(path) && asked();
    this.error = null;
    try {
      const view = await hostingLogin(path, tokenValue);
      if (!current()) return;
      this.view = view;
      if (this.available) await this.refresh();
    } catch (e) {
      if (current()) this.error = messageOf(e);
    }
  }

  async signOut(asked: () => boolean = () => true): Promise<void> {
    // The last failure was about the token being forgotten. Left up, the panel reported a
    // rejection of a token that is no longer there.
    this.error = null;
    const path = this.#path;
    const current = () => this.#path === path && front.admits(path) && asked();
    try {
      const view = await hostingLogout(path);
      if (!current()) return;
      this.view = view;
      this.pullRequests = [];
    } catch (e) {
      if (current()) this.error = messageOf(e);
    }
  }
}

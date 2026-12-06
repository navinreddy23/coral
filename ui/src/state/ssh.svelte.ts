import {
  pickSshKey,
  sshDirectory,
  sshGenerate,
  sshKeyAt,
  sshKeys,
  sshPublicKey,
  sshRead,
  sshReadApp,
  sshSetApp,
  sshSetRepo,
  sshTest,
} from '../ipc/commands';
import type { KeyToTry, SshConfig, SshKey, SshOverrides, SshScopes, SshTest } from '../ipc/types';
import { neverTrust, retryAfterTrust, type AskTrust } from './hosttrust';
import { messageOf } from '../ipc/error';
import { front } from './front';

/** Which level the settings screen is editing. */
export type Level = 'app' | 'repo';

/** What choosing a key file came to: the key, or why that file cannot be one. */
export type KeyChoice = { key: SshKey } | { error: string };

/** Keys chosen from outside `~/.ssh`, so every list offers them again after a restart. */
const CHOSEN = 'coral.ssh.chosen';

function remembered(): string[] {
  try {
    const parsed: unknown = JSON.parse(localStorage.getItem(CHOSEN) ?? '[]');
    return Array.isArray(parsed) ? parsed.filter((p): p is string => typeof p === 'string') : [];
  } catch {
    return [];
  }
}

function remember(paths: string[]): void {
  try {
    localStorage.setItem(CHOSEN, JSON.stringify(paths));
  } catch {
    // Storage refused: the key still works, it is only not offered again after a restart.
  }
}

/**
 * How git reaches an ssh server, for the open repository.
 *
 * Two levels, for the same reason signing has two: a key belongs to a repository rather than
 * to a person, and the same user pushes to work with a company key and to their own account
 * with another. The app level is the default and a repository overrides what it needs to.
 */
export class SshState {
  scopes = $state<SshScopes | null>(null);
  keys = $state<SshKey[]>([]);
  level = $state<Level>('repo');
  busy = $state(false);
  error = $state<string | null>(null);
  /** What the last successful action did, so the screen can confirm it. */
  done = $state<string | null>(null);
  /** The app level, which a clone or a repository made under a profile starts on. */
  app = $state<SshConfig | null>(null);

  /** The last test's result, a remote each; null until one has run. */
  tested = $state<SshTest[] | null>(null);
  /** The key that result is for. */
  testedWith = $state<KeyToTry | null>(null);
  testing = $state(false);

  #path = '';
  /**
   * How many times the repository has been left. A test begun before the latest asks nothing:
   * taken up again under another profile, the old test's host question was asked there and
   * trusting it ran the old profile's key test again.
   */
  #left = 0;
  /**
   * How many times each repository has been put away by the last tab showing it closing while
   * others stayed open: reopened, the old test's host question was asked over it.
   */
  #closed = new Map<string, number>();
  #askTrust: AskTrust;

  /** The repository read, which a save writes to. */
  get path(): string {
    return this.#path;
  }

  /** `askTrust` is put to the user when a test meets a host ssh has not seen. */
  constructor(askTrust: AskTrust = neverTrust) {
    this.#askTrust = askTrust;
  }

  /** What git will actually do here. */
  effective = $derived<SshConfig | null>(this.scopes?.effective ?? null);

  /** True when this repository sets nothing and simply follows the app level. */
  inheriting = $derived.by(() => {
    const local = this.scopes?.local;
    if (!local) return true;
    return (
      local.signsIn.kind === 'inherit' && local.publicKey === null && local.credentialHelper === null
    );
  });

  async load(path: string): Promise<void> {
    if (!front.admits(path)) return;
    // A result says what a key did against one repository's remotes, and no other's; a
    // confirmation is of something done to one repository.
    if (path !== this.#path) {
      // The form is seeded from these, and Save writes it to the path: kept until the new
      // repository's arrived, the last one's choice was saved into it.
      this.scopes = null;
      this.tested = null;
      this.testedWith = null;
      this.done = null;
      // Waiting on another repository's test or save, which keeps nothing here waiting.
      this.testing = false;
      this.busy = false;
    }
    this.#path = path;
    this.error = null;
    const current = () => this.#path === path && front.admits(path);
    try {
      const scopes = await sshRead(path);
      if (!current()) return;
      this.scopes = scopes;
      this.app = scopes.global;
    } catch (e) {
      if (!current()) return;
      this.error = messageOf(e);
    }
    await this.loadKeys();
  }

  /** Forgets the settings read, for a repository being left: saving writes to the open one. */
  clear(): void {
    this.#left += 1;
    this.#path = '';
    this.scopes = null;
    this.error = null;
    this.done = null;
    this.tested = null;
    this.testedWith = null;
    this.testing = false;
  }

  /** A repository put away by the last tab to show it closing while others stay open. */
  closedAway(path: string): void {
    this.#closed.set(path, (this.#closed.get(path) ?? 0) + 1);
  }

  /**
   * Tries `key` against every remote of the open repository, without saving anything.
   *
   * A host ssh has not seen is asked about, as a fetch asks, and the test runs again once it
   * is trusted.
   */
  async test(key: KeyToTry): Promise<void> {
    const path = this.#path;
    if (path === '' || !front.admits(path)) return;
    const left = this.#left;
    const closed = this.#closed.get(path) ?? 0;
    const current = () =>
      this.#left === left &&
      (this.#closed.get(path) ?? 0) === closed &&
      this.#path === path &&
      front.admits(path);
    this.testing = true;
    this.error = null;
    this.tested = null;
    try {
      let got: SshTest[];
      try {
        got = await sshTest(path, null, key);
      } catch (e) {
        const ask: AskTrust = async (asked) => current() && (await this.#askTrust(asked));
        got = await retryAfterTrust(e, () => sshTest(path, null, key), ask);
      }
      if (current()) {
        this.tested = got;
        this.testedWith = key;
      }
    } catch (e) {
      if (current()) this.error = messageOf(e);
    } finally {
      if (current()) this.testing = false;
    }
  }

  /** The app level, for a form that has no repository to read it through. */
  async loadApp(): Promise<void> {
    try {
      this.app = await sshReadApp();
    } catch {
      // Unread, the forms say "what every repository uses" without naming it.
    }
  }

  /**
   * The keys on this machine, which do not belong to any repository.
   *
   * Separate from [`load`](#load) because the clone form needs them before there is a
   * repository to read settings from.
   */
  async loadKeys(): Promise<void> {
    try {
      await this.#relist();
    } catch (e) {
      this.error = messageOf(e);
    }
  }

  #listingsAsked = 0;
  #listingShown = 0;

  // A listing reads the keys remembered as it starts: one browsed to while it ran is kept from
  // the list before it, where it was dropped, and an older listing answering last is not shown.
  async #relist(): Promise<void> {
    const asked = ++this.#listingsAsked;
    const found = await this.#withChosen(await sshKeys());
    if (asked < this.#listingShown) return;
    this.#listingShown = asked;
    const listed = new Set(found.map((k) => k.path));
    const chosen = new Set(remembered());
    const browsed = this.keys.filter((k) => chosen.has(k.path) && !listed.has(k.path));
    this.keys = [...found, ...browsed];
  }

  /**
   * The keys in `~/.ssh` and then the ones chosen from elsewhere that are still there.
   *
   * A chosen key that has gone, a USB stick unplugged or a file deleted, is quietly forgotten
   * rather than listed as a choice that would fail.
   */
  async #withChosen(found: SshKey[]): Promise<SshKey[]> {
    const listed = new Set(found.map((k) => k.path));
    const gone: string[] = [];
    const extra: SshKey[] = [];
    for (const path of remembered()) {
      if (listed.has(path)) continue;
      try {
        extra.push(await sshKeyAt(path));
        listed.add(path);
      } catch {
        gone.push(path);
      }
    }
    // Only what was found gone: one browsed to while this ran was remembered meanwhile.
    if (gone.length > 0) remember(remembered().filter((p) => !gone.includes(p)));
    return [...found, ...extra];
  }

  /**
   * Asks for a private key file anywhere on disk and lists it.
   *
   * Null when the picker was closed without a choice.
   */
  async chooseFile(): Promise<KeyChoice | null> {
    let startIn: string | undefined;
    try {
      startIn = await sshDirectory();
    } catch {
      startIn = undefined;
    }
    const path = await pickSshKey(startIn);
    return path === null ? null : this.adopt(path);
  }

  /** Lists a key chosen by path, and remembers it when it lives outside `~/.ssh`. */
  async adopt(path: string): Promise<KeyChoice> {
    let key: SshKey;
    try {
      key = await sshKeyAt(path);
    } catch (e) {
      return { error: messageOf(e) };
    }
    if (!this.keys.some((k) => k.path === key.path)) {
      this.keys = [...this.keys, key];
      remember([...remembered().filter((p) => p !== key.path), key.path]);
    }
    return { key };
  }

  /**
   * Saves the form, which was filled from what was read: a setting changed in a terminal since
   * and left alone in the form stays as it now is.
   */
  async saveApp(config: SshConfig): Promise<void> {
    const read = this.scopes?.global ?? null;
    await this.#run(() => sshSetApp(this.#path, config, read), 'App-level ssh settings saved');
  }

  async saveRepo(overrides: SshOverrides, read = this.scopes?.local ?? null): Promise<void> {
    await this.#run(
      () => sshSetRepo(this.#path, overrides, read),
      'This repository’s ssh settings saved',
    );
  }

  /** Clears every override, so the repository follows the app level again. */
  async inherit(): Promise<void> {
    await this.saveRepo(
      { signsIn: { kind: 'inherit' }, publicKey: null, credentialHelper: null },
      null,
    );
  }

  /** Creates a key pair and lists it. Does not select it: that is a separate decision. */
  async generate(name: string, comment: string, passphrase: string): Promise<SshKey | null> {
    this.busy = true;
    this.error = null;
    this.done = null;
    try {
      const key = await sshGenerate(name, comment, passphrase);
      await this.#relist();
      this.done = `Created ${key.path}`;
      return key;
    } catch (e) {
      this.error = messageOf(e);
      return null;
    } finally {
      this.busy = false;
    }
  }

  /** The public key's own text, which is what a host asks to be pasted in. */
  async readPublic(path: string): Promise<string> {
    try {
      return await sshPublicKey(path);
    } catch (e) {
      this.error = messageOf(e);
      return '';
    }
  }

  /**
   * Saves, and shows what came back only while the repository it was saved for is still the
   * one open: another's settings shown here would be saved into this one with the next Save.
   */
  async #run(action: () => Promise<SshScopes>, said: string): Promise<void> {
    if (this.scopes === null) return;
    const path = this.#path;
    const current = () => this.#path === path && front.admits(path);
    this.busy = true;
    this.error = null;
    this.done = null;
    try {
      const scopes = await action();
      this.app = scopes.global;
      if (!current()) return;
      this.scopes = scopes;
      this.done = said;
    } catch (e) {
      if (current()) this.error = messageOf(e);
    } finally {
      if (current()) this.busy = false;
    }
  }
}

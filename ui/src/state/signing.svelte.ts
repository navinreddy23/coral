import {
  signingGenerate,
  signingKeys,
  signingRead,
  signingSetApp,
  signingSetRepo,
} from '../ipc/commands';
import { messageOf } from '../ipc/error';
import { front } from './front';
import type {
  SigningConfig,
  SigningFormat,
  SigningKey,
  SigningOverrides,
  SigningScopes,
} from '../ipc/types';

/**
 * What a repository's form overrides: each field changed from what the form was filled with,
 * and each left alone as the repository has it now, an override or none. Sent whole, a field
 * shown from another level was written over this one, and an include signing the repository,
 * which the app level cannot see, was turned off by a save of the tags box.
 */
export function repoOverrides(
  own: SigningOverrides,
  filled: SigningConfig,
  draft: SigningConfig,
): SigningOverrides {
  const changed = (field: keyof SigningConfig) => draft[field] !== filled[field];
  return {
    format: changed('format') ? draft.format : own.format,
    program: changed('program') ? named(draft.program) : own.program,
    key: changed('key') ? named(draft.key) : own.key,
    signCommits: changed('signCommits') ? draft.signCommits : own.signCommits,
    signTags: changed('signTags') ? draft.signTags : own.signTags,
  };
}

/**
 * What a repository's form is filled with: what the repository sets itself, and what applies
 * there for the rest. The format is the one git signs with, and the program that format's:
 * where the working tree's own `config.worktree` sets another format than the repository's
 * file, the form showed the file's, with the program and keys of the one in force, and a key
 * generated or picked there was saved for a format git did not use.
 */
export function repoForm(scopes: SigningScopes): SigningConfig {
  const { local, effective } = scopes;
  return {
    format: effective.format,
    program: local.program ?? scopes.effectivePrograms[effective.format],
    key: local.key ?? effective.key,
    signCommits: local.signCommits ?? effective.signCommits,
    signTags: local.signTags ?? effective.signTags,
  };
}

/** A repository's override as the form's field reads: empty is none. */
function named(value: string): string | null {
  return value === '' ? null : value;
}

/** Which level the settings screen is editing. */
export type Level = 'app' | 'repo';

/**
 * Commit signing for the open repository.
 *
 * Two levels, because a key belongs to a repository rather than to a person: the same user
 * signs work commits with a company key and their own with another. The app level is a
 * default every repository inherits, and a repository overrides what it needs to.
 */
export class SigningState {
  scopes = $state<SigningScopes | null>(null);
  keys = $state<SigningKey[]>([]);
  /** Which level the screen is editing. */
  level = $state<Level>('repo');
  loadingKeys = $state(false);
  busy = $state(false);
  error = $state<string | null>(null);
  /** What the last successful action did, so the screen can confirm it. */
  done = $state<string | null>(null);

  #path = '';
  /** Which listing of keys is the latest: an older one answering last replaced its list. */
  #keysAsked = 0;
  /** What the keys shown were listed for: kept while another was listed, they could be saved. */
  #listedFor = '';
  /** What the last listing that failed said, to tell its error from a save's. */
  #listingFailed: string | null = null;

  /** What git will actually do here. */
  effective = $derived<SigningConfig | null>(this.scopes?.effective ?? null);

  /** True when this repository sets nothing and simply follows the app level. */
  inheriting = $derived.by(() => {
    const local = this.scopes?.local;
    if (!local) return true;
    return (
      local.format === null &&
      local.program === null &&
      local.key === null &&
      local.signCommits === null &&
      local.signTags === null
    );
  });

  async load(path: string): Promise<void> {
    if (!front.admits(path)) return;
    // A confirmation is of something done to one repository, and a save under way is too.
    if (path !== this.#path) {
      // The form is seeded from these, and Save writes it to the path: kept until the new
      // repository's arrived, the last one's choice was saved into it.
      this.scopes = null;
      this.done = null;
      this.busy = false;
      this.loadingKeys = false;
    }
    this.#path = path;
    this.error = null;
    const current = () => this.#path === path && front.admits(path);
    try {
      const scopes = await signingRead(path);
      if (!current()) return;
      this.scopes = scopes;
      await this.refreshKeys(this.#shownAt(scopes), current);
    } catch (e) {
      if (current()) this.error = message(e);
    }
  }

  /**
   * Edits the other level, with the keys its form's format and program can see: left with the
   * repository's, the app level's OpenPGP form offered ssh keys, and saving one handed gpg a
   * path for every repository.
   */
  async edit(level: Level): Promise<void> {
    if (level === this.level) return;
    this.level = level;
    if (this.scopes !== null) await this.refreshKeys(this.#shownAt(this.scopes));
  }

  /** What the form at the level being edited is filled with, as far as listing keys goes. */
  #shownAt(scopes: SigningScopes): SigningConfig {
    return this.level === 'app' ? scopes.global : scopes.effective;
  }

  /**
   * The program a form switched to `format` shows: that format's own at the level edited, since
   * git keeps one per format.
   */
  programFor(format: SigningFormat): string {
    const programs =
      this.level === 'app' ? this.scopes?.globalPrograms : this.scopes?.effectivePrograms;
    return programs?.[format] ?? '';
  }

  /**
   * The program the form filled as `filled` shows for `format`: what it was filled with for that
   * format, and that format's own for another. Compared with the one in force, the repository's
   * own program, shown where something read after its file sets another, was taken for one
   * typed, and a switch alone saved it as the next format's.
   */
  programShown(format: SigningFormat, filled: SigningConfig): string {
    return format === filled.format ? filled.program : this.programFor(format);
  }

  /** Which form is up, so an answer meant for one lands in no other. */
  formOf(): string {
    return `${this.level}\n${this.#path}`;
  }

  /** Forgets the settings read, for a repository being left: saving writes to the open one. */
  clear(): void {
    this.#path = '';
    this.scopes = null;
    this.error = null;
    this.done = null;
    this.loadingKeys = false;
  }

  /**
   * Re-reads the keys a signing program can see.
   *
   * With the format and program the form is showing when it passes them: picking SSH has to
   * list SSH keys before anything is saved, and it listed the saved format's keys instead.
   */
  async refreshKeys(
    config: Pick<SigningConfig, 'format' | 'program'> | null = this.scopes?.effective ?? null,
    asked: (() => boolean) | null = null,
  ): Promise<void> {
    if (!config) return;
    // Asked for by hand, as by a load, for the repository whose pane asked: a list that came
    // back once another was showing put one repository's keys in the other's form.
    const path = this.#path;
    const here = asked ?? (() => this.#path === path);
    // And only the latest: a slow gpg answering after ssh was picked filled the ssh form with
    // gpg fingerprints, and cleared "listing" while ssh was still being asked.
    const asking = ++this.#keysAsked;
    const current = () => asking === this.#keysAsked && here();
    // Another repository's, level's or format's keys were offered, and could be saved, until
    // this list came back.
    const listing = `${path}\n${config.format}\n${config.program}`;
    if (listing !== this.#listedFor) {
      this.keys = [];
      this.#listedFor = listing;
    }
    this.loadingKeys = true;
    try {
      const keys = await signingKeys(config.format, config.program);
      if (current()) {
        this.keys = keys;
        // Another listing's failure, of a program the form no longer shows.
        if (this.error !== null && this.error === this.#listingFailed) this.error = null;
      }
    } catch (e) {
      // A missing or misnamed program is the usual cause, and it is worth saying so rather
      // than showing an empty list that looks like "you have no keys".
      if (current()) {
        this.error = this.#listingFailed = message(e);
        this.keys = [];
      }
    } finally {
      if (current()) this.loadingKeys = false;
    }
  }

  /**
   * Saves the app-level defaults: what the form changed from what it was filled with, so a
   * setting changed in a terminal since and left alone here stays as it now is.
   */
  async saveApp(config: SigningConfig, read = this.scopes?.global ?? null): Promise<void> {
    await this.#run('Saved for every repository', () => signingSetApp(this.#path, config, read));
  }

  /**
   * Saves the form at the level it shows, filled as `filled` and edited to `draft`.
   *
   * After a format switch the field shows that format's own program, and the program is
   * compared with that: compared with the old format's, a program emptied, or typed as the old
   * one's, was taken for one left alone, and "Saved" was said over the old one. One left as
   * shown goes as read, which the core takes for no change: sent as shown, a program the
   * repository inherits for that format became an override of its own.
   */
  async save(filled: SigningConfig, draft: SigningConfig): Promise<void> {
    const shown = this.programFor(draft.format);
    const switched = draft.format !== filled.format;
    const changed = switched && draft.program !== shown;
    const sent = switched && !changed ? { ...draft, program: filled.program } : draft;
    if (this.level === 'app') {
      const read = this.scopes?.global ?? null;
      await this.saveApp(sent, changed && read !== null ? { ...read, program: shown } : read);
    } else if (this.scopes !== null) {
      const local = this.scopes.local;
      const overrides = repoOverrides(local, filled, sent);
      await this.saveRepo(
        changed ? { ...overrides, program: named(draft.program) } : overrides,
        draft.format,
        changed ? { ...local, program: named(shown) } : local,
      );
    }
  }

  /** Saves what this repository overrides, as `saveApp` does. A null field clears that override. */
  async saveRepo(
    overrides: SigningOverrides,
    shown: SigningFormat,
    read = this.scopes?.local ?? null,
  ): Promise<void> {
    await this.#run('Saved for this repository', () =>
      signingSetRepo(this.#path, overrides, read, shown),
    );
  }

  /** Drops every override so the repository follows the app level again. */
  async inherit(): Promise<void> {
    await this.saveRepo(
      {
        format: null,
        program: null,
        key: null,
        signCommits: null,
        signTags: null,
      },
      this.scopes?.effective.format ?? 'openpgp',
      null,
    );
  }

  /** Creates a key and selects it at the level being edited. */
  async generate(program: string, passphrase: string): Promise<void> {
    if (this.scopes === null) return;
    // Read once: a tab changed while the key was being made set it in the other repository.
    const path = this.#path;
    const level = this.level;
    const current = () => this.#path === path && front.admits(path);
    this.busy = true;
    this.error = null;
    this.done = null;
    try {
      const key = await signingGenerate(path, program, passphrase);
      // The level as it is now, not as the pane read it: another window may have changed it
      // since. The app level, not this repository's own overrides, which are not what every
      // other one inherits. And openpgp, which the key is: named under an ssh or x509 format,
      // git hands it to a program that cannot use it. With the program that made it, whose
      // keyring has it: the one stored was the old format's, op-ssh-sign say, and it went
      // into gpg.openpgp.program.
      const now = await signingRead(path);
      // The program is compared with openpgp's own at that level, which the form showed: with
      // the old format's, one emptied was left in place, and one inherited was set here.
      if (level === 'app') {
        await signingSetApp(
          path,
          { ...now.global, format: 'openpgp', program, key: key.id },
          { ...now.global, program: now.globalPrograms.openpgp },
        );
      } else {
        const local = now.local ?? emptyOverrides();
        const switching = now.effective.format !== 'openpgp';
        const keeps = now.effectivePrograms.openpgp === program;
        await signingSetRepo(
          path,
          {
            ...local,
            format: switching ? 'openpgp' : local.format,
            program: keeps ? local.program : program === '' ? null : program,
            key: key.id,
          },
          local,
          'openpgp',
        );
      }
      const read = await signingRead(path);
      if (!current()) return;
      this.scopes = read;
      // Under the format of the form shown now, read after the key was set: listed before it
      // changed, the new key read as one the program could not see, and listed for the level
      // the key was made at, the other level's form was offered its keys. Only while this is
      // still the repository it was made in.
      await this.refreshKeys(this.#shownAt(read), current);
      if (!current()) return;
      this.done = `Created ${key.label} and set it as the signing key`;
    } catch (e) {
      if (current()) this.error = message(e);
    } finally {
      if (current()) this.busy = false;
    }
  }

  /** Saves, and shows what came back only while the repository saved for is still open. */
  async #run(what: string, action: () => Promise<SigningScopes>): Promise<void> {
    if (this.scopes === null) return;
    const path = this.#path;
    const current = () => this.#path === path && front.admits(path);
    this.busy = true;
    this.error = null;
    this.done = null;
    try {
      const scopes = await action();
      if (!current()) return;
      this.scopes = scopes;
      this.done = what;
      // The form is filled again from what was saved, and the list was of the form before: the
      // repository's own format after an inherit, or a format picked while the save answered.
      // Refused, the form still shows the format picked, and its list stays.
      await this.refreshKeys(this.#shownAt(scopes), current);
    } catch (e) {
      if (current()) this.error = message(e);
    } finally {
      if (current()) this.busy = false;
    }
  }
}

function emptyOverrides(): SigningOverrides {
  return { format: null, program: null, key: null, signCommits: null, signTags: null };
}

function message(e: unknown): string {
  return messageOf(e);
}

/** The program git uses for a format when none is configured. */
export function defaultProgram(format: SigningFormat): string {
  return format === 'ssh' ? 'ssh-keygen' : format === 'x509' ? 'gpgsm' : 'gpg';
}

<script lang="ts">
  import { t } from '../state/locale.svelte';
  import { copyText } from './clipboard';
  import type { SshState } from '../state/ssh.svelte';
  import { baseName } from './path';
  import {
    appLevelNamed,
    choiceOf,
    keyInForm,
    keyOf,
    ownCommand,
    sameKey,
    signsInFrom,
    type RepoChoice,
  } from './sshchoice';
  import { offers, passed, verdictText } from './sshtest';

  const { ssh, onCopied }: {
    ssh: SshState;
    /** Says whether the clipboard took it, since the button cannot tell on its own. */
    onCopied: (ok: boolean, what: string) => void;
  } = $props();

  /**
   * The form, seeded from whichever level is being edited.
   *
   * Held separately from the loaded settings so a half-typed path is not written on every
   * keystroke, and so leaving the screen without saving changes nothing. The app level chooses
   * between the agent and the key below (`useAgent`); the repository level has a third choice,
   * whatever every repository uses (`choice`).
   */
  let useAgent = $state(true);
  let choice = $state<RepoChoice>('inherit');
  let privateKey = $state('');
  let publicKey = $state('');
  let helper = $state('');
  let seeded = $state('');
  /** Why the key in the field cannot be used, or that ssh will refuse it, or null. */
  let problem = $state<string | null>(null);

  /**
   * Reseeds when the level or the loaded settings change, and not otherwise.
   *
   * Keyed on what was seeded from rather than run on every read: an effect that copied the
   * loaded values back into the form on each change would undo the user's typing.
   */
  $effect(() => {
    const scopes = ssh.scopes;
    // Gone while another repository is read. Forgotten, or that one reading the same as
    // this one would keep what was typed here, and Save would write it there.
    if (!scopes) {
      seeded = '';
      return;
    }
    const key = `${ssh.level}:${JSON.stringify(scopes)}`;
    if (key === seeded) return;
    seeded = key;
    // What was wrong with the other level's key says nothing about this one.
    problem = null;

    if (ssh.level === 'app') {
      useAgent = scopes.global.useAgent;
      privateKey = scopes.global.privateKey;
      publicKey = scopes.global.publicKey;
      helper = scopes.global.credentialHelper;
    } else {
      const local = scopes.local;
      choice = choiceOf(local);
      privateKey = keyOf(local) ?? '';
      publicKey = local.publicKey ?? '';
      helper = local.credentialHelper ?? '';
    }
  });

  /**
   * Checks a key typed by hand before git is pointed at it.
   *
   * A path with a typo is otherwise written into the config without complaint and only shows
   * up later, as a push that fails with ssh's "no such identity".
   */
  async function checked(): Promise<boolean> {
    problem = null;
    const typed = privateKey.trim();
    if (ssh.level === 'repo' && choice === 'key' && typed === '') {
      problem = 'Choose the key this repository signs in with, or another of the choices above.';
      return false;
    }
    if (!keyNamed || typed === '') return true;
    const got = await ssh.adopt(typed);
    if ('error' in got) {
      problem = got.error;
      return false;
    }
    if (got.key.tooOpen) problem = refusedBySsh(got.key.path);
    return true;
  }

  function refusedBySsh(path: string): string {
    return `Other users can read ${baseName(path)}, so ssh will refuse it. Run chmod 600 on it first.`;
  }

  /**
   * Which form is up, the level and the repository: a key made or chosen for one, answering once
   * another repository's or level's was up, went into that one, and its next Save wrote it.
   */
  function formOf(): string {
    return `${ssh.level}\n${ssh.path}`;
  }

  async function browse() {
    const of = formOf();
    const got = await ssh.chooseFile();
    if (got === null || formOf() !== of) return;
    if ('error' in got) {
      problem = got.error;
      return;
    }
    choose(got.key.path);
  }

  async function save() {
    // The repository the form is of, noted before the key is checked: a check outlasting a
    // change of tab saved one repository's choice into the next, its pinned key replaced.
    const of = ssh.path;
    if (!(await checked()) || ssh.path !== of) return;
    if (ssh.level === 'app') {
      await ssh.saveApp({
        useAgent,
        privateKey: useAgent ? '' : privateKey.trim(),
        publicKey: publicKey.trim(),
        // Sent back as read, so a command of the user's own that the form left alone stays.
        command: ssh.scopes?.global.command ?? null,
        credentialHelper: helper.trim(),
      });
      return;
    }
    // An empty field at the repository level means "inherit", which is a different state from
    // an empty value; that difference is what lets an override be cleared.
    await ssh.saveRepo({
      signsIn: signsInFrom(choice, privateKey, ssh.scopes?.local.signsIn ?? { kind: 'inherit' }),
      publicKey: publicKey.trim() || null,
      credentialHelper: helper.trim() || null,
    });
  }

  /** Picking a listed key fills both halves, which is what people actually want. */
  function choose(path: string) {
    const found = ssh.keys.find((k) => k.path === path);
    if (!found) return;
    privateKey = found.path;
    publicKey = found.publicPath ?? '';
    useAgent = false;
    choice = 'key';
    problem = found.tooOpen ? refusedBySsh(found.path) : null;
  }

  async function copyPublic() {
    const text = await ssh.readPublic(publicKey);
    if (text === '') {
      onCopied(false, 'no public key to copy');
      return;
    }
    onCopied(await copyText(text), 'public key');
  }

  let newName = $state('id_coral');
  let newComment = $state('');
  let newPassphrase = $state('');
  let generating = $state(false);

  async function generate() {
    const of = formOf();
    const key = await ssh.generate(newName.trim(), newComment.trim(), newPassphrase);
    if (key) {
      if (formOf() === of) choose(key.path);
      generating = false;
      newPassphrase = '';
    }
  }

  const effective = $derived(ssh.effective);
  /** Whether the key field is the one in use at the level being edited. */
  const keyNamed = $derived(ssh.level === 'app' ? !useAgent : choice === 'key');
  /** What every repository uses, for the repository level's first choice to name. */
  const inheritedSays = $derived(appLevelNamed(ssh.scopes?.global ?? null));
  const toTry = $derived(
    ssh.scopes
      ? keyInForm({ level: ssh.level, useAgent, choice, privateKey }, ssh.scopes.global, ssh.scopes.local.signsIn)
      : null,
  );
  /** A command of the user's own, at the level being edited: kept, and not editable here. */
  const ownHere = $derived.by(() => {
    const scopes = ssh.scopes;
    if (!scopes) return null;
    if (ssh.level === 'app') return ownCommand(scopes.global);
    return scopes.local.signsIn.kind === 'command' ? scopes.local.signsIn.command : null;
  });
  const sshRemotes = $derived(ssh.scopes?.remotes ?? []);
  /** The last test's result, while the form still holds the key it tried. */
  const results = $derived.by(() => {
    const triedWith = ssh.testedWith;
    if (ssh.tested === null || triedWith === null || toTry === null || !sameKey(triedWith, toTry)) {
      return [];
    }
    return ssh.tested.filter((t) => t.verdict.kind !== 'notSsh');
  });
</script>

<section class="pane">
  <header>
    <h2>{t('prefs.pane.ssh')}</h2>
    <div class="levels">
      <button class:on={ssh.level === 'repo'} onclick={() => (ssh.level = 'repo')}>
        This repository
      </button>
      <button class:on={ssh.level === 'app'} onclick={() => (ssh.level = 'app')}>
        Every repository
      </button>
    </div>
  </header>

  <!--
    What git will actually do, stated before anything can be changed. Two levels of
    configuration are only ever confusing without it.
  -->
  {#if effective}
    <p class="effective">
      {#if effective.useAgent}
        This repository uses the <strong>local ssh agent</strong>, which chooses the key.
      {:else if effective.privateKey === '' && (effective.command ?? '').trim() === ''}
        This repository’s <code>core.sshCommand</code> is set to nothing, so git cannot start ssh
        here.
      {:else if effective.privateKey === ''}
        This repository runs its own ssh command, <code>{effective.command}</code>.
      {:else}
        This repository signs in with <strong class="mono">{effective.privateKey}</strong>.
      {/if}
      {#if ssh.level === 'repo' && ssh.inheriting}
        <span class="tag">inherited</span>
      {:else if ssh.level === 'repo'}
        <span class="tag set">overridden here</span>
      {/if}
    </p>
  {/if}

  {#if ssh.scopes?.inherited}
    <!-- Above both levels in git's own order, so whatever is set below does nothing until it
         goes: the reason a saved key can seem to be ignored. -->
    <p class="warning" role="note">
      {#if ssh.scopes.inherited.variable === 'GIT_SSH_COMMAND'}
        Coral was started with <code>GIT_SSH_COMMAND</code> set to
        <code>{ssh.scopes.inherited.command}</code>. git runs that instead of what either level
        says, until Coral is started without it.
      {:else}
        Coral was started with <code>GIT_SSH</code> set to
        <code>{ssh.scopes.inherited.program}</code>, which git runs wherever neither level names
        a key.
      {/if}
    </p>
  {/if}

  {#if ssh.level === 'app'}
    <label class="check">
      <input type="checkbox" bind:checked={useAgent} />
      Use the local ssh agent
    </label>
    {#if ownHere !== null && !useAgent && privateKey.trim() === ''}
      <p class="hint">
        {#if ownHere.trim() === ''}
          Every repository’s <code>core.sshCommand</code> is set to nothing, so git cannot start
          ssh.
        {:else}
          Every repository runs <code>{ownHere}</code>, a command set outside Coral.
        {/if}
        It stays as it is until the agent or a key is chosen here.
      </p>
    {/if}
  {:else}
    <fieldset class="choice">
      <legend>This repository signs in with</legend>
      <label class="check">
        <input type="radio" name="ssh-choice" value="inherit" bind:group={choice} />
        What every repository uses{inheritedSays === '' ? '' : `: ${inheritedSays}`}
      </label>
      <label class="check">
        <input type="radio" name="ssh-choice" value="agent" bind:group={choice} />
        The local ssh agent, whatever every repository uses
      </label>
      <label class="check">
        <input type="radio" name="ssh-choice" value="key" bind:group={choice} />
        The key below
      </label>
      {#if ownHere !== null}
        <!-- Only while it is there: Coral keeps a command it did not write, and cannot make one. -->
        <label class="check">
          <input type="radio" name="ssh-choice" value="command" bind:group={choice} />
          {#if ownHere.trim() === ''}
            <span>Its own command, set to nothing, which git cannot run</span>
          {:else}
            <span>Its own command, set outside Coral: <code>{ownHere}</code></span>
          {/if}
        </label>
      {/if}
    </fieldset>
  {/if}
  <p class="hint">
    The agent offers whichever keys it holds. Pinning one key is what makes a repository push
    as the right account when the agent holds more than one. A pinned key is the only key: git
    is told to ignore <code>~/.ssh/config</code> here, since a key named there for the same
    host would otherwise be offered first and authenticate as the other account.
  </p>

  <label>
    SSH private key
    <!-- The path on a line of its own: a key kept outside ~/.ssh has a long one, and it is the
         one thing on this screen that has to be read in full. -->
    <span class="row">
      <input bind:value={privateKey} disabled={!keyNamed} spellcheck="false" placeholder="~/.ssh/id_ed25519" />
    </span>
    <span class="row">
      {#if ssh.keys.length > 0}
        <select disabled={!keyNamed} onchange={(e) => choose(e.currentTarget.value)}>
          <option value="">Choose…</option>
          {#each ssh.keys as key (key.path)}
            <option value={key.path}>{baseName(key.path)} · {key.kind}</option>
          {/each}
        </select>
      {/if}
      <button disabled={!keyNamed} onclick={() => void browse()}>Browse…</button>
    </span>
  </label>
  {#if problem !== null}<p class="error" role="alert">{problem}</p>{/if}

  <div class="test">
    <span class="row">
      <button
        disabled={ssh.testing || toTry === null || sshRemotes.length === 0}
        onclick={() => {
          if (toTry !== null) void ssh.test(toTry);
        }}
      >
        {ssh.testing ? 'Testing…' : 'Test this key'}
      </button>
    </span>
    <p class="hint">
      {#if sshRemotes.length === 0}
        No remote of this repository is reached over ssh, so there is nothing to try a key on.
      {:else if toTry === null}
        Choose a key to test.
      {:else}
        Signs in to {sshRemotes.join(', ')} with {toTry.kind === 'key'
          ? baseName(toTry.path)
          : toTry.kind === 'command'
            ? 'that command'
            : 'the agent’s keys'} and reads it, as the form stands, without saving anything.
      {/if}
    </p>
  </div>
  {#if results.length > 0}
    <ul class="results">
      {#each results as result (result.remote)}
        <li class:passed={passed(result.verdict)}>
          <p class="verdict">
            <span class="mark" aria-hidden="true">{passed(result.verdict) ? '✓' : '✗'}</span>
            <strong>{result.remote}</strong>
            {verdictText(result.verdict)}
          </p>
          {#if offers(result).length > 0}
            <ol class="offered" aria-label="Keys ssh offered to {result.remote}, in order">
              {#each offers(result) as offer, i (i)}
                <li class:accepted={offer.accepted}>
                  <span class="mono">{offer.name}</span>{offer.agent ? ' from the agent' : ''}
                  {#if offer.detail !== ''}<span class="mono fingerprint">{offer.detail}</span>{/if}
                  {#if offer.accepted}<span class="tag set">signed in</span>{/if}
                </li>
              {/each}
            </ol>
          {:else if result.connections.length > 0}
            <p class="hint">ssh offered no key.</p>
          {/if}
          {#if result.detail !== ''}<pre class="detail">{result.detail}</pre>{/if}
        </li>
      {/each}
    </ul>
  {/if}

  <label>
    SSH public key
    <span class="row">
      <input bind:value={publicKey} spellcheck="false" placeholder="~/.ssh/id_ed25519.pub" />
      <button disabled={publicKey.trim() === ''} onclick={copyPublic}>Copy it</button>
    </span>
  </label>
  <p class="hint">
    git never reads the public half. It is the one you paste into GitHub or GitLab.
  </p>

  <label>
    Git credential helper
    <input bind:value={helper} spellcheck="false" placeholder="leave empty to use Coral's own" />
  </label>
  <p class="hint">
    Empty means Coral answers git's credential prompts itself. Naming one here hands that back
    to the helper you already use, which is what a system keyring wants.
  </p>

  {#if ssh.error}<p class="error">{ssh.error}</p>{/if}
  {#if ssh.done}<p class="ok">{ssh.done}</p>{/if}

  <div class="buttons">
    <button class="primary" disabled={ssh.busy || ssh.scopes === null} onclick={save}>
      {ssh.level === 'app' ? 'Save for every repository' : 'Save for this repository'}
    </button>
    {#if ssh.level === 'repo' && !ssh.inheriting}
      <button disabled={ssh.busy || ssh.scopes === null} onclick={() => ssh.inherit()}>
        Clear the overrides and inherit
      </button>
    {/if}
    <button onclick={() => (generating = !generating)}>
      {generating ? 'Cancel' : 'Generate a new key pair'}
    </button>
  </div>

  {#if generating}
    <div class="generate">
      <h3>New key pair</h3>
      <p class="hint">
        An ed25519 key, written into your ssh directory. A passphrase is optional:
        <code>ssh-keygen -p</code> adds or changes one later, on the same key.
      </p>
      <label>
        File name
        <input bind:value={newName} spellcheck="false" />
      </label>
      <label>
        Comment
        <input bind:value={newComment} spellcheck="false" placeholder="you@machine" />
      </label>
      <label>
        Passphrase
        <input type="password" bind:value={newPassphrase} />
      </label>
      <button class="primary" disabled={ssh.busy || newName.trim() === ''} onclick={generate}>
        Generate
      </button>
    </div>
  {/if}
</section>

<style>
  .pane {
    flex: 1; min-width: 0; overflow-y: auto;
    padding: var(--space-4) var(--space-5);
    display: flex; flex-direction: column; gap: var(--space-3); align-items: flex-start;
    font-size: var(--text-base);
  }
  header { display: flex; align-items: center; gap: var(--space-4); width: 100%; }
  h2 { margin: 0; font-size: var(--text-lg); font-weight: var(--weight-semibold); flex: 1; }
  h3 { margin: 0; font-size: var(--text-base); font-weight: var(--weight-semibold); }

  .levels { display: flex; border: 1px solid var(--border); border-radius: var(--radius-1);
            overflow: hidden; }
  .levels button {
    font: inherit; font-size: var(--text-sm); cursor: pointer; padding: 3px var(--space-3);
    background: var(--bg-0); border: 0; color: var(--fg-2);
  }
  .levels button:hover { color: var(--fg-0); }
  .levels button.on { background: var(--accent); color: var(--accent-fg); font-weight: var(--weight-semibold); }

  .effective {
    margin: 0; padding: var(--space-2) var(--space-3); width: 100%; box-sizing: border-box;
    background: var(--bg-2); border-radius: var(--radius-1); color: var(--fg-1);
    box-shadow: inset 2px 0 0 var(--accent-line);
  }
  .effective strong { color: var(--fg-0); }
  .tag {
    margin-left: var(--space-2); font-size: var(--text-xs); padding: 0 6px; border-radius: var(--radius-pill);
    background: var(--bg-3); color: var(--fg-2);
  }
  .tag.set { background: var(--accent-soft); color: var(--accent-ink); }

  label {
    display: flex; flex-direction: column; gap: var(--space-1);
    font-size: var(--text-sm); color: var(--fg-2); width: 100%; max-width: 44em;
  }
  .check { flex-direction: row; align-items: center; gap: var(--space-2);
           font-size: var(--text-base); color: var(--fg-0); }
  .row { display: flex; gap: var(--space-2); }
  .row input { flex: 1; min-width: 0; }
  input:not([type='checkbox']), select {
    font: inherit; font-size: var(--text-base);
    padding: var(--space-2); border: 1px solid var(--border); border-radius: var(--radius-1);
    background: var(--bg-0); color: var(--fg-0);
  }
  input:not([type]), input[type='password'] { font-family: var(--font-mono); font-variant-ligatures: none; }
  input:focus, select:focus { border-color: var(--accent); }
  input:not([type='checkbox']):disabled { background: var(--bg-2); color: var(--fg-2); }
  .hint { margin: 0; font-size: var(--text-sm); color: var(--fg-2); max-width: 44em; line-height: 1.5; }
  .warning {
    margin: 0; padding: var(--space-2) var(--space-3); width: 100%; box-sizing: border-box;
    border-radius: var(--radius-1); background: var(--bg-2); color: var(--fg-0);
    box-shadow: inset 2px 0 0 var(--danger);
  }
  .choice {
    display: flex; flex-direction: column; gap: var(--space-1);
    margin: 0; padding: 0; border: 0;
  }
  .choice legend { padding: 0; margin-bottom: var(--space-1); font-size: var(--text-sm); color: var(--fg-2); }
  .test { display: flex; flex-direction: column; gap: var(--space-1); width: 100%; max-width: 44em; }
  .results {
    list-style: none; margin: 0; padding: 0; width: 100%; max-width: 44em;
    display: flex; flex-direction: column; gap: var(--space-2);
  }
  .results > li {
    padding: var(--space-2) var(--space-3); border-radius: var(--radius-1);
    background: var(--bg-1); box-shadow: inset 2px 0 0 var(--danger);
  }
  .results > li.passed { box-shadow: inset 2px 0 0 var(--ok); }
  .verdict { margin: 0; }
  .mark { display: inline-block; width: 1.2em; color: var(--danger); }
  .passed .mark { color: var(--ok); }
  .offered { margin: var(--space-1) 0 0; padding-left: 1.6em; font-size: var(--text-sm); color: var(--fg-1); }
  .offered li.accepted { color: var(--fg-0); }
  .mono { font-family: var(--font-mono); font-variant-ligatures: none; overflow-wrap: anywhere; }
  .fingerprint { margin-left: var(--space-2); color: var(--fg-2); }
  .detail {
    margin: var(--space-1) 0 0; font-size: var(--text-xs); color: var(--fg-2);
    white-space: pre-wrap; overflow-wrap: anywhere;
  }
  .error { margin: 0; color: var(--danger); }
  .ok { margin: 0; color: var(--ok); }

  .buttons { display: flex; gap: var(--space-2); flex-wrap: wrap; }
  .buttons button, .row button, .generate button {
    font: inherit; font-size: var(--text-base); cursor: pointer;
    padding: var(--space-2) var(--space-3); border-radius: var(--radius-1);
    background: var(--bg-2); border: 1px solid var(--border); color: var(--fg-1);
  }
  .buttons button:hover:not(:disabled), .row button:hover:not(:disabled) {
    background: var(--bg-3); color: var(--fg-0);
  }
  .buttons button:disabled, .row button:disabled { opacity: 0.5; cursor: default; }
  .primary {
    background: var(--accent); border-color: var(--accent); color: var(--accent-fg);
    font-weight: var(--weight-semibold);
  }
  .primary:hover:not(:disabled) { background: var(--accent-hover); color: var(--accent-fg); }

  .generate {
    display: flex; flex-direction: column; gap: var(--space-2); align-items: flex-start;
    width: 100%; max-width: 44em; box-sizing: border-box;
    padding: var(--space-3); border: 1px solid var(--border); border-radius: var(--radius-2);
    background: var(--bg-1);
  }
</style>

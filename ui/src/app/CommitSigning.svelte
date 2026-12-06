<script lang="ts">
  import { t } from '../state/locale.svelte';
  import Icon from './Icon.svelte';
  import { openInBrowser, pickProgram } from '../ipc/commands';
  import type { SigningConfig, SigningFormat } from '../ipc/types';
  import { asSent, defaultProgram, repoOverrides, type SigningState } from '../state/signing.svelte';

  const { signing }: { signing: SigningState } = $props();

  const FORMATS: { value: SigningFormat; label: string }[] = [
    { value: 'openpgp', label: 'OpenPGP' },
    { value: 'x509', label: 'X.509' },
    { value: 'ssh', label: 'SSH' },
  ];

  /**
   * The values the form is showing.
   *
   * A copy rather than the state itself: nothing is written until Save, so a half-typed
   * program name never becomes the one git runs.
   */
  let draft = $state<SigningConfig | null>(null);
  /** What the form was filled with, so a save can tell what was changed in it. */
  let filled: SigningConfig | null = null;
  let passphrase = $state('');

  // Reloaded whenever the level changes or the engine answers, so the form always starts from
  // what that level actually holds rather than from the last thing typed at the other one. A
  // repository's form shows what applies there: the app level is read where no repository is,
  // and an include for this one is not in it.
  $effect(() => {
    const scopes = signing.scopes;
    const level = signing.level;
    if (!scopes) return;
    filled =
      level === 'app'
        ? { ...scopes.global }
        : {
            format: scopes.local.format ?? scopes.effective.format,
            program: scopes.local.program ?? scopes.effective.program,
            key: scopes.local.key ?? scopes.effective.key,
            signCommits: scopes.local.signCommits ?? scopes.effective.signCommits,
            signTags: scopes.local.signTags ?? scopes.effective.signTags,
          };
    draft = { ...filled };
  });

  /** Which fields this repository sets itself, so the form can mark them. */
  const overridden = $derived(signing.scopes?.local ?? null);

  /** Picks the signing program from disk, for a version that is not on PATH. */
  async function browse() {
    // The form the picker was opened for: one chosen after a level or tab change went into
    // the other form, and Save wrote it for every repository.
    const of = signing.formOf();
    const chosen = await pickProgram();
    if (chosen !== null && draft && signing.formOf() === of) {
      draft.program = chosen;
      await signing.refreshKeys(draft);
    }
  }

  function save() {
    if (!draft || !filled) return;
    const sent = asSent(filled, draft, signing.programFor(draft.format));
    if (signing.level === 'app') {
      void signing.saveApp(sent);
    } else if (signing.scopes) {
      // Clearing every override is "Inherit from app settings", which says so.
      void signing.saveRepo(repoOverrides(signing.scopes.local, filled, sent), filled.format);
    }
  }

  /**
   * git keeps a program per format: the old format's, kept, listed its own keys for this one,
   * made a key with it, and was left to the old format on Save. One typed is the one asked for.
   */
  function switchFormat(format: SigningFormat) {
    if (!draft) return;
    if (draft.program === signing.programFor(draft.format)) {
      draft.program = signing.programFor(format);
    }
    draft.format = format;
    void signing.refreshKeys(draft);
  }
</script>

<section class="pane">
  <h2>{t('prefs.pane.signing')}</h2>

  <!--
    Which level is being edited. GitKraken keeps this per profile; a key belongs to a
    repository, so the repository is the default here and the app level is the fallback.
  -->
  <div class="level" role="group" aria-label="Which settings to edit">
    <button class:on={signing.level === 'repo'} onclick={() => void signing.edit('repo')}>
      This repository
    </button>
    <button class:on={signing.level === 'app'} onclick={() => void signing.edit('app')}>
      All repositories
    </button>
    {#if signing.level === 'repo'}
      <span class="note">
        {#if signing.inheriting}
          Inheriting everything from the app settings.
        {:else}
          Overriding the app settings.
          <button class="link" disabled={signing.busy} onclick={() => void signing.inherit()}>Inherit instead</button>
        {/if}
      </span>
    {/if}
  </div>

  {#if draft}
    <dl>
      <dt><label for="fmt">GPG Format</label></dt>
      <dd>
        <select
          id="fmt"
          value={draft.format}
          onchange={(e) => switchFormat(e.currentTarget.value as SigningFormat)}
        >
          {#each FORMATS as f (f.value)}
            <option value={f.value}>{f.label}</option>
          {/each}
        </select>
        {#if overridden?.format !== null && signing.level === 'repo'}
          <span class="tag">set here</span>
        {/if}
      </dd>

      <dt><label for="prog">Program</label></dt>
      <dd>
        <span class="row">
          <input
            id="prog"
            type="text"
            bind:value={draft.program}
            placeholder={defaultProgram(draft.format)}
          />
          <button class="refresh" onclick={browse}>Browse…</button>
        </span>
        <p class="hint">
          Usually {defaultProgram(draft.format)}. Leave it empty to use whatever is on PATH, or
          give a full path to pick a particular one.
        </p>
      </dd>

      <dt><label for="key">Signing Key</label></dt>
      <dd>
        <span class="row">
          <select id="key" bind:value={draft.key}>
            <option value="">&lt;None&gt;</option>
            {#each signing.keys as k (k.id)}
              <option value={k.id}>
                {k.label}{k.expired ? ' — expired' : ''}
              </option>
            {/each}
            {#if draft.key !== '' && !signing.keys.some((k) => k.id === draft?.key)}
              <!-- A key the program cannot see: still shown, or selecting it would look like
                   it had been forgotten. -->
              <option value={draft.key}>{draft.key} — not in the keyring</option>
            {/if}
          </select>
          <button
            class="refresh"
            title="Look for keys again"
            disabled={signing.loadingKeys}
            onclick={() => void signing.refreshKeys(draft)}
          >
            <Icon name="restart" size={13} />
          </button>
        </span>
        {#if signing.keys.some((k) => k.id === draft?.key && k.expired)}
          <p class="hint warn">
            This key has expired. Renewing it means extending its expiry with your key tool;
            git will not sign with it until you do.
            <button
              class="link"
              onclick={() => void openInBrowser('https://docs.github.com/authentication/managing-commit-signature-verification')}
            >
              How do I renew an expired key?
            </button>
          </p>
        {/if}
      </dd>

      {#if draft.format === 'openpgp'}
        <dt><label for="pass">Generate new key</label></dt>
        <dd>
          <span class="row">
            <input
              id="pass"
              type="password"
              bind:value={passphrase}
              placeholder="Passphrase (optional)"
            />
            <button
              class="generate"
              disabled={signing.busy || signing.scopes === null}
              onclick={() => {
                void signing.generate(draft?.program ?? '', passphrase);
                passphrase = '';
              }}
            >
              Generate
            </button>
          </span>
          <p class="hint">
            A 4096-bit key in the name and email this repository commits under, expiring in two
            years. It becomes the signing key for whichever level is selected above.
          </p>
        </dd>
      {/if}

      <dt>Sign commits</dt>
      <dd>
        <label class="check">
          <input type="checkbox" bind:checked={draft.signCommits} />
          Sign every commit made here
        </label>
      </dd>

      <dt>Sign tags</dt>
      <dd>
        <label class="check">
          <input type="checkbox" bind:checked={draft.signTags} />
          Sign every tag made here
        </label>
      </dd>
    </dl>

    <footer>
      {#if signing.error}
        <span class="error">{signing.error}</span>
      {:else if signing.done}
        <span class="done">{signing.done}</span>
      {:else if signing.effective}
        <span class="muted">
          Right now git {signing.effective.signCommits ? 'signs' : 'does not sign'} commits here.
        </span>
      {/if}
      <span class="spacer"></span>
      <button class="primary" disabled={signing.busy || signing.scopes === null} onclick={save}>Save</button>
    </footer>
  {:else}
    <p class="muted">Reading the settings…</p>
  {/if}
</section>

<style>
  .pane { padding: var(--space-4) var(--space-5); overflow-y: auto; flex: 1; min-width: 0; }
  h2 { margin: 0 0 var(--space-4); font-size: var(--text-lg); font-weight: var(--weight-semibold); color: var(--fg-0); }

  .level { display: flex; align-items: center; gap: var(--space-2); margin-bottom: var(--space-4); }
  .level button {
    font: inherit; font-size: var(--text-sm); cursor: pointer; padding: 2px var(--space-3);
    background: var(--bg-1); border: 1px solid var(--border); border-radius: var(--radius-1);
    color: var(--fg-1);
  }
  .level button.on {
    background: var(--accent); border-color: var(--accent); color: var(--accent-fg);
    font-weight: var(--weight-semibold);
  }
  .note { font-size: var(--text-sm); color: var(--fg-2); }

  dl {
    display: grid; grid-template-columns: fit-content(30%) minmax(0, 1fr);
    gap: var(--space-3) var(--space-4); margin: 0; align-items: baseline;
  }
  dt { text-align: right; color: var(--fg-1); font-size: var(--text-base); }
  dd { margin: 0; min-width: 0; }
  .row { display: flex; gap: var(--space-2); align-items: center; }

  input:not([type='checkbox']), select {
    font: inherit; font-size: var(--text-base); padding: 3px var(--space-2);
    border: 1px solid var(--border-strong); border-radius: var(--radius-1);
    background: var(--bg-0); color: var(--fg-0); min-width: 0;
  }
  /* Only the text fields. A bare `input` rule stretches the checkboxes to 300px too, which
     pushes their labels halfway across the pane, and its padding and border override the
     drawn box the base sheet gives every checkbox. */
  input[type='text'], input[type='password'] { width: 300px; max-width: 100%; }
  select { width: 310px; max-width: 100%; }
  input:focus, select:focus { border-color: var(--accent); outline: none; }

  .refresh, .generate {
    font: inherit; font-size: var(--text-base); cursor: pointer; padding: 3px var(--space-3);
    background: var(--bg-1); border: 1px solid var(--border-strong);
    border-radius: var(--radius-1); color: var(--fg-1);
  }
  .refresh:hover:not(:disabled), .generate:hover:not(:disabled) { background: var(--bg-2); }
  .generate { color: var(--ok); font-weight: var(--weight-semibold); }
  button:disabled { opacity: 0.5; cursor: default; }

  .hint { margin: var(--space-1) 0 0; font-size: var(--text-sm); color: var(--fg-2); line-height: 1.5; max-width: 46em; }
  .hint.warn { color: var(--warn); }
  .tag {
    margin-left: var(--space-2); font-size: var(--text-xs); padding: 0 6px; border-radius: var(--radius-pill);
    background: var(--accent-soft); color: var(--accent-ink);
  }
  .check { display: flex; align-items: center; gap: var(--space-2); font-size: var(--text-base); color: var(--fg-1); }

  .link {
    font: inherit; font-size: inherit; cursor: pointer; padding: 0;
    background: var(--bg-1); border: 0; color: var(--accent); text-decoration: underline;
  }

  footer {
    display: flex; align-items: center; gap: var(--space-3);
    margin-top: var(--space-5); padding-top: var(--space-3);
    border-top: 1px solid var(--border); font-size: var(--text-base);
  }
  .spacer { flex: 1; }
  .muted { color: var(--fg-2); }
  .done { color: var(--ok); }
  .error { color: var(--danger); }
  .primary {
    font: inherit; font-size: var(--text-base); cursor: pointer; padding: 3px var(--space-4);
    background: var(--accent); border: 1px solid var(--accent); border-radius: var(--radius-1);
    color: var(--accent-fg); font-weight: var(--weight-semibold);
  }
  .primary:hover:not(:disabled) { background: var(--accent-hover); }
</style>

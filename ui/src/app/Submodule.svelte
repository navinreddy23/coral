<script lang="ts">
  import { closesOnEscape, modal, topModal } from './modal';
  import { handBackFocus } from './handback.svelte';
  import Icon from './Icon.svelte';
  import Close from './Close.svelte';
  import { baseName } from './path';
  import type { SshKey, Submodule, SubmoduleRevision, SubmoduleSsh } from '../ipc/types';

  const {
    submodule,
    revision,
    ssh,
    sshKeys,
    everyRepository,
    focusKey,
    busy,
    error,
    onClose,
    onSetUrl,
    onSetSshKey,
    onOpen,
    onUpdate,
    onRemove,
  }: {
    submodule: Submodule;
    /** Null while it loads, and for a submodule with no working copy to read one from. */
    revision: SubmoduleRevision | null;
    /** Null while it loads. `key` is null until this submodule is given one of its own. */
    ssh: SubmoduleSsh | null;
    /** Every key pair on this machine, for the picker to offer. */
    sshKeys: SshKey[];
    /** What a repository that sets nothing is reached with, which a submodule then is too. */
    everyRepository: string;
    /** Opened from "Choose an ssh key…", which should land on the key rather than the URL. */
    focusKey: boolean;
    busy: boolean;
    error: string | null;
    onClose: () => void;
    onSetUrl: (url: string) => void;
    /** Null puts it back on whatever key this repository uses. */
    onSetSshKey: (key: string | null) => void;
    onOpen: () => void;
    /** `remote` moves it to its branch tip rather than to the recorded commit. */
    onUpdate: (remote: boolean) => void;
    onRemove: () => void;
  } = $props();

  /** What a key is called, which is its file name; the whole path is too long to read. */
  function named(path: string): string {
    return baseName(path) || path;
  }

  const inherits = $derived.by(() => {
    const from = ssh?.inherited;
    switch (from?.kind) {
      case 'key':
        return `This repository's key · ${named(from.path)}`;
      case 'command':
        return from.command.trim() === 'ssh'
          ? 'This repository’s choice · the ssh agent'
          : `This repository's command · ${from.command}`;
      case 'appLevel':
        return everyRepository;
      case undefined:
        return 'What this repository uses';
    }
  });

  let url = $state('');
  let seeded = $state('');
  let picker = $state<HTMLSelectElement | null>(null);
  let landed = $state(false);

  // Reseeds when a different submodule is opened, not on every change, or typing is undone.
  $effect(() => {
    if (seeded === submodule.path) return;
    seeded = submodule.path;
    url = submodule.url;
    landed = false;
  });

  // Once, after the answer arrives: the picker is disabled until then, and reasserting the
  // opening choice later would drag the user back to it. Not from under a dialog opened over
  // the sheet meanwhile, a question a push asked: an arrow there changed the submodule's key.
  $effect(() => {
    if (landed || !focusKey || picker === null || ssh === null) return;
    landed = true;
    if (topModal()?.contains(picker) === true) picker.focus();
  });

  const changed = $derived(url.trim() !== '' && url.trim() !== submodule.url);

  // git reports author time as a 64-bit count of seconds, which ts-rs types as bigint.
  function when(seconds: bigint | number): string {
    return new Date(Number(seconds) * 1000).toLocaleString();
  }

  handBackFocus();
</script>

<div class="sheet" role="dialog" {@attach modal} {@attach closesOnEscape(() => onClose())} aria-modal="true" aria-label="Edit submodule">
  <header>
    <span class="glyph" aria-hidden="true">◱</span>
    <h2>Edit submodule</h2>
    <Close label="Close (Esc)" onclick={onClose} />
  </header>

  <div class="body">
    <label>
      Remote URL
      <input bind:value={url} spellcheck="false" />
    </label>

    <!--
      The path is shown but not editable. Moving a submodule is a `git mv` plus a rewrite of
      `.gitmodules` plus a rewrite of the clone's `core.worktree`, and a field that looked
      editable but silently did none of that would be worse than one that does not.
    -->
    <label>
      Path
      <input value={submodule.path} readonly spellcheck="false" />
    </label>

    <button class="primary" disabled={!changed || busy} onclick={() => onSetUrl(url.trim())}>
      Edit this submodule
    </button>

    {#if error}<p class="error">{error}</p>{/if}

    <!--
      A submodule is a separate repository and git clones it in its own configuration, so it
      reads none of this one's settings. The key is handed to it rather than inherited, and is
      recorded in its clone so a fetch from inside it finds the same one.
    -->
    <label class="sshkey">
      <span class="name">SSH key</span>
      <!-- An explicit handler rather than `bind:value`, as the clone form and the ssh pane do
           it: the options arrive with the answer and a binding re-selects from state after they
           render, which is how a picker ends up showing a choice nobody made. -->
      <select
        bind:this={picker}
        value={ssh?.key ?? ''}
        disabled={ssh === null || busy}
        onchange={(e) => onSetSshKey(e.currentTarget.value || null)}
      >
        <option value="">{inherits}</option>
        {#each sshKeys as key (key.path)}
          <option value={key.path}>{named(key.path)} · {key.comment}</option>
        {/each}
      </select>
    </label>
    <p class="note">
      Choosing a key here applies to this submodule alone. A pinned key ignores
      <code>~/.ssh/config</code>, so a host alias, a <code>ProxyJump</code> or a per-host port
      written there will not apply, and a key with a passphrase has to be in the agent already.
    </p>

    {#if !submodule.initialised}
      <p class="state absent">
        This submodule is not initialised: it has no working copy yet. Initialise it to clone
        one, with any submodules inside.
      </p>
    {:else if revision === null}
      <p class="state">Reading the current revision…</p>
    {:else if revision.inSync}
      <p class="state ok">
        <Icon name="check" size={12} /> This submodule is at the commit this repository records.
      </p>
    {:else}
      <p class="state warn">
        This submodule is not at the commit the repository records. Updating moves it back.
      </p>
    {/if}

    {#if revision}
      <section class="revision">
        <h3>Current revision <span class="when">{when(revision.time)}</span></h3>
        <dl>
          <dt>Commit</dt>
          <dd class="mono">{revision.oid}</dd>
          <dt>Message</dt>
          <dd>{revision.summary}</dd>
        </dl>
      </section>
    {/if}

    <div class="row">
      <button disabled={!submodule.initialised} onclick={onOpen}>Open this submodule</button>
      <button disabled={busy} onclick={() => onUpdate(false)}>
        {submodule.initialised ? 'Update to the recorded commit' : 'Initialise this submodule'}
      </button>
      <button disabled={busy} onclick={() => onUpdate(true)}>Update to the branch tip</button>
      <button class="danger" disabled={busy} onclick={onRemove}>Delete this submodule</button>
    </div>
  </div>
</div>

<style>
  .sheet {
    position: absolute; inset: 0; z-index: 30;
    display: flex; flex-direction: column;
    background: var(--bg-1); color: var(--fg-0);
  }
  header {
    display: flex; align-items: center; gap: var(--space-2);
    padding: var(--space-3) var(--space-4);
    border-bottom: 1px solid var(--border);
  }
  .glyph { color: var(--fg-2); }
  h2 { margin: 0; font-size: var(--text-lg); font-weight: var(--weight-semibold); flex: 1; }

  .body {
    flex: 1; min-height: 0; overflow-y: auto;
    padding: var(--space-4); display: flex; flex-direction: column; gap: var(--space-3);
    align-items: flex-start; font-size: var(--text-base);
  }
  label {
    display: flex; flex-direction: column; gap: var(--space-1);
    font-size: var(--text-sm); color: var(--fg-2); width: 100%; max-width: 44em;
  }
  input {
    font: inherit; font-size: var(--text-base); font-family: var(--font-mono); font-variant-ligatures: none;
    padding: var(--space-2); border: 1px solid var(--border); border-radius: var(--radius-1);
    background: var(--bg-0); color: var(--fg-0);
  }
  input:focus { border-color: var(--accent); }
  input[readonly] { background: var(--bg-2); color: var(--fg-2); }

  .sshkey select {
    font: inherit; font-size: var(--text-base);
    padding: 5px var(--space-2); border: 1px solid var(--border); border-radius: var(--radius-1);
    background: var(--bg-0); color: var(--fg-0);
  }
  .sshkey select:disabled { opacity: 0.5; }
  .note {
    margin: -2px 0 0; max-width: 44em; font-size: var(--text-sm);
    color: var(--fg-2); background: var(--bg-1);
  }
  .note code { font-family: var(--font-mono); font-variant-ligatures: none; }

  .state {
    margin: 0; padding: var(--space-2) var(--space-3); border-radius: var(--radius-1);
    width: 100%; max-width: 44em; box-sizing: border-box;
  }
  .state.ok { background: var(--ok-soft); color: var(--ok); }
  .state.warn { background: var(--warn-soft); color: var(--warn); }
  .state.absent { background: var(--bg-2); color: var(--fg-1); }

  .revision { width: 100%; max-width: 44em; }
  h3 {
    display: flex; align-items: baseline; gap: var(--space-2);
    margin: 0 0 var(--space-2); font-size: var(--text-sm); font-weight: var(--weight-bold);
    font-weight: var(--weight-semibold); text-transform: uppercase; letter-spacing: var(--tracking-label); color: var(--fg-2);
  }
  .when { text-transform: none; letter-spacing: 0; font-weight: var(--weight-regular); }
  dl {
    display: grid; grid-template-columns: fit-content(30%) minmax(0, 1fr);
    gap: var(--space-2) var(--space-3); margin: 0;
    padding: var(--space-3); background: var(--bg-2); border-radius: var(--radius-1);
  }
  dt { color: var(--fg-2); font-size: var(--text-sm); }
  dd { margin: 0; min-width: 0; overflow-wrap: anywhere; color: var(--fg-1); }

  .row { display: flex; gap: var(--space-2); flex-wrap: wrap; }
  button {
    font: inherit; font-size: var(--text-base); cursor: pointer;
    padding: var(--space-2) var(--space-3); border-radius: var(--radius-1);
    background: var(--bg-2); border: 1px solid var(--border); color: var(--fg-1);
  }
  button:hover:not(:disabled) { background: var(--bg-3); color: var(--fg-0); }
  button:disabled { opacity: 0.5; cursor: default; }
  .primary {
    background: var(--accent); border-color: var(--accent); color: var(--accent-fg);
    font-weight: var(--weight-semibold);
  }
  .primary:hover:not(:disabled) { background: var(--accent-hover); color: var(--accent-fg); }
  .danger { color: var(--danger); }
  .danger:hover:not(:disabled) { background: var(--danger-soft); color: var(--danger); }
  .error { margin: 0; color: var(--danger); max-width: 44em; }
</style>

<script lang="ts">
  import { closesOnEscape, modal } from './modal';
  import { handBackFocus } from './handback.svelte';
  import { hostingCreate, type PullRequest } from '../ipc/commands';
  import { messageOf } from '../ipc/error';

  const { repo, source, targets, label, pushTo, onPush, onClose, onOpened, standing = () => () => true }: {
    repo: string;
    /** The branch being proposed, which is the one the menu was opened on. */
    source: string;
    /** Branch names the host could merge into, without their remote prefix. */
    targets: string[];
    /** What the host calls one: GitHub says pull, GitLab says merge. */
    label: string;
    /**
     * The remote the branch has to be pushed to first, or null when it is already there. The
     * host makes a request only from a branch it has.
     */
    pushTo: string | null;
    /** Pushes the branch where the host does not have it yet; whether it is there now. */
    onPush: () => Promise<boolean>;
    onClose: () => void;
    /** Handed the request the host created, and the repository it was sent from. */
    onOpened: (request: PullRequest, repo: string) => void;
    /**
     * Taken as the request is sent, and asked once the host answers: whether the repository it
     * was sent from is still in front and was never put away since.
     */
    standing?: () => () => boolean;
  } = $props();

  // svelte-ignore state_referenced_locally
  let title = $state(source);
  let body = $state('');
  let draft = $state(false);
  let busy = $state(false);
  let error = $state<string | null>(null);

  /**
   * Where it would land: the first of the usual names the host actually has.
   *
   * Guessed rather than asked for, because the answer is the same on almost every repository
   * and getting it wrong costs one click on a list that is right there.
   */
  // svelte-ignore state_referenced_locally
  let target = $state(
    ['main', 'master', 'develop', 'trunk'].find((name) => targets.includes(name)) ??
      targets[0] ??
      '',
  );

  const ready = $derived(title.trim().length > 0 && target !== '' && target !== source && !busy);

  /** Whether this form is still up: closed, its answer has no form of its own to close. */
  let up = true;
  $effect(() => () => {
    up = false;
  });

  async function create() {
    busy = true;
    error = null;
    // Read before the push: a refused one can leave the remote with the name at another
    // commit, and the remote it was meant for read as none; and the form's props follow the
    // tab in front, which by the time the push answers may be another repository's.
    const [to, path, from, onto] = [pushTo, repo, source, target];
    const stands = standing();
    try {
      // Asked whatever `pushTo` said when the form opened: where the remote pushes is read
      // again there, and a push URL added since can make a branch filed as pushed one the host
      // turned away.
      if (!(await onPush())) {
        error = `${from} was not pushed${to === null ? '' : ` to ${to}`}, so there is nothing for the host to open a ${label.toLowerCase()} from.`;
        return;
      }
      const made = await hostingCreate(path, title.trim(), body.trim(), from, onto, draft);
      onOpened(made, path);
      // Answered with another repository in front, or this form closed and another opened
      // since, the form up is not this one: closed, what was typed in it went with it.
      if (up && stands()) onClose();
    } catch (e) {
      error = messageOf(e);
    } finally {
      busy = false;
    }
  }

  handBackFocus();
</script>

<div class="panel" role="dialog" {@attach modal} {@attach closesOnEscape(() => onClose())} aria-modal="true" data-layer="sheet" aria-label="New {label.toLowerCase()}">
  <header>
    <button class="back" onclick={onClose}>← Close</button>
    <p class="heading">New {label.toLowerCase()}</p>
  </header>

  <div class="form">
    <p class="where">
      <span class="branch">{source}</span>
      <span class="arrow" aria-hidden="true">→</span>
      {#if targets.length === 0}
        <span class="muted">no branch on the remote to merge into</span>
      {:else}
        <select bind:value={target} disabled={busy}>
          {#each targets as name (name)}
            <option value={name}>{name}</option>
          {/each}
        </select>
      {/if}
    </p>

    <label class="field">
      <span>Title</span>
      <input bind:value={title} disabled={busy} placeholder="What this changes" />
    </label>

    <label class="field">
      <span>Description</span>
      <textarea bind:value={body} rows="6" disabled={busy} placeholder="Why, and anything a reviewer needs"></textarea>
    </label>

    <label class="draft">
      <input type="checkbox" bind:checked={draft} disabled={busy} />
      Open it as a draft
    </label>

    {#if pushTo !== null}
      <p class="muted">{source} is not on {pushTo} yet. It is pushed there first.</p>
    {/if}
    {#if target === source && targets.length > 0}
      <p class="bad">A branch cannot be merged into itself.</p>
    {/if}
    {#if error !== null}
      <p class="bad">{error}</p>
    {/if}

    <div class="acts">
      <button class="go" disabled={!ready} onclick={() => void create()}>
        {busy ? 'Opening…' : `${pushTo === null ? 'Open' : 'Push and open'} the ${label.toLowerCase()}`}
      </button>
    </div>
  </div>
</div>

<style>
  .panel {
    position: absolute; inset: 0; z-index: 12; display: flex; flex-direction: column;
    background: var(--bg-0);
  }
  header { padding: var(--space-2); border-bottom: 1px solid var(--border); background: var(--bg-1); }
  .back {
    font: inherit; font-size: var(--text-base); cursor: pointer; padding: var(--space-2);
    border-radius: var(--radius-1); background: var(--bg-1); border: 0; color: var(--accent);
  }
  .back:hover { background: var(--bg-2); }
  .heading {
    margin: var(--space-2) 0 0 var(--space-2); font-size: var(--text-lg); font-weight: var(--weight-semibold);
    color: var(--fg-0);
  }
  .form { padding: var(--space-4); display: flex; flex-direction: column; gap: var(--space-3); max-width: 46em; }
  .where { margin: 0; display: flex; align-items: center; gap: var(--space-2); font-size: var(--text-md); }
  .branch {
    font-family: var(--font-mono); font-variant-ligatures: none; font-size: var(--text-base);
    padding: 1px var(--space-2); border-radius: var(--radius-pill);
    background: var(--accent-soft); color: var(--fg-0);
  }
  .arrow { color: var(--fg-2); }
  .field { display: flex; flex-direction: column; gap: 4px; font-size: var(--text-base); color: var(--fg-2); }
  input:not([type='checkbox']), textarea, select {
    font: inherit; font-size: var(--text-md); color: var(--fg-0);
    padding: var(--space-2); border-radius: var(--radius-1);
    background: var(--bg-1); border: 1px solid var(--border-strong);
  }
  textarea { resize: vertical; font-family: var(--font-mono); font-variant-ligatures: none; font-size: var(--text-base); }
  .draft { display: flex; align-items: center; gap: var(--space-2); font-size: var(--text-md); color: var(--fg-1); }
  .bad { margin: 0; color: var(--danger); font-size: var(--text-base); }
  .acts { display: flex; gap: var(--space-2); }
  .go {
    font: inherit; font-size: var(--text-md); cursor: pointer;
    padding: var(--space-2) var(--space-4); border-radius: var(--radius-1);
    background: var(--accent); border: 1px solid var(--accent); color: var(--accent-fg);
  }
  .go:disabled { background: var(--bg-2); border-color: var(--border-strong); color: var(--fg-2); cursor: default; }
  .muted { color: var(--fg-2); font-size: var(--text-base); }
</style>

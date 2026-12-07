<script lang="ts">
  import { closesOnEscape, modal } from './modal';
  import { handBackFocus } from './handback.svelte';
  import { messageOf } from '../ipc/error';
  /**
   * A revision as a heading should read it: an object id cut to eight characters, a name left
   * whole. `d38081e90dcfd1183977998a03aed3fe8e324949~1` is not a heading.
   */
  function shorten(rev: string | null): string {
    if (rev === null) return '';
    const [id, ...rest] = rev.split('~');
    const short = id !== undefined && id.length >= 40 && /^[0-9a-f]+$/u.test(id)
      ? id.slice(0, 8)
      : (id ?? rev);
    return [short, ...rest].join('~');
  }

  import type { Step } from '../ipc/types';
  import type { RebaseState } from '../state/rebase.svelte';

  const {
    rebase,
    onDone,
    onStopped,
    onRefused,
  }: {
    rebase: RebaseState;
    onDone: () => void;
    /** Refused once the picker was another's: git's words, and the repository refused in. */
    onRefused: (message: string, path: string) => void;
    /**
     * It stopped, at a conflict or where the list asked it to; git's words, which, and the
     * repository it stopped in.
     */
    onStopped: (message: string, conflicted: boolean, path: string) => void;
  } = $props();

  const steps: { step: Step; hint: string }[] = [
    { step: 'pick', hint: 'Keep the commit as it is' },
    { step: 'reword', hint: 'Keep the change, give it a new message' },
    { step: 'edit', hint: 'Stop here so the commit can be changed' },
    { step: 'squash', hint: 'Fold into the one above, keeping both messages' },
    { step: 'fixup', hint: 'Fold into the one above, discarding this message' },
    { step: 'drop', hint: 'Leave the commit out' },
  ];

  let dragging = $state<number | null>(null);

  async function run() {
    // The repository it runs in, read before: the picker may be another's by the answer.
    const at = rebase.path;
    let outcome;
    try {
      outcome = await rebase.start();
    } catch (e) {
      onRefused(messageOf(e), at);
      return;
    }
    if (outcome === null) return;
    if (outcome.stopped) onStopped(outcome.message, outcome.conflicted, at);
    else onDone();
  }

  handBackFocus();
</script>

<div class="scrim" role="presentation" onclick={() => rebase.dismiss()}>
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_interactive_supports_focus -->
  <div class="panel" role="dialog" {@attach modal} {@attach closesOnEscape(() => rebase.dismiss())} aria-modal="true" aria-label="Rebase" onclick={(e) => e.stopPropagation()}>
    <header>
      <span>Rebase onto <strong>{shorten(rebase.onto)}</strong></span>
      <span class="muted">
        {rebase.remaining} of {rebase.items.length} commits kept, oldest first
      </span>
    </header>

    {#if rebase.error}
      <p class="error">{rebase.error}</p>
    {/if}

    {#if rebase.foldable}
      <label class="fold" title="Starts the list again from the range">
        <input
          type="checkbox"
          checked={rebase.folded}
          disabled={rebase.busy}
          onchange={(e) => void rebase.setFolded(e.currentTarget.checked)}
        />
        Fold <span class="mono">fixup!</span> and <span class="mono">squash!</span> commits into the
        commits they name
      </label>
    {/if}

    {#if rebase.loading}
      <p class="muted pad">Reading the range…</p>
    {:else}
      <ul>
        {#each rebase.items as item, i (item.oid)}
          <li
            class:dropped={item.step === 'drop'}
            class:over={dragging !== null && dragging !== i}
            draggable="true"
            ondragstart={() => (dragging = i)}
            ondragend={() => (dragging = null)}
            ondragover={(e) => e.preventDefault()}
            ondrop={(e) => {
              e.preventDefault();
              if (dragging !== null) rebase.move(dragging, i);
              dragging = null;
            }}
          >
            <span class="grip" aria-hidden="true">⠿</span>
            <select
              value={item.step}
              aria-label="What to do with this commit"
              onchange={(e) => rebase.setStep(i, e.currentTarget.value as Step)}
            >
              {#each steps as s (s.step)}
                <option value={s.step} title={s.hint}>{s.step}</option>
              {/each}
            </select>
            <span class="sha mono">{item.oid.slice(0, 8)}</span>
            {#if item.step === 'reword'}
              <!-- Seeded with the message it has, since a reword is usually an edit of it. -->
              <input
                class="message"
                value={item.message ?? item.summary}
                aria-label="New message for {item.oid.slice(0, 8)}"
                oninput={(e) => rebase.setMessage(i, e.currentTarget.value)}
              />
            {:else}
              <span class="summary">{item.summary}</span>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}

    <footer>
      {#if rebase.whyNotReady !== null}
        <!-- The reason itself, since there is more than one and the button only goes grey. -->
        <span class="warn">{rebase.whyNotReady}</span>
      {/if}
      <span class="spacer"></span>
      <button disabled={rebase.busy} onclick={() => rebase.dismiss()}>Cancel</button>
      <button
        class="primary"
        disabled={rebase.busy || rebase.invalid || rebase.items.length === 0}
        onclick={run}
      >
        Start rebase
      </button>
    </footer>
  </div>
</div>

<style>
  .scrim {
    position: fixed; inset: 0; z-index: 20; background: var(--scrim);
    display: flex; justify-content: center; align-items: flex-start; padding-top: max(8vh, var(--dialog-top));
  }
  .panel {
    width: min(720px, 92vw); max-height: 76vh; display: flex; flex-direction: column;
    background: var(--bg-0); border: 1px solid var(--border); border-radius: var(--radius-1);
    overflow: hidden; font-size: var(--text-base);
  }
  header {
    display: flex; align-items: baseline; gap: var(--space-3);
    padding: var(--space-3); border-bottom: 1px solid var(--border); background: var(--bg-1);
  }
  ul { list-style: none; margin: 0; padding: var(--space-1) 0; overflow-y: auto; flex: 1; }
  .fold {
    display: flex; align-items: center; gap: var(--space-2); color: var(--fg-1);
    padding: var(--space-2) var(--space-3); border-bottom: 1px solid var(--border);
    font-size: var(--text-sm);
  }
  li {
    display: flex; align-items: center; gap: var(--space-2);
    padding: 2px var(--space-3);
  }
  li:hover { background: var(--bg-1); }
  li.over { outline: 1px dashed var(--accent); outline-offset: -1px; }
  /* A dropped commit stays in place, struck through, so its position is still readable. */
  .dropped .summary, .dropped .sha { text-decoration: line-through; color: var(--fg-2); }
  .grip { cursor: grab; color: var(--fg-2); user-select: none; }
  select {
    font: inherit; font-size: var(--text-sm); width: 6.5em;
    background: var(--bg-0); color: var(--fg-1);
    border: 1px solid var(--border); border-radius: var(--radius-0);
  }
  .sha { color: var(--fg-2); flex: 0 0 auto; }
  .summary { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .message {
    flex: 1; min-width: 0; font: inherit; font-size: var(--text-base);
    padding: 1px var(--space-2);
    border: 1px solid var(--accent); border-radius: var(--radius-1);
    background: var(--bg-0); color: var(--fg-0);
  }
  footer {
    display: flex; align-items: center; gap: var(--space-2);
    padding: var(--space-2) var(--space-3);
    border-top: 1px solid var(--border); background: var(--bg-1);
  }
  .spacer { flex: 1; }
  button {
    font: inherit; font-size: var(--text-sm); cursor: pointer; padding: 2px var(--space-3);
    background: var(--bg-0); border: 1px solid var(--border); border-radius: var(--radius-0);
    color: var(--fg-1);
  }
  button:disabled { opacity: 0.5; cursor: default; }
  button.primary:not(:disabled) {
    background: var(--accent); color: var(--accent-fg); border-color: var(--accent);
  }
  .warn { color: var(--danger); }
  .muted { color: var(--fg-2); }
  .pad { padding: var(--space-3); }
  .error { color: var(--danger); margin: 0; padding: var(--space-2) var(--space-3); }
</style>

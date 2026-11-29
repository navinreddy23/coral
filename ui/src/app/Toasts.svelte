<script lang="ts">
  import Close from './Close.svelte';
  import type { Toast, ToastsState } from '../state/toasts.svelte';

  const {
    toasts,
    here,
  }: {
    toasts: ToastsState;
    /** The repository the window is showing, or null on the Start page. */
    here: string | null;
  } = $props();

  /** Which repository to name, for a toast about one that is not in front. */
  function elsewhere(toast: Toast): string | null {
    if (toast.repo === null || toast.repo === here) return null;
    const parts = toast.repo.split(/[\\/]/u).filter((p) => p.length > 0);
    return parts.at(-1) ?? toast.repo;
  }

  const GLYPH: Record<string, string> = {
    ok: '✓',
    info: 'i',
    warn: '!',
    error: '×',
  };
</script>

<!--
  Stacked bottom-up in the corner, newest nearest the edge, each closable on its own. A fetch of
  three remotes has three things to say and the second must not overwrite the first.

  The left corner, not the right: a warning waits to be dismissed rather than timing out, and
  on the right it sat over the commit message and the Commit button for as long as it waited.
  Nothing in the window puts a control in the bottom left.
-->
{#if toasts.items.length > 0}
  <div class="stack" role="status" aria-live="polite">
    {#each toasts.items as toast (toast.id)}
      <div class="toast {toast.kind}">
        <span class="mark" aria-hidden="true">{GLYPH[toast.kind] ?? '·'}</span>
        <div class="text">
          {#if elsewhere(toast) !== null}<p class="where">{elsewhere(toast)}</p>{/if}
          <p class="title">{toast.title}</p>
          {#if toast.detail}<p class="detail">{toast.detail}</p>{/if}
        </div>
        <Close quiet label="Dismiss" onclick={() => toasts.dismiss(toast.id)} />
      </div>
    {/each}
    {#if toasts.items.length > 1}
      <button class="all" onclick={() => toasts.clear()}>Dismiss all</button>
    {/if}
  </div>
{/if}

<style>
  .stack {
    position: fixed; left: var(--space-4); bottom: var(--space-5); z-index: 50;
    display: flex; flex-direction: column; align-items: flex-start; gap: var(--space-2);
    max-width: min(30em, calc(100vw - 2 * var(--space-4)));
  }
  .toast {
    display: flex; align-items: flex-start; gap: var(--space-2);
    width: 100%; box-sizing: border-box;
    padding: var(--space-2) var(--space-2) var(--space-2) var(--space-3);
    background: var(--bg-0); color: var(--fg-0);
    border: var(--hairline) solid var(--border-strong); border-radius: var(--radius-3);
    /* It floats over the window, so it needs to read as above the page rather than in it. */
    box-shadow: var(--elevate-2);
    font-size: var(--text-base);
  }
  /* The kind is carried by a bar down the leading edge as well as by the glyph, so it survives
     being read at a glance and by anyone who cannot separate the colours. */
  .toast.ok { box-shadow: inset 3px 0 0 var(--ok), var(--elevate-2); }
  .toast.info { box-shadow: inset 3px 0 0 var(--accent), var(--elevate-2); }
  .toast.warn { box-shadow: inset 3px 0 0 var(--warn), var(--elevate-2); }
  .toast.error { box-shadow: inset 3px 0 0 var(--danger), var(--elevate-2); }

  .mark {
    flex: 0 0 auto; width: 16px; height: 16px; line-height: 16px; text-align: center;
    /* The page's own colour: these fills are dark in the light theme and light in the
       dark one, so what reads on them is whatever the page is not. */
    border-radius: 50%; font-size: var(--text-sm); font-weight: var(--weight-bold); color: var(--bg-0);
  }
  .toast.ok .mark { background: var(--ok); }
  .toast.info .mark { background: var(--accent); }
  .toast.warn .mark { background: var(--warn); }
  .toast.error .mark { background: var(--danger); }

  .text { flex: 1; min-width: 0; }
  .title { margin: 0; font-weight: var(--weight-semibold); }
  .where { margin: 0 0 2px; color: var(--fg-1); font-size: var(--text-sm); }
  .detail {
    margin: 2px 0 0; color: var(--fg-1); font-size: var(--text-sm); line-height: 1.4;
    /*
     * git can report a paragraph; the toast shows the first few lines and no more. By line
     * rather than by height, which cut the fourth one across the middle and drew the tops of
     * its letters along the bottom edge. The clamp also marks itself with an ellipsis, so a
     * message that goes on says so.
     */
    display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 3; line-clamp: 3;
    overflow: hidden; white-space: pre-wrap; word-break: break-word;
  }
  .all {
    font: inherit; font-size: var(--text-sm); cursor: pointer;
    padding: 2px var(--space-2); border-radius: var(--radius-1);
    background: var(--bg-2); border: 1px solid var(--border); color: var(--fg-1);
  }
  .all:hover { background: var(--bg-3); color: var(--fg-0); }
</style>

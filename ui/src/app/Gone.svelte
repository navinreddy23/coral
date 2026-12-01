<script lang="ts">
  const { name, path, onClose }: {
    name: string;
    path: string;
    onClose: () => void;
  } = $props();
</script>

<!--
  What a tab shows when its folder is no longer there. The tab stays, struck through, because
  a disconnected drive should not lose somebody's workspace — so the page under it has to say
  what happened and how it comes back, which git's "not a git repository" did not.
-->
<div class="gone" role="status">
  <h2>{name} is not where it was</h2>
  <p>
    Nothing is at <span class="mono">{path}</span> any more: the folder was moved, renamed or
    deleted. Put it back and choose this tab again, or close the tab.
  </p>
  <button onclick={onClose}>Close this tab</button>
</div>

<style>
  .gone {
    flex: 1; display: flex; flex-direction: column;
    justify-content: center; align-items: center; gap: var(--space-3);
    padding: var(--space-5); text-align: center; background: var(--bg-0);
  }
  h2 { margin: 0; font-size: var(--text-lg); color: var(--fg-0); }
  p { margin: 0; max-width: 34em; color: var(--fg-1); line-height: 1.5; }
  .mono { font-family: var(--font-mono); font-variant-ligatures: none; overflow-wrap: anywhere; }
  button {
    font: inherit; cursor: pointer; padding: var(--space-1) var(--space-4);
    border-radius: var(--radius-1); border: 1px solid var(--border);
    background: var(--bg-2); color: var(--fg-0);
  }
  button:hover { background: var(--bg-3); }
</style>

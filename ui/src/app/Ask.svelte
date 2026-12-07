<script lang="ts">
  import { modal, topModal } from './modal';
  import { handBackFocus } from './handback.svelte';
  /**
   * One question, asked in the window rather than by the platform.
   *
   * `window.prompt` is styled by the webview, cannot be themed, and on some Linux webviews is
   * simply ignored — which turns "create a branch" into a button that does nothing at all.
   */
  export interface Choice {
    id: string;
    label: string;
    /** The one the Enter key takes. */
    primary?: boolean;
    /**
     * Whether answering this destroys something.
     *
     * Marked the way the menus mark the lines that open these questions, so the last thing
     * read before a tag goes, a branch goes or a change is discarded looks like what it is.
     */
    danger?: boolean;
  }

  const {
    title,
    detail = '',
    placeholder = '',
    initial = '',
    asksText = false,
    optional = false,
    lines = 1,
    code = false,
    choices,
    arrived = false,
    onAnswer,
  }: {
    title: string;
    detail?: string;
    /**
     * Whether the question wants a line of text as well as a choice.
     *
     * Stated, not inferred. This was read off `placeholder !== ''`, so every question that
     * wanted text but had no hint to offer — rename this group, name this branch, reword this
     * commit — rendered no field at all and could only be cancelled.
     */
    asksText?: boolean;
    /**
     * How many lines the field should hold. One is a line; more is a box.
     *
     * A commit message is the case: it has a summary and a body, and asking for it in a single
     * line meant the body could neither be read nor kept.
     */
    lines?: number;
    /**
     * Whether the text is code: kept exactly as typed rather than trimmed, since a first
     * line's indentation is part of it, in a wider box that does not wrap.
     */
    code?: boolean;
    /** Empty is an answer too, so the choices stay live with nothing typed. */
    optional?: boolean;
    placeholder?: string;
    initial?: string;
    choices: Choice[];
    /** Asked when an operation ends rather than by the key or click just made. */
    arrived?: boolean;
    /** The chosen id and the typed text, or null when dismissed. */
    onAnswer: (choice: string | null, text: string) => void;
  } = $props();

  // Seeded once, then owned by the field. The component is created per question and
  // discarded with it, so there is no later `initial` to track.
  // svelte-ignore state_referenced_locally
  let text = $state(initial);
  let input = $state<HTMLInputElement | HTMLTextAreaElement | null>(null);
  let panel = $state<HTMLElement | null>(null);

  /** True when the field is a box rather than a line, which changes what Enter means. */
  const boxed = $derived(asksText && lines > 1);

  /**
   * The choice the Enter key takes, if any.
   *
   * No fallback to the first choice. A question whose answer destroys something should have no
   * key that answers it: Enter is pressed to dismiss things, and a dialog that reads "this
   * cannot be undone" must not be one of them. Every caller that wants Enter says so.
   */
  const primary = $derived(choices.find((c) => c.primary) ?? null);

  $effect(() => {
    // One that arrived starts on itself: on its field with the text selected, the next key
    // typed for what had the focus replaced the name it suggested.
    if (held) return;
    input?.focus();
    input?.select();
  });

  function answer(id: string | null) {
    onAnswer(id, code ? text : text.trim());
  }

  // A question that arrives on its own meets keys meant for what had the focus: the space typed
  // in the terminal pressed the button it started on, and an Enter answered it unseen, however
  // near the end of a pause it came. It starts on none of its buttons, so no space presses one,
  // and takes no Enter until it has been up, and the keyboard still, for a moment.
  const REST_MS = 500;
  // svelte-ignore state_referenced_locally
  const held = arrived;
  let lastKey = held ? performance.now() : null;

  function stillTyping(): boolean {
    if (lastKey === null) return false;
    const now = performance.now();
    lastKey = now - lastKey < REST_MS ? now : null;
    return lastKey !== null;
  }

  // Every key is one still coming, whatever takes it, so each is counted on its way down, ahead
  // of anything that could: a Tab the trap went round on put the focus on Force push, and a
  // space a moment later pressed it; a file row behind the scrim, given the focus when a
  // staging landed, kept the arrows from the window, and the hold ran out under keys still
  // coming.
  let typing = false;
  function counted() {
    typing = stillTyping();
  }

  // Something behind the scrim with the focus, given it by work that landed under the
  // question: an Enter there is its own, and from a file row it answered Pull and rebase.
  function behind(target: Element | null): boolean {
    return target !== null && target !== document.body && !(panel?.contains(target) ?? false);
  }

  function key(event: KeyboardEvent) {
    // Not a key something ahead of it took, as a menu takes Escape and the palette the Enter
    // that ran a command asking this; nor one on a menu's row, or for a dialog over this one.
    // Each answered the question unseen, or ran its primary from a menu left open over it.
    const target = event.target instanceof Element ? event.target : null;
    if (event.defaultPrevented || target?.closest('[role="menu"]') || topModal() !== panel) {
      return;
    }
    if (event.key === 'Escape') answer(null);
    else if (typing) {
      // What answers, not what is typed: a space in its field and a newline in its box are
      // text, and swallowed they made a name typed quickly come out wrong.
      const field = target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement;
      const newline = boxed && !event.ctrlKey && !event.metaKey;
      if ((event.key === 'Enter' && !newline) || (event.key === ' ' && !field)) {
        event.preventDefault();
      }
      return;
    }
    // In a box, Enter is a newline and Ctrl+Enter is the answer — the same pair the commit
    // panel uses, and the only arrangement in which a body can be typed at all.
    else if (
      event.key === 'Enter' &&
      primary &&
      !behind(target) &&
      (!boxed || event.ctrlKey || event.metaKey)
    ) {
      // A button of the question's own with the focus answers for itself: Tab to Cancel and
      // Enter is Cancel. Answered here, it was the primary from wherever the focus had gone.
      if (event.target instanceof HTMLButtonElement && panel?.contains(event.target)) return;
      answer(primary.id);
    } else return;
    event.preventDefault();
  }

  handBackFocus();
</script>

<svelte:window onkeydowncapture={counted} onkeydown={key} />

<div class="scrim" role="presentation" onclick={() => answer(null)}>
  <!--
    Escape and Enter are bound on the window, so the panel itself needs no key handler; the
    click handler exists only to stop a click inside it reaching the scrim and dismissing.
  -->
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_interactive_supports_focus -->
  <div
    bind:this={panel}
    class="panel"
    class:code
    role="dialog" {@attach modal}
    data-autofocus={held || undefined}
    aria-modal="true"
    aria-label={title}
    onclick={(e) => e.stopPropagation()}
  >
    <h2>{title}</h2>
    {#if detail}<p class="detail">{detail}</p>{/if}
    {#if boxed}
      <textarea
        bind:this={input}
        bind:value={text}
        rows={lines}
        {placeholder}
        aria-label={title}
        spellcheck="false"
        wrap={code ? 'off' : 'soft'}
      ></textarea>
    {:else if asksText}
      <input bind:this={input} bind:value={text} {placeholder} aria-label={title} />
    {/if}
    <div class="choices">
      <!-- The focus starts on the answer Enter gives, so the two agree until it is moved; on
           Cancel where there is none, so a key pressed by habit takes nothing away. -->
      <button class="cancel" data-autofocus={(!held && primary === null) || undefined} onclick={() => answer(null)}>Cancel</button>
      {#each choices as choice (choice.id)}
        <button
          class:primary={choice.id === primary?.id}
          data-autofocus={(!held && choice.id === primary?.id) || undefined}
          class:danger={choice.danger === true}
          disabled={asksText && !optional && text.trim() === ''}
          onclick={() => answer(choice.id)}
        >
          {choice.label}
        </button>
      {/each}
    </div>
  </div>
</div>

<style>
  /* Above every sheet: a question comes from an operation that was running while one opened,
     and at the sheets' own depth the clean-up sheet, later in the page, hid it while Enter
     answered it. */
  .scrim {
    position: fixed; inset: 0; z-index: 35; background: var(--scrim);
    display: flex; justify-content: center; align-items: flex-start; padding-top: max(18vh, var(--dialog-top));
  }
  .panel {
    width: min(440px, 90vw); padding: var(--space-4);
    background: var(--bg-0); border: 1px solid var(--border-strong);
    border-radius: var(--radius-3); box-shadow: var(--elevate-2);
  }
  .panel.code { width: min(900px, 94vw); }
  .panel.code textarea {
    white-space: pre; overflow-x: auto; tab-size: 8;
    font-family: var(--font-mono); font-variant-ligatures: none; font-size: var(--text-sm);
  }
  h2 { margin: 0; font-size: var(--text-lg); font-weight: var(--weight-semibold); color: var(--fg-0); }
  /* `pre-line`, so a detail can put the thing being destroyed on a line of its own and the
     warning on another. Run together they read as one sentence that says neither. */
  .detail {
    margin: var(--space-2) 0 0; font-size: var(--text-base); color: var(--fg-2); line-height: 1.5;
    white-space: pre-line;
  }
  textarea {
    width: 100%; box-sizing: border-box; resize: vertical;
    font: inherit; font-family: var(--mono);
    padding: var(--space-2); margin-top: var(--space-3);
    background: var(--bg-0); color: var(--fg-0);
    border: 1px solid var(--border-strong); border-radius: var(--radius-1);
  }
  textarea:focus { border-color: var(--accent); outline: none; }
  input {
    width: 100%; box-sizing: border-box; font: inherit; font-size: var(--text-md);
    margin-top: var(--space-3); padding: var(--space-2);
    border: 1px solid var(--border-strong); border-radius: var(--radius-1);
    background: var(--bg-0); color: var(--fg-0);
  }
  input:focus { border-color: var(--accent); outline: none; }
  .choices {
    display: flex; justify-content: flex-end; gap: var(--space-2); margin-top: var(--space-4);
  }
  button {
    font: inherit; font-size: var(--text-base); cursor: pointer; padding: var(--space-1) var(--space-3);
    background: var(--bg-1); border: 1px solid var(--border-strong);
    border-radius: var(--radius-1); color: var(--fg-1);
  }
  button:hover:not(:disabled) { background: var(--bg-2); color: var(--fg-0); }
  button:disabled { opacity: 0.5; cursor: default; }
  button.primary:not(:disabled) {
    background: var(--accent); border-color: var(--accent); color: var(--accent-fg);
    font-weight: var(--weight-semibold);
  }
  button.primary:hover:not(:disabled) { background: var(--accent-hover); }
  /* Outlined rather than filled: a solid red button beside a grey Cancel reads as the one to
     press, and this is the one to think about. */
  button.danger:not(:disabled) {
    color: var(--danger); border-color: var(--danger); background: var(--bg-0);
  }
  button.danger:hover:not(:disabled) { background: var(--danger-soft); color: var(--danger); }
  .cancel { margin-right: auto; border-color: transparent; background: var(--bg-0); }
</style>

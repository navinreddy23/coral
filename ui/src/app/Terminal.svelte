<script lang="ts">
  import Icon from './Icon.svelte';
  import Close from './Close.svelte';
  import { onMount, untrack } from 'svelte';
  import { FitAddon } from '@xterm/addon-fit';
  import { WebLinksAddon } from '@xterm/addon-web-links';
  import { Terminal } from '@xterm/xterm';
  import '@xterm/xterm/css/xterm.css';

  import { openInBrowser } from '../ipc/commands';
  import { topModal } from './modal';
  import { keyEventOf, tabJump } from '../state/shortcuts';
  import {
    terminalListen,
    terminalResize,
    terminalWrite,
    type TerminalState,
  } from '../state/terminal.svelte';
  import type { Theme } from '../state/theme.svelte';

  const { session, path, theme, open, active, fontSize = 12, onClose }: {
    session: TerminalState;
    path: string;
    theme: Theme;
    open: boolean;
    /** Whether this pane's repository is the tab on screen. */
    active: boolean;
    onClose: () => void;
    /** The text size in pixels. Changed in place, keeping the scrollback. */
    fontSize?: number;
  } = $props();

  let host = $state<HTMLDivElement | null>(null);
  /**
   * This pane's own shell, not the window's.
   *
   * Several of these are mounted at once — one per repository whose terminal has been shown —
   * so a resize or a paste has to reach the shell behind *this* pane. Read from the state, it
   * reached whichever shell started last.
   */
  let id = $state<number | null>(null);
  let shell = $state('');
  let term: Terminal | null = null;
  let fit: FitAddon | null = null;
  let stop: (() => void) | null = null;
  /** What sends the keys typed here to the shell, taken away when that shell is. */
  let typing: { dispose(): void } | null = null;
  let restarting = false;
  let ended = false;
  /**
   * Which start is the latest. A restart while the first start was still waiting got the same
   * shell back, and both wired the pane to it: every line it printed came out twice.
   */
  let starts = 0;

  /**
   * The palette, read from the page's own tokens.
   *
   * xterm draws to a canvas and cannot use CSS variables, so the theme has to be handed over
   * as literal colours — and re-handed whenever the theme changes, or the terminal stays light
   * in a dark window.
   */
  function palette(): Record<string, string> {
    const style = getComputedStyle(document.documentElement);
    // No literal fallbacks. A second copy of the palette drifts from the first — two of the
    // ones that used to be here were still the lighter text colours from before the contrast
    // pass — and an entry xterm is not given simply keeps its own default, which is a better
    // outcome than a stale one. An empty value here means the stylesheet has not loaded.
    const wanted: Record<string, string> = {
      background: '--bg-0',
      foreground: '--fg-0',
      cursor: '--accent',
      selectionBackground: '--accent-soft',
      black: '--term-black',
      red: '--term-red',
      green: '--term-green',
      yellow: '--term-yellow',
      blue: '--term-blue',
      magenta: '--term-magenta',
      cyan: '--term-cyan',
      white: '--term-white',
      brightBlack: '--term-bright-black',
      brightRed: '--term-bright-red',
      brightGreen: '--term-bright-green',
      brightYellow: '--term-bright-yellow',
      brightBlue: '--term-bright-blue',
      brightMagenta: '--term-bright-magenta',
      brightCyan: '--term-bright-cyan',
      brightWhite: '--term-bright-white',
    };
    const theme: Record<string, string> = {};
    for (const [slot, name] of Object.entries(wanted)) {
      const value = style.getPropertyValue(name).trim();
      if (value !== '') theme[slot] = value;
    }
    return theme;
  }

  async function send(size: { cols: number; rows: number }) {
    if (id !== null) await terminalResize(id, size.cols, size.rows);
  }

  onMount(() => {
    if (!host) return;
    term = new Terminal({
      fontFamily: getComputedStyle(document.documentElement)
        .getPropertyValue('--font-mono')
        .trim(),
      // svelte-ignore state_referenced_locally
      fontSize,
      // Deep enough to scroll back through a long log or a rebase todo.
      scrollback: 10_000,
      cursorBlink: true,
      // A block cursor over software rendering costs nothing and is easier to find.
      cursorStyle: 'block',
      theme: palette(),
      // The palette is tuned, but a program can ask for any colour, and a 256-colour yellow on
      // the light ground is unreadable. xterm lifts a cell short of this, and halves it for dim
      // text, which is meant to read as dim.
      minimumContrastRatio: 4.5,
      allowProposedApi: true,
    });
    fit = new FitAddon();
    term.loadAddon(fit);
    // A url printed by git — a merge request link, a hook's advice — opens in the browser
    // rather than doing nothing.
    term.loadAddon(new WebLinksAddon((_, uri) => void openInBrowser(uri)));
    term.open(host);
    // F6 leaves the pane for the next one, the only way out that is not closing it: the shell
    // has Tab. Declined here, xterm lets the key reach the window instead of the shell. So
    // does Ctrl with a digit, the tab of that number: xterm made Ctrl+3 an Escape and Ctrl+8 a
    // Delete in the shell, and no tab changed.
    term.attachCustomKeyEventHandler(
      (event) => event.key !== 'F6' && tabJump(keyEventOf(event)) === null,
    );
    fit.fit();

    void begin();

    // The pane is resized by dragging its edge and by the window changing; both land here.
    const observer = new ResizeObserver(() => {
      fit?.fit();
      if (term) void send({ cols: term.cols, rows: term.rows });
    });
    observer.observe(host);

    return () => {
      observer.disconnect();
      stop?.();
      typing?.dispose();
      term?.dispose();
      term = null;
    };
  });

  /**
   * Re-themed rather than rebuilt: rebuilding would lose the scrollback and whatever is typed.
   *
   * The prop is what makes this run again. Reading `data-theme` off the root element instead
   * looked equivalent and was not — a DOM attribute is not tracked, so the effect fired once at
   * mount and never after, and a terminal opened in one theme stayed in it while the window
   * around it changed.
   */
  $effect(() => {
    void theme;
    if (term) term.options.theme = palette();
  });

  // The pane outlives the terminal being put away, so what mounting it did, the next showing
  // has to: take the keys, and start a shell again if the last one exited. Putting it away
  // gives the keys back, or they would go on into a shell nobody can see.
  let wasOpen = untrack(() => open);
  $effect(() => {
    const now = open;
    if (now && !wasOpen && untrack(() => active)) void showAgain();
    if (!now && wasOpen && host?.contains(document.activeElement)) term?.blur();
    wasOpen = now;
  });

  async function showAgain() {
    if (ended) await restart();
    else takeKeys();
  }

  // A dialog open over the window keeps them: the pane shown again by a tab switch under
  // Preferences took the focus behind it, and what was typed next went to a shell nobody saw.
  // So does a menu, which is no dialog: the Enter meant for its row went to the shell.
  function takeKeys() {
    if (topModal() === undefined && document.querySelector('[role="menu"]') === null) term?.focus();
  }

  /** A new size refits the grid and tells the shell how many columns it now has. */
  $effect(() => {
    const size = fontSize;
    if (!term || term.options.fontSize === size) return;
    term.options.fontSize = size;
    fit?.fit();
    void send({ cols: term.cols, rows: term.rows });
  });

  /**
   * Starts the shell and wires this pane to it.
   *
   * Its own function because restarting runs it a second time; `onMount` runs once, and the
   * pane stays mounted for as long as its tab does.
   */
  async function begin() {
    const mine = ++starts;
    const opened = await session.start(path, term?.cols ?? 80, term?.rows ?? 24);
    if (mine !== starts) return;
    // A start that failed is tried again at the next showing, as an exit is.
    if (opened === null) ended = true;
    if (opened === null || !term) return;
    id = opened.id;
    shell = opened.shell;
    ended = false;
    // A shell a restart has replaced says nothing over the one that took its place, neither
    // what it wrote before it was let go nor that it ended.
    const listening = await terminalListen(
      opened.id,
      (text) => {
        if (mine === starts) term?.write(text);
      },
      () => {
        if (mine !== starts) return;
        term?.writeln('\r\n\x1b[2m[the shell exited]\x1b[0m');
        ended = true;
        // Keys typed under it went to the shell that had gone.
        typing?.dispose();
        typing = null;
        id = null;
        void session.stop(path, opened.id);
      },
    );
    // The pane can go while the listener is being registered — a tab switch, a repository that
    // closes underneath it. Checked again here rather than only above: without it the next
    // line reads `onData` off a disposed terminal and throws, and the listener stays
    // subscribed, writing into a pane nobody can see.
    if (!term || mine !== starts) {
      listening();
      return;
    }
    stop?.();
    stop = listening;
    // A shell that exits at once sends its end as soon as it is listened to, which can be
    // before the listening is answered: it has said so already, and takes no keys.
    if (ended) return;
    typing?.dispose();
    typing = term.onData((data) => void terminalWrite(opened.id, data));
    takeKeys();
  }

  /**
   * Ends the shell and starts another.
   *
   * The way a changed shell or a changed set of startup files is applied. Hiding the pane does
   * not do it: a shell outlives the pane on purpose, so that moving between tabs does not throw
   * away a half-typed command, which also means the settings screen cannot promise that closing
   * the pane picks up a new setting.
   */
  async function restart() {
    // A second press while the first is still ending the old shell started the new one at
    // once, and the first then wrote its reset over the new shell's prompt.
    if (restarting) return;
    restarting = true;
    try {
      stop?.();
      stop = null;
      typing?.dispose();
      typing = null;
      id = null;
      await session.stop(path);
      // The pane went while the old shell ended, its tab closed: a shell started now would run
      // with no tab to end it.
      if (!term) return;
      // A full reset written in turn, after whatever of the old shell is still queued, rather
      // than reset(), which leaves the writes it was handed and the parser as they were: a
      // flood was drawn over the new shell, and a string left open took its prompt.
      term?.write('\x1bc');
      await begin();
    } finally {
      restarting = false;
    }
  }

  function copy() {
    const selected = term?.getSelection() ?? '';
    if (selected !== '') void navigator.clipboard.writeText(selected);
  }

  async function paste() {
    const text = await navigator.clipboard.readText();
    if (text !== '' && id !== null) await terminalWrite(id, text);
  }

  /**
   * Copy and paste on the shortcuts a terminal uses.
   *
   * Ctrl-C has to stay interrupt, which is why every terminal moves copy to Ctrl-Shift-C; the
   * webview would otherwise take both for its own.
   */
  function key(event: KeyboardEvent) {
    if (!event.ctrlKey || !event.shiftKey) return;
    if (event.key === 'C') {
      copy();
      event.preventDefault();
    } else if (event.key === 'V') {
      void paste();
      event.preventDefault();
    }
  }
</script>

<section class="terminal" data-panel="terminal">
  <header>
    <span class="title">Terminal</span>
    <span class="shell mono">{shell}</span>
    <span class="spacer"></span>
    <div class="dock" role="group" aria-label="Where the terminal sits">
      <button
        class:on={session.dock === 'bottom'}
        title="Dock to the bottom"
        onclick={() => session.setDock('bottom')}
      >
        ▁
      </button>
      <button
        class:on={session.dock === 'right'}
        title="Dock to the right"
        onclick={() => session.setDock('right')}
      >
        ▕
      </button>
    </div>
    <button
      class="again"
      onclick={() => void restart()}
      title="Start the shell again, with the settings as they are now"
      aria-label="Start the shell again"
    >
      <Icon name="restart" size={13} />
    </button>
    <Close label="Hide the terminal" onclick={onClose} />
  </header>

  {#if session.error}
    <p class="error">{session.error}</p>
  {/if}
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <div class="host" bind:this={host} onkeydown={key} role="application" aria-label="Terminal"></div>
</section>

<style>
  .terminal {
    display: flex; flex-direction: column; min-width: 0; min-height: 0;
    background: var(--bg-0);
  }
  header {
    display: flex; align-items: center; gap: var(--space-2);
    height: 24px; flex: 0 0 auto; padding: 0 var(--space-2);
    background: var(--bg-1); border-bottom: 1px solid var(--border);
    font-size: var(--text-sm); color: var(--fg-2);
  }
  .title { font-weight: var(--weight-semibold); }
  .shell { font-size: var(--text-xs); }
  .spacer { flex: 1; }
  .dock { display: flex; gap: 2px; }
  header button {
    font: inherit; cursor: pointer; padding: 0 var(--space-2); line-height: 18px;
    background: none; border: 0; border-radius: var(--radius-1); color: var(--fg-2);
  }
  header button:hover { background: var(--bg-2); color: var(--fg-0); }
  header button.on { background: var(--bg-3); color: var(--fg-0); }
  .error { margin: 0; padding: var(--space-2); font-size: var(--text-sm); color: var(--danger); }
  /* xterm measures itself against this box, so it must have a size of its own rather than
     being sized by the terminal it contains. */
  .host { flex: 1; min-height: 0; min-width: 0; padding: var(--space-1) var(--space-2); }
</style>

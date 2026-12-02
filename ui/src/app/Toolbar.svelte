<script lang="ts">
  import { t } from '../state/locale.svelte';
  import Icon from './Icon.svelte';
  import Close from './Close.svelte';
  import type { IconName } from './icon';
  import { keysOf } from '../state/shortcuts';
  import type { PanelState } from '../state/views.svelte';

  const {
    repo,
    path,
    submodule,
    branch,
    busy,
    comparing,
    terminalOpen,
    leftPanel,
    stashes,
    dirty,
    unborn = false,
    remoteless = false,
    journal,
    rightPanel,
    rightPanelUsable,
    onAction,
    onLeaveSubmodule,
    onPullMenu,
    onPushMenu,
  }: {
    repo: string;
    /** Where the repository is on disk. Shown on the crumb rather than in the title bar. */
    path: string;
    /** The submodule being looked at inside this tab, or null for the repository itself. */
    submodule: string | null;
    branch: string;
    busy: boolean;
    /** Whether two commits are picked, which is what decides what the patch button does. */
    comparing: boolean;
    terminalOpen: boolean;
    /** How much of the left panel is showing, which is what its own button draws. */
    leftPanel: PanelState;
    /**
     * How many stashes there are, and whether the working copy has anything in it.
     *
     * Both buttons need something to act on. Pop with nothing stashed answered "stash@{0} is
     * not a valid reference" — git's name for a thing the reader never typed, about a stash
     * the panel beside the button already says does not exist. Stash with a clean working copy
     * answered "No local changes to save" and did nothing at all.
     */
    stashes: number;
    dirty: boolean;
    /** No commit yet, which leaves git nothing to stash against. */
    unborn?: boolean;
    /** No remote configured, so there is nowhere to fetch from or push to. */
    remoteless?: boolean;
    /**
     * What undo and redo would act on, or null when there is nothing.
     *
     * Both buttons need something to act on, like Stash and Pop beside them. Offered whatever
     * the journal held, pressing one on a repository nothing had happened in answered "cannot
     * redo: nothing to redo" from a control that had looked available. Naming the entry is the
     * other half: "Undo" alone does not say what is about to be taken back.
     */
    journal: { undo: string | null; redo: string | null };
    /** The right panel has two states, not three: it holds one thing, so it has no rail. */
    rightPanel: boolean;
    /**
     * Whether the right panel can be shown at all.
     *
     * A stopped merge takes the whole centre and suppresses it, so the button would otherwise
     * be a control that visibly does nothing.
     */
    rightPanelUsable: boolean;
    onAction: (name: string) => void;
    onLeaveSubmodule: () => void;
    /** Opens the choice of how a pull should integrate, at the caret. */
    onPullMenu: (event: MouseEvent) => void;
    /** Opens the choice of what a push should send, at the caret. */
    onPushMenu: (event: MouseEvent) => void;
  } = $props();

  interface Action {
    name: string;
    label: string;
    icon: IconName;
    hint: string;
    /** The binding in `shortcuts.ts` whose keys belong in the tooltip, where there is one. */
    binding?: string;
    /**
     * Whether the thing this shows is showing, for a control that turns something on and off.
     *
     * It changes the tooltip's verb — a button that says "hide" while the thing is already
     * hidden is worse than one that says nothing — and it is what a screen reader is told.
     */
    on?: boolean;
    /**
     * What pressing it does, where "hide" and "show" are not the whole story.
     *
     * The left panel has three states, so its button is a cycle rather than a toggle and the
     * tooltip is the only thing that can say which way round it goes.
     */
    does?: string;
    disabled?: boolean;
  }

  /**
   * Grouped as git groups them: history, then the remote, then the working copy, with the
   * terminal in a group of its own because it acts on none of them. A rule is drawn between
   * groups rather than extra space, so the groups stay told apart on a narrow window.
   *
   * Preferences do not act on the repository, which is why they sit in the window's own chrome
   * beside the theme switch instead.
   */
  const NO_REMOTE = 'No remote yet: add one in the side panel';

  const groups = $derived<Action[][]>([
    [
      {
        name: 'undo',
        label: t('toolbar.undo'),
        icon: 'undo',
        hint: journal.undo ?? 'Nothing to undo',
        binding: 'undo',
        disabled: journal.undo === null,
      },
      {
        name: 'redo',
        label: t('toolbar.redo'),
        icon: 'redo',
        hint: journal.redo ?? 'Nothing to redo',
        binding: 'redo',
        disabled: journal.redo === null,
      },
    ],
    [
      // Off without a remote: fetching then did nothing and said nothing, and pushing answered
      // with git's "No configured push destination".
      {
        name: 'fetch',
        label: t('toolbar.fetch'),
        icon: 'fetch',
        hint: remoteless ? NO_REMOTE : 'and prune',
        binding: 'fetch.all',
        disabled: remoteless,
      },
      {
        name: 'pull',
        label: t('toolbar.pull'),
        icon: 'pull',
        hint: remoteless ? NO_REMOTE : 'fast-forward only',
        disabled: remoteless,
      },
      {
        name: 'push',
        label: t('toolbar.push'),
        icon: 'push',
        hint: remoteless ? NO_REMOTE : 'setting the upstream if needed',
        disabled: remoteless,
      },
    ],
    [
      {
        name: 'branch',
        label: t('toolbar.branch'),
        icon: 'branch',
        hint: 'create one here',
        binding: 'branch.create',
      },
      {
        name: 'stash',
        label: t('toolbar.stash'),
        icon: 'stashPush',
        hint: unborn
          ? 'Make the first commit before stashing'
          : dirty
            ? 'put the working copy aside'
            : 'Nothing to stash',
        disabled: !dirty || unborn,
      },
      {
        name: 'pop',
        label: t('toolbar.pop'),
        icon: 'stashPop',
        hint: stashes > 0 ? 'apply the latest stash and drop it' : 'Nothing stashed',
        disabled: stashes === 0,
      },
      {
        name: 'patch',
        label: t('toolbar.patch'),
        icon: 'patch',
        hint: comparing
          ? 'write the commits between the two picked ones out as files'
          : 'apply a patch file somebody sent',
      },
    ],
    [
      {
        name: 'terminal',
        label: t('toolbar.terminal'),
        icon: 'terminal',
        hint: 'a shell in this repository',
        binding: 'terminal',
        on: terminalOpen,
      },
    ],
  ]);

  /**
   * What the left panel's button draws and does, in each of the panel's three states.
   *
   * Open minimises, minimised hides, hidden opens: three presses come back to where they
   * started, and the glyph says which of the three it is at rather than only whether the panel
   * is there.
   */
  const LEFT: Record<PanelState, { icon: IconName; does: string }> = {
    open: { icon: 'panelLeft', does: 'Minimise' },
    rail: { icon: 'panelLeftRail', does: 'Hide' },
    hidden: { icon: 'panelLeftOff', does: 'Show' },
  };

  const parts = $derived<Action[]>([
    {
      name: 'panel.left',
      label: t('toolbar.leftPanel'),
      icon: LEFT[leftPanel].icon,
      hint: 'branches, tags and stashes',
      binding: 'panel.left',
      on: leftPanel !== 'hidden',
      does: LEFT[leftPanel].does,
    },
    {
      name: 'panel.right',
      label: t('toolbar.rightPanel'),
      icon: rightPanel ? 'panelRight' : 'panelRightOff',
      hint: rightPanelUsable
        ? 'the commit, or what you are about to commit'
        : 'the conflict tool has the whole window until it is settled',
      binding: 'panel.detail',
      on: rightPanel,
      disabled: !rightPanelUsable,
    },
  ]);

  /**
   * What a button says when the pointer rests on it.
   *
   * The name comes first: on a narrow window, and on the panel toggles always, this is the
   * only place the word appears.
   */
  function tip(action: Action): string {
    const keys = action.binding === undefined ? null : keysOf(action.binding);
    const verb = action.does ?? (action.on === true ? 'Hide' : 'Show');
    const name = action.on === undefined
      ? action.label
      : `${verb} the ${action.label.toLowerCase()}`;
    return `${name} — ${action.hint}${keys === null ? '' : ` (${keys})`}`;
  }

  /** The last path segment, which is what a submodule is called. */
  const crumb = $derived(submodule?.split('/').filter(Boolean).at(-1) ?? null);
</script>

<div class="toolbar" class:deep={submodule !== null}>
  <!--
    The repository, the submodule being looked at inside it, then the branch. The submodule
    carries its own way out, since it is a step into the tab rather than a tab of its own.
  -->
  <!--
    Wide enough for what it holds, and no wider.

    A fixed width is what stops the actions moving whenever the branch name changes. A
    submodule adds a third step and a way out of it, and at the width set for two all three
    labels came out cut — "REPOSIT…", "SUBMOD…", "BRAN…". This follows the one thing that
    genuinely changes what the row has to hold, and it changes only when the reader steps into
    a submodule or back out of one.
  -->
  <div class="where" style:--crumb={submodule === null ? '240px' : '370px'}>
    <span class="step" title={path}>
      <span class="label">{t('toolbar.crumb.repository')}</span>
      <span class="value">{repo}</span>
    </span>
    {#if crumb}
      <span class="sep"><Icon name="chevronRight" size={12} /></span>
      <span class="step sub">
        <Close quiet label={t('toolbar.backTo', { repo })} onclick={onLeaveSubmodule} />
        <span class="kind" aria-hidden="true"><Icon name="folder" size={12} /></span>
        <span class="col">
          <span class="label">{t('toolbar.crumb.submodule')}</span>
          <span class="value" title={submodule}>{crumb}</span>
        </span>
      </span>
    {/if}
    <span class="sep"><Icon name="chevronRight" size={12} /></span>
    <span class="step">
      <span class="label">{t('toolbar.crumb.branch')}</span>
      <span class="value">{branch}</span>
    </span>
  </div>

  <div class="actions">
    {#each groups as group, i (i)}
      {#if i > 0}<span class="rule" aria-hidden="true"></span>{/if}
      {#each group as action (action.name)}
        {#if action.name === 'pull' || action.name === 'push'}
          <!-- How a pull integrates is a real choice, and it belongs on the button that would
               otherwise make it silently. Tags do not travel with a push; git sends them only
               when they are asked for. -->
          <div class="split">
            {@render button(action)}
            <button
              class="caret"
              disabled={busy || remoteless}
              title={t(action.name === 'pull' ? 'toolbar.pullMenu' : 'toolbar.pushMenu')}
              onclick={action.name === 'pull' ? onPullMenu : onPushMenu}
            >
              <Icon name="chevronDown" size={12} />
            </button>
          </div>
        {:else}
          {@render button(action)}
        {/if}
      {/each}
    {/each}
  </div>

  <div class="trailing">
    {#each parts as part (part.name)}
      <button
        class="action"
        disabled={part.disabled}
        title={tip(part)}
        aria-label={part.label}
        aria-pressed={part.on}
        onclick={() => onAction(part.name)}
      >
        <Icon name={part.icon} size={18} />
      </button>
    {/each}
  </div>
</div>

{#snippet button(action: Action)}
  <!-- The terminal is the window's, not the repository's, so a running action leaves it be. -->
  <button
    class="action labelled"
    class:on={action.name === 'terminal' && action.on}
    disabled={(busy && action.name !== 'terminal') || action.disabled === true}
    title={tip(action)}
    aria-label={action.label}
    aria-pressed={action.on}
    onclick={() => onAction(action.name)}
  >
    <Icon name={action.icon} size={20} />
    <span class="caption">{action.label}</span>
  </button>
{/snippet}

<style>
  /*
   * Three columns, the outer two of equal width whatever they hold, so the palette sits on the
   * window's centre line and nothing beside it can move it. With the outer columns sized to
   * their content instead, stepping into a submodule pushed every button 80 to 150 pixels to
   * the right on a window narrower than 1440.
   */
  .toolbar {
    display: grid; grid-template-columns: minmax(0, 1fr) auto minmax(0, 1fr); align-items: center;
    gap: var(--space-4);
    height: var(--toolbar-h); box-sizing: border-box; padding: 0 var(--space-4);
    background: var(--bg-1);
  }
  /*
   * No wider than the steps it has need, and narrower when the window is: the names elide, and
   * each carries the whole of itself in its tooltip. A submodule's third step raises the cap.
   */
  .where {
    display: flex; align-items: center; gap: var(--space-2);
    max-width: var(--crumb); min-width: 0; overflow: hidden;
  }
  .step, .col { display: flex; flex-direction: column; line-height: 1.15; min-width: 0; }
  .step.sub { flex-direction: row; align-items: center; gap: var(--space-1); }
  /*
   * The two lines of the breadcrumb paint their own background, like every other text surface
   * in the window: on a composited layer WebKit antialiases with subpixel precision only where
   * it knows what is behind, and the branch name here is the boldest text in the toolbar, so
   * it is where the fallback to grayscale shows first.
   */
  .label, .value { background: var(--bg-1); }
  /* Clipped like the value under it. Only the value was, so in a narrow window the crumb's
     label overflowed its own box and painted over the next one: "REPOSITORY" and "BRANCH"
     came out as "REPOSITOR'BRANCH". */
  .label {
    font-size: var(--text-xs); text-transform: uppercase; letter-spacing: var(--tracking-label);
    color: var(--fg-2); overflow: hidden; text-overflow: ellipsis; white-space: nowrap;
  }
  /* Wide enough for a real branch name. `gitlab-ci-local-support` is 23 characters and came
     out clipped at 14em; the column shrinks, so a name longer than the window can hold still
     elides rather than pushing the actions off the row.
     The line box has to hold the whole face, not just the x-height: eliding needs
     `overflow: hidden`, and at 1.15 that clipped the tails off `g`, `p` and `y`. */
  .value {
    font-size: var(--text-md); font-weight: var(--weight-semibold); line-height: 1.45; color: var(--fg-0);
    max-width: 22em; overflow: hidden; text-overflow: ellipsis; white-space: nowrap;
  }
  .sep { color: var(--border-strong); flex: 0 0 auto; display: flex; align-items: center; }
  /* What the submodule step is when its label is not there to say so: the sidebar's own glyph
     for submodules. Without it "hands › × lib › main" read as a path, the × as removing lib. */
  .kind { display: none; color: var(--fg-2); flex: 0 0 auto; }

  .actions { display: flex; align-items: center; gap: 2px; }
  /* A rule rather than a gap: the groups have to stay told apart on a window narrow enough
     that spacing would be the first thing squeezed. */
  .rule {
    width: 1px; height: 28px; margin: 0 var(--space-2);
    background: var(--border); flex: 0 0 auto;
  }
  .trailing { justify-self: end; display: flex; align-items: center; gap: 2px; }

  .action {
    display: flex; align-items: center; justify-content: center;
    width: 32px; height: 32px; padding: 0; cursor: pointer;
    font: inherit;
    background: var(--bg-1); border: 0; border-radius: var(--radius-1);
    color: var(--fg-1);
    transition: background var(--fast) var(--ease), color var(--fast) var(--ease);
  }
  /* The word under the glyph, as a desktop toolbar sets it: the glyph is what the eye finds
     again, the word is what makes it mean something the first time. The whole stack is the
     target, so it is as easy to hit as the row is tall. */
  .action.labelled {
    flex-direction: column; justify-content: flex-start; gap: 2px;
    width: auto; min-width: 48px; height: 44px; padding: 5px 6px 4px;
  }
  .caption {
    font-size: var(--text-xs); font-weight: var(--weight-medium); line-height: 13px;
    white-space: nowrap;
  }
  .action:hover:not(:disabled) { background: var(--bg-2); color: var(--fg-0); }
  /* Pressed reads as pressed rather than as another hover: the surface goes under the page
     instead of above it. */
  .action:active:not(:disabled) { background: var(--bg-3); transition: none; }
  /*
   * A toggle that is on stays lit, so the terminal button says whether the pane is showing, and
   * stays lit under the pointer: going grey there showed it as off just before the click that
   * turns it off. The word stays in the ordinary ink, so the lit tile is not the loudest thing
   * on the bar.
   */
  .action.on { background: var(--accent-soft); color: var(--accent-ink); }
  .action.on:hover:not(:disabled), .action.on:active:not(:disabled) {
    background: color-mix(in srgb, var(--accent) 22%, var(--bg-1)); color: var(--accent-ink);
  }
  .action.on .caption { color: var(--fg-1); }
  .action:disabled { cursor: default; opacity: 0.5; }

  /*
   * A button with a choice attached. The caret hugs its own button and keeps a gap after it,
   * since a caret midway between Pull and Push read as belonging to either. The two light
   * together under the pointer, so they read as one control, with a rule and a darker caret
   * saying which half the click lands in. The chevron sits on the glyph's line rather than the
   * stack's middle, and the caret is wide enough to hit on purpose.
   */
  .split { display: flex; margin-right: 4px; }
  .split .action.labelled {
    min-width: 40px; padding-right: 0;
    border-top-right-radius: 0; border-bottom-right-radius: 0;
  }
  .caret {
    display: flex; align-items: flex-start; justify-content: flex-start;
    width: 24px; height: 44px; padding: 9px 0 0 2px; cursor: pointer;
    font: inherit; background: var(--bg-1); border: 0;
    border-radius: 0 var(--radius-1) var(--radius-1) 0;
    color: var(--fg-2);
    transition: background var(--fast) var(--ease), color var(--fast) var(--ease);
  }
  .split:hover .action:not(:disabled), .split:hover .caret:not(:disabled) {
    background: var(--bg-2); color: var(--fg-0);
  }
  .split:hover .caret:not(:disabled) { box-shadow: inset 1px 0 0 var(--border-strong); }
  .split .caret:hover:not(:disabled) { background: var(--bg-3); }
  .caret:disabled { opacity: 0.5; cursor: default; }

  /*
   * Narrower, the palette first gives up the air around each caption, then the captions
   * themselves, so the breadcrumb keeps room for a repository and a branch; the name stays in
   * the tooltip and in what a screen reader is told. Measured with German captions, the widest.
   */
  /* A submodule's crumb is three steps, about 290px, and below this the centred palette leaves
     it less than that with German captions: the names stay, the small labels over them go
     rather than being cut. */
  @media (max-width: 1319px) {
    .toolbar.deep .label { display: none; }
    .toolbar.deep .kind { display: flex; }
  }
  @media (max-width: 1239px) {
    .action.labelled { min-width: 44px; padding-inline: 3px; }
    .split .action.labelled { min-width: 38px; padding-right: 0; }
    .rule { margin: 0 var(--space-1); }
  }
  @media (max-width: 1079px) {
    .toolbar { gap: var(--space-3); padding: 0 var(--space-3); }
    .caption { display: none; }
    .action.labelled, .split .action.labelled {
      justify-content: center; min-width: 0; width: 32px; height: 32px; padding: 0;
    }
    .caret { height: 32px; padding: 0 0 0 1px; align-items: center; }
  }
</style>

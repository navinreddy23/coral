<script lang="ts">
  import { tick, untrack } from 'svelte';
  import { codeOf, messageOf } from '../ipc/error';
  import {
    covers,
    hasFlag,
    localRow,
    oidOf,
    RowFlag,
    widestLane,
    type Frame,
  } from '../graph/frame';
  import GraphCanvas from '../graph/GraphCanvas.svelte';
  import Splitter from './Splitter.svelte';
  import { fitColumns, fitPanels, PANE_LIMITS, PanesState } from '../state/panes.svelte';
  import { SectionsState } from '../state/sections.svelte';
  import DiffView from './DiffView.svelte';
  import { inTheWay, refusedToRebase } from './overwrite';
  import { movesHead } from './head';
  import { DiffState } from '../state/diff.svelte';
  import { SyntaxState } from '../state/syntax.svelte';
  import { GrepState } from '../state/grep.svelte';
  import Grep from './Grep.svelte';
  import { HostingState } from '../state/hosting.svelte';
  import {
    commitDetail,
    commitTemplate,
    openInBrowser,
    patchRangeSize,
    remoteHasTag,
    branchSetUpstream,
    branchUnsetUpstream,
    branchesMerged,
    ignore,
    stopTracking,
    lfsKept,
    commitNote,
    setNote,
    pickPatchFiles,
    revAncestry,
    unpushedMerges,
    forcePlan,
    type PullRequest,
  } from '../ipc/commands';
  import type { Ancestry, BlobSide, ForcePlan, Verdict } from '../ipc/types';
  import { chooseSavePath, saveBlob } from '../ipc/blob';
  import { ActionsState } from '../state/actions.svelte';
  import { CommitState } from '../state/commit.svelte';
  import { SpellingState } from '../state/spelling.svelte';
  import MergeTool from './MergeTool.svelte';
  import BisectBar from './BisectBar.svelte';
  import NewRequest from './NewRequest.svelte';
  import Review from './Review.svelte';
  import type { ActionContext, CustomAction, DiffOf } from '../ipc/commands';
  import { locale, resolveLanguage } from '../state/locale.svelte';
  import { stepZoom } from './zoom';
  import { setZoom } from '../ipc/window';
  import { forgeOf } from './forge';
  import { holdsBranch, quoteRequest } from './request';
  import { ReviewState } from '../state/review.svelte';
  import { MergeState } from '../state/merge.svelte';
  import RebasePicker from './RebasePicker.svelte';
  import { RebaseState } from '../state/rebase.svelte';
  import Palette, { type Command } from './Palette.svelte';
  import Cleanup from './Cleanup.svelte';
  import StatusBar from './StatusBar.svelte';
  import HostAccount from './HostAccount.svelte';
  import Ask, { type Choice } from './Ask.svelte';
  import {
    MERGE_KEPT,
    branchRefusal,
    forceQuestion,
    pullAnswering,
    refusedRefs,
    type PushedFrom,
    type RemoteBranch,
  } from './refusal';
  import Preferences from './Preferences.svelte';
  import ProfileChip from './ProfileChip.svelte';
  import Transfer from './Transfer.svelte';
  import { TransferState } from '../state/transfer.svelte';
  import { onTransfer } from '../ipc/transfer';
  import { ProfilesState } from '../state/profiles.svelte';
  import { repoIdentity } from '../ipc/profiles';
  import type { HostKey, IdentityScopes } from '../ipc/types';
  import Menu, { type MenuItem } from './Menu.svelte';
  import { openDialogs, openedSince, topModal } from './modal';
  import { closeMenus } from './menus';
  import { branchPush, pushedBranch } from './push';
  import HostMark, { hostOf, type HostMarkKind } from './HostMark.svelte';
  import RefMark from './RefMark.svelte';
  import Toasts from './Toasts.svelte';
  import Splash from './Splash.svelte';
  import Gone from './Gone.svelte';
  import Start from './Start.svelte';
  import Remotes from './Remotes.svelte';
  import Activity from './Activity.svelte';
  import Recover from './Recover.svelte';
  import { ReflogState } from '../state/reflog.svelte';
  import { ActivityState } from '../state/activity.svelte';
  import { StashesState } from '../state/stashes.svelte';
  import { StartState } from '../state/start.svelte';
  import { FindState, inChanges } from '../state/find.svelte';
  import { BisectState } from '../state/bisect.svelte';
  import { AvatarState } from '../state/avatars.svelte';
  import type { PlacedStash } from '../ipc/stash';
  import { ExperimentalState } from '../state/experimental.svelte';
  import SubmodulePanel from './Submodule.svelte';
  import NewSubmodule, { type SubmoduleRequest } from './NewSubmodule.svelte';
  import { RemotesState } from '../state/remotes.svelte';
  import { outcomeToast, ToastsState } from '../state/toasts.svelte';
  import { copyText } from './clipboard';
  import { onRepoChanged, unwatchRepo, watchRepo, type RepoChanged } from '../ipc/watch';
  import { heldFor } from '../state/change';
  import Terminal from './Terminal.svelte';
  import { TerminalState } from '../state/terminal.svelte';
  import { SigningState } from '../state/signing.svelte';
  import { RepoConfigState } from '../state/repoconfig.svelte';
  import { ToolsState } from '../state/tools.svelte';
  import { RequestsState } from '../state/requests.svelte';
  import { AssistState } from '../state/assist.svelte';
  import { SshState } from '../state/ssh.svelte';
  import { laneColour } from './lane';
  import { baseName, beside, elideRef } from './path';
  import { askUntilAccepted, nameWasRefused, withRefusal } from './prompt';
  import { checkoutOf, divergence, remoteOf, upstreamRef, withoutRemote } from './refname';
  import { ignoreChoices, type Ignored } from './ignoring';
  import { splitPrefix } from './subject';
  import { orderRefs, pillChars, pillNamed } from './pill';
  import {
    checkoutItems,
    combineItems,
    resetItem,
    type ResetModes,
    type RevisionActions,
  } from './revision';
  import { count, discardWords, partWords } from './discard';
  import { bandWidth, columnWidth, laneToken } from '../graph/column';
  import { shortAge } from './age';
  import { initialsOf } from '../graph/initials';
  import type { Action, JournalView, Listing, TakeFrom } from '../ipc/commands';
  import {
    DEFAULT_METRICS,
    metricsFor,
    firstRowFor,
    isCompressed,
    maxScroll,
    GRAPH_COLUMN_PX,
    listTop,
    REFS_COLUMN_PX,
    rowsPerScreen,
    spacerHeight,
  } from '../graph/layout';
  import {
    commitUrl,
    graphRowOf,
    initialRepo,
    open,
    pickDirectory,
    pickGitProgram,
    pickRepository,
    repoJournal,
  } from '../ipc/commands';
  import { GraphState } from '../state/graph.svelte';
  import { RefsState } from '../state/refs.svelte';
  import { front } from '../state/front';
  import { ScopeState } from '../state/scope.svelte';
  import Icon from './Icon.svelte';
  import Close from './Close.svelte';
  import Mark from './Mark.svelte';
  import Border from './Border.svelte';
  import {
    close as shut,
    isDecorated,
    isMaximized,
    minimize as minimise,
    onResized,
    setDecorations,
    startDragging,
    toggleMaximize as toggleMaximise,
  } from '../ipc/window';
  import { ThemeState, type ThemeChoice } from '../state/theme.svelte';
  import { SelectionState, type Named, type Picked } from '../state/selection.svelte';
  import { LfsState } from '../state/lfs.svelte';
  import { lfsAvailable } from '../ipc/start';
  import { WorktreeState } from '../state/worktree.svelte';
  import { WorktreesState } from '../state/worktrees.svelte';
  import Staging from './Staging.svelte';
  import Details from './Details.svelte';
  import Sidebar from './Sidebar.svelte';
  import TitleStrip from './TitleStrip.svelte';
  import Rail from './Rail.svelte';
  import { TabsState, type Session } from '../state/tabs.svelte';
  import { PutAway } from '../state/putaway';
  import { ViewsState, type PanelState } from '../state/views.svelte';
  import { UpdateState } from '../state/update.svelte';
  import { AutoFetchState } from '../state/autofetch.svelte';
  import { isTextTarget, keyEventOf, resolve, tabJump, type Binding } from '../state/shortcuts';
  import { land, landOn, placeOf, stayOn } from './rows';
  import { cycleRegion } from './region';
  import Shortcuts from './Shortcuts.svelte';
  import TabBar from './TabBar.svelte';
  import Toolbar from './Toolbar.svelte';
  import { everyRepository, keyOf } from './sshchoice';
  import type {
    CommitMeta,
    RepoInfo,
    StatusEntry,
    Submodule,
    SubmoduleRevision,
    SubmoduleSsh,
    Worktree,
  } from '../ipc/types';
  import { submoduleRevision, submoduleSsh } from '../ipc/commands';
  import type { PlacedRef } from '../state/refs.svelte';

  // Every remembered view choice lives here, so a toggle is a preference rather than a mode
  // the window forgets on the next launch.
  const views = new ViewsState();
  const graph = new GraphState();
  graph.order = views.current.graphOrder;
  const theme = new ThemeState();
  const refs = new RefsState();
  const scope = new ScopeState();
  const selection = new SelectionState();
  const worktree = new WorktreeState();
  const worktrees = new WorktreesState();
  let showWip = $state(false);

  /**
   * Whether the panel is showing the working copy.
   *
   * In a repository with nothing committed it always is: there is no commit to select, so the
   * panel would otherwise offer to show one, under a graph saying "the panel on the right
   * makes the first commit" — which was the first thing a stranger read, pointing at a panel
   * that was showing something else.
   */
  const tabs = new TabsState();
  let showHelp = $state(false);

  /**
   * Whether the desktop is drawing the window's border, and whether the window fills the
   * screen.
   *
   * Both are the window manager's answers rather than Coral's assumptions. The configuration
   * asks for an undecorated window, but a platform where that is the wrong shape keeps its own
   * title bar, and then Coral must not draw a second set of buttons underneath it.
   */
  let decorated = $state(true);
  let maximised = $state(false);

  /**
   * The drawing metrics for the chosen density, and the attribute that tells CSS the same
   * thing.
   *
   * The rows are laid out by the stylesheet and the lanes beside them are drawn on a canvas,
   * so the row height has to reach both. It is written onto the root element rather than
   * passed down, for the same reason `data-theme` is: every list in the window follows it, not
   * only the graph.
   */
  const metrics = $derived(metricsFor(views.current.density));
  $effect(() => {
    const root = document.documentElement;
    if (views.current.density === 'default') root.removeAttribute('data-density');
    else root.setAttribute('data-density', views.current.density);
  });

  /**
   * What the theme switch says it will do.
   *
   * It has to mention the desktop while the desktop is deciding, because pressing it takes
   * the choice away from it and nothing else on the button would say so.
   */
  $effect(() => {
    let off: (() => void) | null = null;
    void (async () => {
      // Only ever turned on from here. Off is what the configuration already asked for, and
      // forcing it would strip the title bar from a platform that was meant to keep it.
      if (views.current.systemTitleBar) await setDecorations(true);
      decorated = await isDecorated();
      maximised = await isMaximized();
      off = await onResized(() => void isMaximized().then((on) => (maximised = on)));
    })();
    return () => off?.();
  });

  /** Which shortcuts actually do something today; the help overlay dims the rest. */
  const LIVE = new Set([
    'select.next', 'select.previous', 'select.first', 'select.last', 'select.menu',
    'files.focus', 'view.close', 'pane.next', 'pane.previous',
    'stage.all', 'unstage.all', 'tab.new', 'tab.close', 'tab.next', 'tab.previous',
    'palette', 'repo.open', 'terminal', 'search.commits', 'search.code',
    'panel.left', 'panel.detail', 'help', 'undo', 'redo',
    'commit', 'commit.stageAll', 'commit.focus', 'stage.file', 'unstage.file',
    'branch.create', 'fetch.all', 'toolbar', 'filter.focus', 'preferences',
    'zoom.in', 'zoom.out', 'zoom.reset',
  ]);

  /** The shortcuts on the files to commit that a field answers only in the commit box. */
  const FROM_THE_MESSAGE = new Set(['commit', 'commit.stageAll', 'stage.all', 'unstage.all']);

  function move(delta: number) {
    if (!graph.frame) return;
    const at = selection.row ?? -1;
    const next = Math.min(graph.totalRows - 1, Math.max(0, at + delta));
    // Held at either end, `next` stops moving. Selecting the same row again re-reads the
    // commit and re-scrolls to where the list already is, which at thirty key repeats a second
    // is the panel flickering and the list twitching under a key that is doing nothing.
    if (next === at) return;
    // Through `reveal`, because a jump lands outside the window of rows the graph holds and
    // selecting a row the frame does not have does nothing at all: Home and End scrolled a
    // million rows and left the panel on the commit that was selected before. A step of one is
    // already loaded, so the wait costs it nothing.
    void reveal(next);
  }

  /**
   * The menu of whatever the keyboard is on, opened beside it.
   *
   * A file or a branch that has the focus sits in a row with a menu of its own. Otherwise it is
   * the selected commit's: the graph's rows are kept out of the tab order, so the webview's
   * keyboard menu event lands on the page instead of a row and only the mouse reached them.
   */
  function openSelectedMenu() {
    const focused = document.activeElement;
    // Not a graph row, though: one keeps the focus after a click while j and k move the
    // selection on, and the menu is for the selected commit.
    const listed =
      focused instanceof HTMLElement && !focused.closest('ul.rows')
        ? focused.closest<HTMLElement>('li, .row')
        : null;
    const row = listed ?? document.querySelector<HTMLElement>('ul.rows > li.row.selected');
    if (!row) return;
    const box = row.getBoundingClientRect();
    menuByKey = true;
    // From the focused control itself when it is in a row, so the event passes every element
    // between it and the row, whichever of them holds the menu.
    (listed && focused instanceof HTMLElement ? focused : row).dispatchEvent(
      new MouseEvent('contextmenu', {
        bubbles: true,
        cancelable: true,
        clientX: box.left + box.width / 2,
        clientY: box.bottom,
      }),
    );
  }

  /** Changing tab puts a question away rather than answering it, so it works over any. */
  const TAB_KEYS = new Set(['tab.next', 'tab.previous']);
  /**
   * The palette opens over a dialog drawn beneath its layer, one marked `data-layer="sheet"`,
   * and its key closes it over itself. Over any other dialog it opened beneath the scrim and
   * took the focus there, and a command chosen from it ran behind the question. The shortcuts
   * sheet and Preferences are drawn beneath every sheet, so their keys open nothing over one;
   * the shortcuts key closes its own sheet.
   */

  const OPENERS = new Set(['palette', 'preferences', 'help']);

  /** Whether a key may reach the window with `top` open over it. */
  function passesOver(top: HTMLElement, e: ReturnType<typeof keyEventOf>, target: EventTarget | null): boolean {
    if (tabJump(e) !== null) return true;
    const binding = resolve(e, isTextTarget(target) ? 'message' : 'global');
    if (binding === null) return false;
    const layer = top.dataset.layer;
    return (
      TAB_KEYS.has(binding.id) ||
      (binding.id === 'palette' && (layer === 'sheet' || layer === 'palette')) ||
      (binding.id === 'help' && layer === 'help')
    );
  }

  function onKey(event: KeyboardEvent) {
    // A key something took on its way here is not the window's. A real key press runs Svelte's
    // update between listeners, so a palette that closed on Ctrl+Enter was off the stack by
    // the time this asked what was on top, and the key committed the staged files as well.
    if (event.defaultPrevented) return;
    // An open menu has the keys: the arrows that step through it moved the graph beneath.
    if (event.target instanceof Element && event.target.closest('[role="menu"]')) return;
    const e = keyEventOf(event);
    // So does a modal question or sheet, wherever the focus is. Ctrl+Z under "Delete this
    // branch?" undid the last operation behind it, and the arrows and the letters moved and
    // staged under the scrim.
    const top = topModal();
    if (top !== undefined && !passesOver(top, e, event.target)) {
      // A key that opens a sheet is taken and dropped: left to the web view, Ctrl+/ selected
      // every word on the page.
      const binding = resolve(e, isTextTarget(event.target) ? 'message' : 'global');
      if (binding !== null && OPENERS.has(binding.id)) event.preventDefault();
      return;
    }
    const jump = tabJump(e);
    if (jump !== null) {
      const target = tabs.session.tabs[jump - 1];
      if (target) void tabs.activate(target.id);
      event.preventDefault();
      return;
    }

    // Escape closes what is over the graph, wherever the focus went after it opened. The
    // search bar had this on its own field alone, so clicking a result — which is what the
    // bar is for — left no way to dismiss it but the mouse.
    if (leavesStart(event)) {
      showStart = false;
      event.preventDefault();
      return;
    }
    if (event.key === 'Escape' && find.open && diff.path === null && grep.at === null) {
      find.close();
      event.preventDefault();
      return;
    }

    const binding = resolve(e, isTextTarget(event.target) ? 'message' : 'global');
    if (!binding || !LIVE.has(binding.id) || !applies(binding, event.target)) return;
    event.preventDefault();

    switch (binding.id) {
      case 'select.next': move(1); break;
      case 'select.previous': move(-1); break;
      case 'select.first': move(-Number.MAX_SAFE_INTEGER); break;
      case 'select.last': move(Number.MAX_SAFE_INTEGER); break;
      case 'select.menu': openSelectedMenu(); break;
      case 'files.focus': enterFiles(); break;
      case 'view.close': closeView(); break;
      case 'pane.next': cycleRegion(1); break;
      case 'pane.previous': cycleRegion(-1); break;
      case 'stage.all': void worktree.stage(worktree.unstaged.map((f) => f.path), true); break;
      case 'unstage.all': void worktree.stage(worktree.staged.map((f) => f.path), false); break;
      case 'tab.new': void openAnother(); break;
      // A new tab is the start page over the session, with the repository it came from still
      // active underneath: closing that one closed a repository nobody was looking at.
      case 'tab.close':
        if (showStart && tabs.session.tabs.length > 0) showStart = false;
        else if (tabs.active) void tabs.close(tabs.active.id);
        break;
      case 'tab.next': cycleTab(1); break;
      case 'tab.previous': cycleTab(-1); break;
      case 'panel.left': cycleSidebar(); break;
      case 'panel.detail': views.set('details', !views.current.details); break;
      case 'help': showHelp = !showHelp; break;
      case 'preferences': openPreferences(); break;
      // Over the chooser, the palette opened for one choice, the key closes the chooser.
      case 'palette':
        if (choosing !== null) choosing = null;
        else {
          overSheet = underSheet();
          showPalette = !showPalette;
        }
        break;
      case 'search.commits': openFind(); break;
      case 'search.code': searchCode('HEAD', headName ?? 'HEAD'); break;
      // The same two the toolbar runs. They were listed and rebindable but did nothing, which
      // for Ctrl+Z of all keys is worse than not offering it: the journal is what makes an
      // action on somebody's history safe to try, and the key everyone reaches for to undo one
      // was inert while the button beside it worked.
      case 'undo': toolbarAction('undo'); break;
      case 'redo': toolbarAction('redo'); break;
      case 'branch.create': toolbarAction('branch'); break;
      case 'fetch.all': toolbarAction('fetch'); break;
      case 'toolbar': views.set('toolbar', !views.current.toolbar); break;
      case 'zoom.in': views.set('zoom', stepZoom(views.current.zoom, 1)); break;
      case 'zoom.out': views.set('zoom', stepZoom(views.current.zoom, -1)); break;
      case 'zoom.reset': views.set('zoom', 1); break;
      case 'filter.focus': askForTheFilter(); break;
      case 'commit': void recordCommit(false); break;
      case 'commit.stageAll': void recordCommit(true); break;
      case 'commit.focus': focusCommitMessage(); break;
      case 'stage.file': void stageOpenFile(true); break;
      case 'unstage.file': void stageOpenFile(false); break;
      case 'terminal': terminal.toggle(); break;
      case 'repo.open': void openAnother(); break;
      default: break;
    }
  }

  /**
   * Opens the find bar and puts the caret in it.
   *
   * The field is created by this same change, so focusing it has to wait for the DOM.
   */
  function openFind() {
    find.show();
    queueMicrotask(() => findField?.focus());
    findField?.select();
  }

  let findField = $state<HTMLInputElement | null>(null);

  /**
   * Shows the first match as soon as a search settles.
   *
   * The field said "1 of 500" while the reader was left wherever they had been, so the match it
   * was counting was never on screen — and stepping forward from it went to the second, which
   * left the first reachable only by going round all five hundred.
   *
   * A plain variable rather than state: the effect follows the matches, and the marker only
   * stops it from revealing the same set twice.
   */
  let revealedFor: unknown = null;
  $effect(() => {
    const matches = find.matches;
    if (matches === revealedFor) return;
    revealedFor = matches;
    const row = find.current;
    if (row !== null) void reveal(row);
  });

  /** Steps to the next match, or the previous one, and scrolls it into view. */
  async function stepFind(direction: 1 | -1) {
    const row = find.step(direction);
    if (row !== null) await reveal(row);
  }

  function findKey(event: KeyboardEvent) {
    if (event.key === 'Escape') {
      find.close();
      return;
    }
    if (event.key === 'Enter') {
      event.preventDefault();
      void stepFind(event.shiftKey ? -1 : 1);
    }
  }

  function cycleTab(delta: number) {
    const list = tabs.session.tabs;
    if (list.length === 0) return;
    // A new tab sits after the last one in the bar, so stepping off it lands on the first or
    // the last. It stayed up before, over whichever repository the step had activated.
    if (showStart) {
      showStart = false;
      const edge = delta > 0 ? list[0] : list[list.length - 1];
      if (edge) void tabs.activate(edge.id);
      return;
    }
    const at = list.findIndex((t) => t.id === tabs.session.active);
    const next = list[(at + delta + list.length) % list.length];
    if (next) void tabs.activate(next.id);
  }
  let info = $state<RepoInfo | null>(null);
  let error = $state<string | null>(null);
  let scrollTop = $state(0);
  let viewport = $state(600);
  /**
   * The part of the pane the commit rows have. The WIP row is pinned across the top of the
   * pane while there is uncommitted work, so the rows get one row less than the pane; measured
   * from the whole pane, End and the wheel stopped a row short and the oldest commit could
   * not be reached without dragging the scrollbar.
   */
  const rowsViewport = $derived(
    worktree.dirty ? Math.max(0, viewport - metrics.rowHeight) : viewport,
  );
  /** Width of the graph pane, which is what decides whether a body preview has room. */
  let paneWidth = $state(0);
  const panes = new PanesState();
  const sections = new SectionsState();
  const diff = new DiffState(views);
  const syntax = new SyntaxState(views);
  const grep = new GrepState();
  const actions = new ActionsState(trustHost);
  const commitDraft = new CommitState();
  // A word that cannot be added is said once, where it was asked for; `toasts` is read when
  // that happens, by which time it exists.
  const spelling = new SpellingState(views, (message) =>
    toasts.push('error', 'Could not add the word to the dictionary', message),
  );
  /**
   * Ticking amend fills the message in from the commit being replaced.
   *
   * Amending is nearly always a fix to the change rather than to what it says, so an empty box
   * asks the user to retype a message they were not trying to alter — and one they can no
   * longer read, since the panel showing it is the one they are typing into.
   */
  let amending = false;
  $effect(() => {
    if (commitDraft.amend === amending) return;
    amending = commitDraft.amend;
    if (!amending) {
      commitDraft.unseed();
      return;
    }
    const path = info?.path;
    if (path === undefined || !commitDraft.untouched) return;
    void commitDetail(path, 'HEAD')
      .then((detail) => {
        // Still wanted: the tick can be undone, or the panel closed, while this is in flight.
        if (commitDraft.amend && commitDraft.untouched) {
          commitDraft.seed(detail.commit.summary, detail.commit.body);
        }
      })
      .catch(() => undefined);
  });
  let filterWanted = $state(false);
  // The panel is shown for it, so the request is answered at once: one left waiting was
  // answered whenever the panel next appeared, minutes later and on another tab, and the keys
  // typed at the graph went into the field.
  function askForTheFilter() {
    if (!info) return;
    if (views.current.sidebar !== 'open') views.set('sidebar', 'open');
    filterWanted = true;
  }
  const merge = new MergeState();

  /**
   * Whether the panel on the right is the staging one.
   *
   * The third case is an operation that has stopped with nothing conflicted — the `edit` step
   * of an interactive rebase, which exists so the commit can be changed before it is replayed.
   * There is nothing for the merge tool to settle there, and the panel that does the changing
   * was hidden along with everything else, so the one step git stops for could not be finished
   * without a terminal.
   */
  const stagingShowing = $derived(
    showWip ||
      (graph.totalRows === 0 && worktree.dirty) ||
      (merge.inProgress && merge.files.length === 0),
  );

  /*
   * Whether the panel on the right is up at all.
   *
   * Not while there is a conflict to settle: the tool that settles it takes the main pane, and
   * the panel beside it can only offer a commit to select. An operation stopped with nothing
   * conflicted is the other case, and there the panel is the point — `edit` stops a rebase so
   * the commit can be changed, and with this hidden the staging panel that changes it was
   * unreachable.
   */
  const detailsShowing = $derived(
    views.current.details && (!merge.inProgress || merge.files.length === 0),
  );
  /**
   * The message git prepared, put in the box the one time it appears.
   *
   * A merge, cherry-pick or revert asked for without committing leaves the changes staged and
   * writes the message it would have used into the git dir. Coral opens no editor, so that
   * message went nowhere and the subject had to be typed out again from the row above.
   *
   * Once per message, and never over something already written: it is a starting point, not a
   * correction, and a box being retyped must not be overwritten under the caret.
   */
  let prepared: string | null = null;
  $effect(() => {
    const said = merge.operation?.prepared ?? null;
    if (said === prepared) return;
    prepared = said;
    // Gone means the operation it belonged to is over, so what it put there goes with it —
    // finishing a merge from the conflict tool never passes through the commit panel, and the
    // box was left holding the merge message over a commit already made.
    if (said === null) {
      commitDraft.withdraw();
      return;
    }
    commitDraft.offer(said);
  });

  /**
   * Git LFS: whether the program is here at all, and the locks of the repository open.
   *
   * Locks are read when a repository opens and after each fetch, and only for one that keeps
   * something in LFS; see `LfsState`.
   */
  const lfs = new LfsState();
  let lfsInstalled = $state(false);
  void lfsAvailable()
    .then((yes: boolean) => (lfsInstalled = yes))
    .catch(() => undefined);
  let locksFor: string | null = null;
  $effect(() => {
    const path = info?.path ?? null;
    if (path === locksFor) return;
    locksFor = path;
    if (path !== null) void lfs.load(path);
  });

  /**
   * The repository's commit template, read again whenever another repository is open.
   *
   * Read on opening rather than once: it is per repository, and a template written while the
   * window is open is picked up the next time the repository is.
   */
  let templateFor: string | null = null;
  $effect(() => {
    const path = info?.path ?? null;
    if (path === templateFor) return;
    templateFor = path;
    if (path === null) {
      commitDraft.useTemplate(null);
      return;
    }
    void commitTemplate(path)
      .then((text) => {
        if (templateFor === path) commitDraft.useTemplate(text ?? null);
      })
      .catch(() => undefined);
  });
  const hosting = new HostingState();

  /** The proposal whose review is open, or null. */
  let reviewing = $state<PullRequest | null>(null);
  const review = new ReviewState();

  /** The branch a pull or merge request is being opened for, or null. */
  let proposing = $state<string | null>(null);

  /** What the host calls one. GitHub says pull, GitLab says merge. */
  const requestWord = $derived(forgeOf(hosting.view?.host?.kind).request);

  /**
   * Branches the host could merge into, by their bare names.
   *
   * From the remote rather than from the local list: a branch that exists only on this machine
   * is not something the host can be asked to merge into, and offering it would produce a
   * refusal from the API rather than an answer.
   */
  const remoteBranchNames = $derived([
    ...new Set(
      refs.groups.remote
        .map((r) => r.short.slice(r.short.indexOf('/') + 1))
        .filter((name) => name !== '' && name !== 'HEAD'),
    ),
  ].sort());
  const rebase = new RebaseState();
  const signing = new SigningState();
  const repoConfig = new RepoConfigState();
  const tools = new ToolsState();
  const openRequests = new RequestsState();
  const assist = new AssistState();
  // Asks, as a fetch does, when a key test meets a host ssh has not seen.
  const ssh = new SshState(trustHost);
  const toasts = new ToastsState();
  const updates = new UpdateState();
  const autoFetch = new AutoFetchState();

  /*
   * The check at launch, which runs only if it has been turned on in About. Once, untracked:
   * turning it on later is not a launch, and the button beside the setting is how to ask now.
   */
  $effect(() => {
    untrack(() =>
      void updates.atLaunch().then((found) => {
        if (found?.newer !== true) return;
        toasts.push(
          'info',
          `Coral ${found.latest} is out`,
          found.installable ? 'Install it from About.' : 'Its release page has the downloads.',
        );
      }),
    );
  });
  const remotes = new RemotesState();
  const stashes = new StashesState();
  const startPage = new StartState(trustHost);
  const find = new FindState();
  const bisect = new BisectState();
  const avatars = new AvatarState();
  let showStart = $state(false);
  /** Whether the start page is what the window is showing, asked for or for want of a tab. */
  const onStart = $derived(showStart || tabs.session.tabs.length === 0);
  let showRemotes = $state<{ focus: string | null } | null>(null);
  const activity = new ActivityState();
  const experimental = new ExperimentalState();
  const profiles = new ProfilesState();
  const transfer = new TransferState();
  /** Who the open repository commits as, read for the Profiles pane rather than for the graph. */
  let identity = $state<IdentityScopes | null>(null);
  let showActivity = $state(false);
  const reflog = new ReflogState();
  let showRecover = $state(false);
  /** Whether the host's sign-in dialog is up. */
  let showHostAccount = $state(false);
  /** How many times the account sheet has been opened, so an answer closes only its own. */
  let hostAccountSheet = 0;
  function openHostAccount() {
    hostAccountSheet += 1;
    showHostAccount = true;
  }
  /** The submodule whose panel is open, and its recorded commit once that has been read. */
  let showSubmodule = $state<Submodule | null>(null);
  let submoduleAt = $state<SubmoduleRevision | null>(null);
  /** Which key that submodule is reached with, once that has been read. */
  let submoduleKey = $state<SubmoduleSsh | null>(null);
  /** How many times the submodule panel has been opened, so an answer closes only its own. */
  let submodulePanel = 0;
  /** The form that adds a submodule is open. */
  let showNewSubmodule = $state(false);
  /** How many times that form has been opened, so an add closes only the one it came from. */
  let newSubmoduleForm = 0;
  /** True when the panel was opened to choose a key, so it opens on the key. */
  let submoduleOnKey = $state(false);
  /** The context menu on screen, if any. */
  let menu = $state<{ x: number; y: number; items: MenuItem[] } | null>(null);
  /** Whether the open menu came from the keyboard, which marks its focused row from the start. */
  let menuByKey = $state(false);
  let showPrefs = $state(false);
  /** A pane the settings page was asked to open on, rather than its own default. */
  let prefsPane = $state<string | null>(null);
  const terminal = new TerminalState(views);
  let showPalette = $state(false);
  /** Whether the palette was opened over a sheet, where a command's own view is drawn beneath. */
  let overSheet = $state(false);

  /**
   * The question on screen, if any.
   *
   * One at a time and answered through a callback, so the flow that asked it reads top to
   * bottom instead of being split across a component's events.
   */
  let question = $state<{
    title: string;
    detail: string;
    /** Whether a line of text is wanted as well as a choice. Stated, never inferred. */
    asksText: boolean;
    /** How many lines the field holds. More than one makes it a box. Absent means one. */
    lines?: number;
    /** Empty is a valid answer, so the choices are not greyed out without text. */
    optional?: boolean;
    /** The text is code: kept as typed, in a wide box that does not wrap. */
    code?: boolean;
    placeholder: string;
    initial: string;
    choices: Choice[];
    /** Asked when an operation ends rather than by the key or click just made. */
    arrived?: boolean;
    answer: (choice: string | null, text: string) => void;
  } | null>(null);
  function ask(
    q: Omit<typeof question & object, 'answer'>,
  ): Promise<{ choice: string | null; text: string }> {
    return new Promise((resolve) => {
      // A question asked over another puts that one away. Replaced unanswered, its caller
      // waited for good: a second push while the first refusal was being read left the first
      // one's notice up and its reload never run.
      question?.answer(null, '');
      // A menu left open drew over the question and took its keys: Escape there put the question
      // away unseen, and Enter on the menu's item answered it too. Every menu, the tab bar's
      // and a diff's as well as the window's.
      closeMenus();
      question = {
        ...q,
        answer: (choice, text) => {
          question = null;
          resolve({ choice, text });
        },
      };
    });
  }
  /**
   * Asks for one line of text, or null when the user cancelled.
   *
   * Wraps `ask` because most callers want a string and nothing else, and repeating the choice
   * plumbing at every call site is what makes a dialog inconsistent.
   */
  async function askText(
    title: string,
    detail: string,
    initial: string,
    lines = 1,
    placeholder = '',
  ): Promise<string | null> {
    const { choice, text } = await ask({
      title,
      detail,
      asksText: true,
      lines,
      placeholder,
      initial,
      choices: [{ id: 'ok', label: 'OK', primary: true }],
    });
    return choice === null ? null : text;
  }

  /**
   * Asks before something that cannot be undone: a tag moved under others, a draft replaced,
   * a profile or the recent list forgotten. Yes is marked and is not the default, so Enter
   * answers nothing.
   */
  async function confirmThat(title: string, detail: string): Promise<boolean> {
    const { choice } = await ask({
      title,
      detail,
      asksText: false,
      placeholder: '',
      initial: '',
      choices: [{ id: 'yes', label: 'Yes', danger: true }],
    });
    return choice !== null;
  }

  /**
   * Asks whether to trust a host ssh has not connected to before.
   *
   * ssh would ask this in a terminal; Coral runs it without one. The fingerprint is the one ssh
   * was shown, and trusting it lets ssh record that key and no other.
   */
  async function trustHost(key: HostKey): Promise<boolean> {
    const { choice } = await ask({
      arrived: true,
      title: `Trust ${key.host}?`,
      detail:
        `Coral has not connected to ${key.host} before. Its ${key.kind} key fingerprint is\n` +
        `${key.fingerprint}\n` +
        'Check it against the fingerprint your host publishes. Trusting adds it to ' +
        'known_hosts, as ssh would, and the connection goes ahead.',
      asksText: false,
      placeholder: '',
      initial: '',
      choices: [{ id: 'trust', label: 'Trust', primary: true }],
    });
    return choice !== null;
  }

  let scroller = $state<HTMLDivElement | null>(null);

  const headName = $derived(
    info && info.head.kind !== 'detached' ? info.head.name : null,
  );

  /**
   * What HEAD is on, as one value that changes whenever the checkout does.
   *
   * The branch name alone cannot see a move between two commits with no branch on either:
   * checking out a commit while already detached left this unchanged, so the view stayed where
   * it was and the checkout looked as though it had not happened.
   */
  const headMark = $derived(
    info === null ? null : info.head.kind === 'detached' ? info.head.oid : info.head.name,
  );

  /**
   * The row HEAD sits on while it is detached, or null when it is on a branch.
   *
   * A detached HEAD has no ref to label its commit, so without this the row that is actually
   * checked out is drawn like every other row.
   */
  let detachedRow = $state<number | null>(null);

  /**
   * The next state of the left panel, in the order the toolbar's tooltip promises.
   *
   * Open, minimised to its rail, gone, and round again. One function rather than the same
   * ternary in the keyboard, the toolbar and the palette: they are the same control reached
   * three ways, and they drifted apart the last time this was a toggle written out three times.
   */
  const SIDEBAR_NEXT: Record<PanelState, string> = {
    open: 'Minimise the left panel',
    rail: 'Hide the left panel',
    hidden: 'Show the left panel',
  };

  function cycleSidebar(): void {
    const now = views.current.sidebar;
    views.set('sidebar', now === 'open' ? 'rail' : now === 'rail' ? 'hidden' : 'open');
  }

  /**
   * Opens the panel at one of its sections, which is what a rail icon does.
   *
   * The section is expanded on the way in — a rail icon that opened the panel onto a heading
   * with nothing under it would be a click that appeared not to work — and the section is left
   * asked for until the panel, which appears with it, has scrolled it into view.
   */
  function openSidebarAt(section: string): void {
    views.set('sidebar', 'open');
    if (views.current.collapsed[section]) views.setCollapsed(section, false);
    revealSection = section;
  }

  let revealSection = $state<string | null>(null);

  /**
   * How many rows each of the panel's sections holds, for the rail's tooltips.
   *
   * A section with nothing in it is left out entirely rather than listed as empty, which is
   * what the panel itself does: a repository with no submodules has no submodule heading.
   */
  const railCounts = $derived.by(() => {
    const out: Record<string, number> = {
      local: refs.groups.local.length,
      remote: remotes.list.length,
      stashes: stashes.list.length,
      tags: refs.groups.tags.length,
    };
    // The panel draws these two only where there is something in them, so the rail does the
    // same: an icon that opened the panel onto a heading that is not there is a dead click.
    if (hosting.pullRequests.length > 0) out['prs'] = hosting.pullRequests.length;
    if (refs.submodules.length > 0) out['submodules'] = refs.submodules.length;
    return out;
  });

  /**
   * The row that is checked out, which the graph rings.
   *
   * Detached, HEAD has no ref and the row is looked up by object id; on a branch it is wherever
   * that branch was placed. Null until the refs have arrived, so nothing is ringed rather than
   * the wrong thing being.
   */
  const headRow = $derived.by(() => {
    if (detachedRow !== null) return detachedRow;
    if (headName === null) return null;
    const on = refs.groups.local.find((r) => r.short === headName);
    if (on === undefined || on.row === null) return null;
    return onItsRow(on) ? on.row : null;
  });

  /**
   * Whether a ref's commit is the one on the row it was placed on, as far as the loaded window
   * can say.
   *
   * A walk that brings a commit in shifts every row under it by one, and the refs are placed
   * again only once it lands. On the kernel that was a second and a half after every fetch that
   * brought something, with `master` and the ring that marks HEAD on a commit only
   * `origin/master` had. A ref that fails this is left off its row until the refs catch up.
   */
  function onItsRow(ref: PlacedRef): boolean {
    const frame = graph.frame;
    if (ref.row === null || frame === null) return true;
    const local = localRow(frame, ref.row);
    if (local === null) return true;
    return (ref.peeled ?? ref.target).startsWith(oidOf(frame, local));
  }

  /** The labels for each row, without any that the walk has moved out from under them. */
  const labelsByRow = $derived.by(() => {
    const out = new Map<number, PlacedRef[]>();
    for (const [row, list] of refs.byRow) {
      const kept = list.filter(onItsRow);
      if (kept.length > 0) out.set(row, kept);
    }
    return out;
  });

  $effect(() => {
    const head = info?.head;
    const path = info?.path;
    if (path === undefined || head === undefined || head.kind !== 'detached') {
      detachedRow = null;
      return;
    }
    const oid = head.oid;
    void graphRowOf(path, oid).then(
      (row) => {
        // The answer can arrive after another checkout has already moved HEAD on.
        if (info?.path === path && info.head.kind === 'detached' && info.head.oid === oid) {
          detachedRow = row;
        }
      },
      () => {
        detachedRow = null;
      },
    );
  });

  /**
   * The repositories that have a terminal pane, oldest first.
   *
   * A pane is built the first time the terminal is shown for a repository and then stays,
   * hidden while another tab is active: xterm holds the scrollback and the subscription to the
   * shell's output, and neither survives being unmounted.
   */
  let terminalsFor = $state<string[]>([]);
  // Where each tab's repository was found, by the path the tab holds. git names a repository
  // by its own path, links resolved, and a pane and its shell go by that: held against the
  // tab's path alone, a repository opened through a link had its shell ended at every change
  // to the tabs.
  const foundAt = new Map<string, string>();

  $effect(() => {
    const path = info?.path;
    // With no tab open, `info` is still the repository whose tab closed last: a shell started
    // for it ran with nowhere to show it.
    if (!terminal.open || path === undefined || tabs.session.tabs.length === 0) return;
    if (!untrack(() => terminalsFor).includes(path)) terminalsFor = [...terminalsFor, path];
  });

  // A shell belongs to a repository, and a repository with no tab left has nowhere to show
  // one. Watching the session catches every way a tab goes — the close button, the group
  // close, the command — rather than each of them having to remember. A tab showing one of its
  // submodules still holds its own repository, and the shell running there with it.
  $effect(() => {
    const tabbed = tabs.session.tabs.flatMap((t) => [t.path, TabsState.workingPath(t)]);
    const open = new Set(tabbed.flatMap((p) => [p, foundAt.get(p) ?? p]));
    void terminal.keepOnly(open);
    const kept = untrack(() => terminalsFor).filter((p) => open.has(p));
    if (kept.length !== untrack(() => terminalsFor).length) terminalsFor = kept;
  });

  /**
   * How the selected row's files are listed.
   *
   * A stash keeps what was untracked in a third parent, which the ordinary reader never sees:
   * the panel said "1 file" about a stash that also carried a whole new one, and dropping it
   * would have taken that file with nothing on screen having named it.
   */
  function listingFor(oid: string): Listing {
    return stashes.list.some((s) => s.oid === oid) ? 'stash' : 'commit';
  }

  /**
   * Selects a commit, or compares it with the one already selected.
   *
   * Ctrl or Shift, as the reference takes either: what the modifier means here is "and this
   * one too", not a range, so both do the same thing.
   */
  function pick(row: number, event?: MouseEvent) {
    const local = localRow(graph.frame, row);
    if (local === null || !graph.frame || !info) return;
    showWip = false;
    const oid = oidOf(graph.frame, local);
    if (event !== undefined && event.shiftKey && selection.anchorRow !== null) {
      void selection.pickAll(info.path, run(selection.anchorRow, row));
    } else if (event !== undefined && (event.ctrlKey || event.metaKey)) {
      void selection.toggle(info.path, row, oid);
    } else {
      void selection.select(info.path, row, oid, listingFor(oid));
    }
  }

  /**
   * Every row from one to the other, as Shift-click picks them.
   *
   * Rows, not one branch's commits: the graph interleaves branches, and a run is what is on
   * screen between the two clicks. Only the rows the loaded window holds, which is all of them
   * for anything a person can see to click.
   */
  function run(from: number, to: number): Picked[] {
    const frame = graph.frame;
    if (!frame) return [];
    const out: Picked[] = [];
    for (let row = Math.min(from, to); row <= Math.max(from, to); row += 1) {
      const local = localRow(frame, row);
      if (local !== null) out.push({ row, oid: oidOf(frame, local) });
    }
    return out;
  }

  /** Whether a row is a merge, which cherry-pick and revert need a parent picked for. */
  function isMergeRow(row: number): boolean {
    const local = localRow(graph.frame, row);
    return local !== null && graph.frame !== null && hasFlag(graph.frame.rowFlags[local] ?? 0, RowFlag.Merge);
  }

  /**
   * The menu for several picked commits: what can be done to all of them at once.
   *
   * Cherry-picked oldest first, so each lands on the one before it as it did originally;
   * reverted newest first, undoing in the reverse of the order they were made, which is the
   * order least likely to conflict. A merge needs a parent named, which one dialog cannot ask
   * of several, so a set with one in it is turned away with the reason.
   */
  function manyMenu(event: MouseEvent, picks: Picked[]) {
    event.preventDefault();
    const n = picks.length;
    const merge = picks.some((p) => isMergeRow(p.row));
    const newestFirst = [...picks].sort((a, b) => a.row - b.row).map((p) => p.oid);
    const oldestFirst = [...newestFirst].reverse();
    const why = merge ? 'one is a merge; pick it on its own' : undefined;
    menu = {
      x: event.clientX,
      y: event.clientY,
      items: [
        {
          kind: 'item',
          label: `Cherry pick ${n} commits`,
          hint: why ?? 'oldest first',
          disabled: merge || actions.busy,
          worktree: true,
          run: () => void cherryPickMany(oldestFirst),
        },
        {
          kind: 'item',
          label: `Revert ${n} commits`,
          hint: why ?? 'newest first',
          disabled: merge || actions.busy,
          worktree: true,
          run: () => void act({ kind: 'revert', revs: newestFirst, mainline: undefined }),
        },
        { kind: 'separator' },
        {
          kind: 'item',
          label: `Copy ${n} commit shas`,
          hint: 'one per line',
          run: () => void copyName(newestFirst.join('\n')),
        },
      ],
    };
  }

  /*
   * The file panel is about one commit, so it goes when the selection leaves that commit.
   *
   * The arrow keys move the selection while the panel covers the commit list, and walking off
   * a commit with a file open left "huge.txt +200000" beside a merge whose own file list said
   * none — a diff attributed, by everything on screen, to a commit it is not in. A comparison
   * and the working tree are not about a selected commit and are left alone.
   */
  $effect(() => {
    const oid = selection.detail?.commit.oid ?? null;
    if (diff.source === 'commit' && diff.openedAt !== null && oid !== diff.openedAt) {
      diff.close();
    }
  });

  /*
   * A working-tree action supersedes whatever the line along the bottom last said.
   *
   * Staging, discarding and committing do not go through `actions`, so a failed checkout sat
   * along the bottom while a commit succeeded above it — the line describing a state the
   * repository was no longer in. Watched as one boolean rather than wired through the panel:
   * every one of those calls raises it.
   */
  let wasBusy = false;
  $effect(() => {
    const busy = worktree.busy;
    if (busy && !wasBusy) actions.clear();
    wasBusy = busy;
  });

  /**
   * What undo and redo would act on, read after anything that could have moved the journal.
   *
   * The journal is a file beside the repository, so nothing else in the window knows whether
   * either button has work to do.
   */
  let journal = $state<JournalView>({ undo: null, redo: null });

  /**
   * Whether `path` is still the repository in front. Asked after every wait in a reload: one
   * that answered after another tab was chosen put the first repository's branches, graph or
   * undo under the second tab's name, and what was done to them next went to the second.
   */
  function inFront(path: string | undefined, visit?: number): boolean {
    if (path === undefined || info?.path !== path) return false;
    return visit === undefined || visit === visitOf(path);
  }

  /**
   * How many times the repository in front has been put away with nothing in its place: the
   * last tab closed, another profile taken up. A wait that began before one asks with the count
   * it began under, since the same repository may be in front again by the time it ends, and
   * its answer was given there: a request opened with the other profile's token, a refused
   * push forced with its key, a question asked over the tab reopened.
   */
  let visits = 0;
  /**
   * How many times each repository has been put away by the last tab showing it closing while
   * others stayed open: reopened, a push that answered there asked its question in the new tab.
   */
  const closedAway = new PutAway((path) => ssh.closedAway(path));
  /** Every repository each open tab has shown, by tab, to tell when the last to show one closes. */
  let shownBy = new Map<number, Set<string>>();

  /** The count a wait for `path` begins under; both only grow, so their sum moves with either. */
  function visitOf(path: string | undefined): number {
    return visits + (path === undefined ? 0 : closedAway.count(path));
  }

  /**
   * Whether the repository a chain of steps began in has been put away since. The next step is
   * not wanted there any more: a merge after a checkout once ran in a repository closed while
   * the checkout did.
   */
  function putAwaySince(at: string | null, visit: number): boolean {
    return at !== null && visitOf(at) !== visit;
  }

  async function readJournal(path: string) {
    let read: typeof journal;
    try {
      read = await repoJournal(path);
    } catch {
      // A repository that cannot be read has no journal to offer; the buttons stay off rather
      // than the window carrying an error nobody asked about.
      read = { undo: null, redo: null };
    }
    if (inFront(path)) journal = read;
  }

  /**
   * An interactive rebase that stopped: the merge tool takes it from here, told why.
   *
   * Told before the walk, which takes seconds on a large repository, so the tool does not say
   * "Every file is resolved" until it ends; and only while the rebase's tab is in front.
   */
  async function rebaseStopped(message: string, conflicted: boolean, path: string) {
    if (info?.path !== path) {
      // Another tab in front: said, and named, as an action that stopped there is.
      const said = outcomeToast('rebase', 'rebase', message, conflicted, true);
      toasts.push(said.kind, said.title, said.detail, path);
      return;
    }
    await merge.load(path);
    if (info?.path !== path) return;
    merge.stoppedBy(message, conflicted);
    await reloadAll();
  }

  /** Reloads everything after an operation finished, since it may have moved any of it. */
  async function reloadAll() {
    if (!info) return;
    // The line along the bottom describes the action that stopped. Continuing or aborting ends
    // it, and leaving "rebase onto main stopped on conflicts" up after the rebase was aborted
    // says the repository is in a state it is no longer in.
    actions.clear();
    const path = info.path;
    await Promise.all([worktree.load(path), merge.load(path), bisect.load(path)]);
    if (!inFront(path)) return;
    // The walk first, then the refs and stashes that are placed on it, which is the order the
    // watcher and the transfer path both take and for the same reason: a ref carries the row
    // it sits on, and an operation that records a commit renumbers every row under it. Loaded
    // before the walk, as this did, one commit recorded here moved every pill up a row — the
    // branch just committed to lost its label entirely and the one below it took somebody
    // else's commit, and it stayed wrong until something else happened to reload them.
    graph.forget();
    await graph.open(path);
    if (!inFront(path)) return;
    await Promise.all([refs.load(path), stashes.load(path), worktrees.load(path)]);
    void readJournal(path);
    // The session re-checks every tab's directory whenever it is read, so this is what takes
    // the line back off a tab whose repository was moved away and put back.
    await tabs.refresh();
  }

  /**
   * Records the commit the staging panel is holding, from the keyboard.
   *
   * The panel's own button does the same thing; this is the path Ctrl+Enter takes, and it has
   * to work whether or not the panel is on screen — the message survives the panel being
   * unmounted, so the shortcut should not be the one thing that needs it visible.
   */
  async function recordCommit(stageEverything: boolean) {
    if (!info || worktree.busy) return;
    const at = info.path;
    const visit = visitOf(at);
    if (stageEverything && worktree.unstaged.length > 0) {
      await worktree.stage(worktree.unstaged.map((f) => f.path), true);
      // The panel and the work tree are the tab in front's: read after another tab came up,
      // the message was committed there, and an amend rewrote that repository's last commit.
      if (!inFront(at, visit)) {
        toasts.push('info', 'Nothing committed', 'Everything was staged; another tab came to the front before the commit.', at);
        return;
      }
    }
    if (!commitDraft.ready(worktree)) return;
    const sent = commitDraft.message;
    const refused = await worktree.commit(
      sent,
      commitDraft.amend,
      repoConfig.config?.signsOff ?? false,
      commitDraft.coAuthors,
    );
    // Refused once another tab is in front, where its panel is not: unsaid, the message was
    // cleared as if committed.
    if (refused !== null && !inFront(at, visit)) {
      toasts.push('error', 'Nothing committed', refused, at);
      return;
    }
    if (refused !== null) {
      if (needsIdentity(refused)) await offerToSayWhoYouAre();
      return;
    }
    // The box is the window's: landed once another tab was in front, it held what was being
    // typed there.
    commitDraft.clearIfStill(sent);
    await reloadAll();
  }

  /** git's own words for "I do not know who you are", in its three spellings. */
  function needsIdentity(message: string): boolean {
    return (
      message.includes('unable to auto-detect email address') ||
      message.includes('Please tell me who you are') ||
      message.includes('empty ident name')
    );
  }

  /**
   * The first commit on a machine where git has never been told a name.
   *
   * git refuses and explains itself in nine lines about `git config --global`, which is a
   * terminal's answer to a question asked in a window. This asks it here, writes the answer
   * where the profile keeps it, and makes the commit — the message and the staged files are
   * still where they were, so nothing is lost either way.
   */
  async function offerToSayWhoYouAre() {
    if (await sayWhoYouAre()) await recordCommit(false);
  }

  /**
   * Asks for a name and an address and keeps them, answering whether it did with the
   * repository it was asked for still in front, where what it stopped is worth trying again.
   *
   * Apart from the commit it is retrying, because continuing a merge or a rebase records
   * commits too and stopped on the same refusal with git's raw text and no way to answer it.
   */
  async function sayWhoYouAre(): Promise<boolean> {
    // Read while asking: answered once another tab was chosen, the name went into that
    // repository, and the commit was retried there with this one's message.
    const at = info?.path;
    const visit = visitOf(at);
    const was = profiles.current.settings;
    const name = await askText(
      'Git does not know who you are',
      'Every commit records a name and an address. They are kept on this profile, and every ' +
        'repository opened under it uses them.\n\nYour name:',
      was.user.name ?? '',
    );
    if (name === null || name.trim() === '') return false;

    const email = await askText(
      'And an address',
      'It goes on every commit you make, and anyone who reads the history can see it.\n\n' +
        'Your email address:',
      was.user.email ?? '',
    );
    if (email === null || email.trim() === '') return false;

    await profiles.setSettings(profiles.current.id, {
      ...was,
      user: { name: name.trim(), email: email.trim() },
    });
    if (profiles.error !== null) {
      toasts.push('error', 'Could not save that', profiles.error);
      return false;
    }
    if (at === undefined || !inFront(at, visit)) return false;
    // Into this repository's own config as well, so the commit about to be retried carries it.
    await profiles.applyHere(at);
    return inFront(at, visit);
  }

  /** Shows the working copy and puts the caret in the summary field. */
  function focusCommitMessage() {
    // A conflict to settle takes the panel's place, and nothing there can take the caret; a
    // request it could not answer would be answered by the next look at the working copy.
    if (!info || info.isBare || (merge.inProgress && merge.files.length > 0)) return;
    views.set('details', true);
    pickWip();
    commitDraft.focus();
  }

  /** Whether the repository was gone the last time the window looked. */
  let wasGone = false;
  // The tab in front could not be opened because its folder is no longer there.
  const gone = $derived(error !== null && tabs.active?.missing === true);

  // Where the graph is up, the only place the terminal is shown: the start page, a folder that
  // has gone and the loading screen each take its place.
  const graphUp = $derived(!onStart && !(gone && tabs.active) && graph.frame !== null);
  const showTerminal = $derived(terminal.open && info !== null && graphUp);

  // Choosing the tab already in front loads nothing, so a folder put back is opened from here.
  async function lookAgain() {
    await tabs.refresh();
    const path = tabs.workingPath;
    if (!path) return;
    loadedPath = path;
    await load(path);
  }

  /**
   * Notices a repository going, and coming back.
   *
   * The working copy is the first thing to fail when a directory is moved out from under the
   * window, and until the tabs were asked for again the tab went on looking like a repository
   * that was there. Both ways round: a folder renamed by mistake and put back would otherwise
   * leave a tab struck through for the rest of the session.
   */
  $effect(() => {
    const gone = worktree.error?.includes('not a git repository') ?? false;
    if (gone === wasGone) return;
    wasGone = gone;
    void tabs.refresh();
  });

  /**
   * Stages or unstages the file the keys are on, or else the file whose diff is open.
   *
   * Without either there is nothing to act on, and doing something to a file the user cannot
   * see would be worse than doing nothing. From a row in the list the key is for, the focus
   * moves on to the file that takes the row's place, so S pressed down a list stages it file
   * by file; left on the row, it went with the row and the next arrow walked the graph.
   */
  async function stageOpenFile(stage: boolean) {
    const focused = document.activeElement;
    const list =
      focused instanceof HTMLElement
        ? focused.closest<HTMLElement>(`[data-list="${stage ? 'unstaged' : 'staged'}"]`)
        : null;
    const row =
      list === null
        ? null
        : (focused as HTMLElement).closest<HTMLElement>('[data-row="show"], [data-row="dir"]');
    const open = diff.source === 'staged' || diff.source === 'unstaged' ? diff.path : null;
    const paths = row !== null ? pathsOf(row, stage) : open !== null ? [open] : [];
    if (!info || paths.length === 0) return;
    const repo = info.path;
    const visit = visitOf(repo);
    const place = list !== null && row !== null ? placeOf(list, row) : -1;
    const next = list !== null && row !== null ? stayOn(list, row, paths) : null;
    await worktree.stage(paths, stage);
    // A question or a sheet that came while the staging ran has the focus: landing put it on a
    // file behind the scrim, where the arrows walked the list unseen and an Enter on the row
    // answered the question.
    if (list !== null && place >= 0 && topModal() === undefined) {
      await tick();
      if (next !== null && landOn(list, next) !== null) return;
      if (land(list, place) !== null) return;
    }
    if (!inFront(repo, visit)) return;
    await reloadDiff(repo);
    if (place < 0 || topModal() !== undefined) return;
    await tick();
    openRow()?.focus();
  }

  /**
   * The files a row in the working copy's lists stands for: its own, or for a folder every
   * file under it on that side, which is what the folder's own + or − acts on.
   */
  function pathsOf(row: HTMLElement, stage: boolean): string[] {
    const path = row.dataset.path ?? '';
    if (row.dataset.row !== 'dir') return path === '' ? [] : [path];
    const side = stage ? worktree.unstaged : worktree.staged;
    return side.map((e) => e.path).filter((p) => p.startsWith(`${path}/`));
  }

  /** The row of the file open in the right panel, if it is listed there. */
  function openRow(): HTMLElement | null {
    return document.querySelector<HTMLElement>('[data-panel="files"] [data-row].open');
  }

  /**
   * Puts the keys in the right panel's file list, on the file open there or else the first.
   *
   * Enter and → on the graph do this, so the graph, a commit's files and their diffs are walked
   * without the pointer; Escape comes back.
   */
  function enterFiles() {
    const open = openRow();
    if (open !== null) {
      open.focus();
      return;
    }
    const panel = document.querySelector<HTMLElement>('[data-panel="files"]');
    if (panel !== null) land(panel, 0);
  }

  /**
   * Closes the file view, or the code search under it, and gives the arrows back to the graph.
   *
   * Whatever had the focus was in the view just closed or in the list it was opened from, and
   * either way the next arrow is meant for the commits.
   */
  function closeView() {
    if (diff.path !== null) diff.close();
    else grep.close();
    if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
  }

  function inCommitBox(target: EventTarget | null): boolean {
    return target instanceof Element && target.closest('#staging-compose') !== null;
  }

  function typedInTerminal(target: EventTarget | null): boolean {
    return (
      isTextTarget(target) &&
      target instanceof Element &&
      target.closest('[data-panel="terminal"]') !== null
    );
  }

  /**
   * Whether the focus is on the graph, or on nothing.
   *
   * The graph's rows are kept out of the tab order, so a key meant for it arrives from the
   * page itself or from the row the pointer last clicked.
   */
  function onGraph(target: EventTarget | null): boolean {
    if (target === document.body || target === document.documentElement) return true;
    return target instanceof Element && target.closest('button.hit') !== null;
  }

  /**
   * Whether something is open over the window, which has Escape first.
   *
   * The overlays listen on the window too, and this listener runs before theirs, so it cannot
   * wait to see whether one of them took the key: it asks the page what is open instead.
   */
  function covered(): boolean {
    return showStart || overlaid();
  }

  /** Whether a menu or a dialog is open. */
  function overlaid(): boolean {
    return document.querySelector('[role="dialog"], [role="menu"]') !== null;
  }

  /**
   * Whether Escape goes back from a new tab's start page to the repository under it, as the
   * page's × does. Not from its fields, nor from under something opened over it.
   */
  function leavesStart(event: KeyboardEvent): boolean {
    return (
      event.key === 'Escape' &&
      showStart &&
      tabs.session.tabs.length > 0 &&
      !isTextTarget(event.target) &&
      !overlaid()
    );
  }

  /**
   * Whether a key the window binds is the window's to answer where it was pressed. The keys
   * that move the focus or close a view are left alone while something covers the window,
   * which holds the focus itself.
   */
  function applies({ id, group }: Binding, target: EventTarget | null): boolean {
    // A key typed in the shell is the shell's, and xterm passes Ctrl+Shift with a letter on:
    // one slip there staged or unstaged every file, a staging built hunk by hunk thrown away.
    if (group === 'Repo actions' && typedInTerminal(target)) return false;
    // The start page has no repository on it, and the one behind still answered, the one whose
    // tab closed last too: Ctrl+Shift+S staged every file there and Ctrl+Z undid its last
    // operation.
    if ((group === 'Repo actions' || id === 'undo' || id === 'redo') && onStart) return false;
    // Every field reads keys as the commit box does: Ctrl+Enter in the code search's paths
    // committed the half-written message.
    if (FROM_THE_MESSAGE.has(id) && isTextTarget(target) && !inCommitBox(target)) return false;
    if (id === 'files.focus') return onGraph(target) && !covered();
    if (id === 'view.close') return (diff.path !== null || grep.at !== null) && !covered();
    if (id === 'pane.next' || id === 'pane.previous') return !covered();
    // Each moves the caret into a panel, and under a dialog the Enter that ended what was typed
    // there answered the dialog; under the start page the panel was not there to answer.
    if (id === 'filter.focus' || id === 'commit.focus') return !covered();
    return true;
  }

  /**
   * Re-reads the diff on screen, following a working-copy file that has left the side shown.
   *
   * Staging a whole file moves it to the other list and discarding it takes it out of both; the
   * panel was left saying the file had no changes, about a file no longer listed anywhere.
   */
  async function reloadDiff(repo: string) {
    await diff.reload(repo);
    const open = diff.path;
    const side = diff.source;
    if (open === null || diff.file !== null || diff.error !== null) return;
    if (side !== 'staged' && side !== 'unstaged') return;
    const listed = (entries: StatusEntry[]) => entries.some((e) => e.path === open);
    if (listed(side === 'staged' ? worktree.staged : worktree.unstaged)) return;
    if (listed(side === 'staged' ? worktree.unstaged : worktree.staged)) {
      await diff.openWorking(repo, side === 'unstaged', open);
    } else {
      diff.close();
    }
  }

  /**
   * The webview's own context menu, which Coral does not want and mostly did not ask about.
   *
   * Right-clicking anywhere this window has no menu of its own — the graph's empty space, a
   * panel's background, the dimmed backdrop of a dialog — brought up Back, Forward, Reload and
   * Inspect Element. Reload restarts the interface and takes a half-written commit message
   * with it, and Back navigates a page nobody using this knows is a page.
   *
   * Left alone in the two places the platform menu is the only way to reach the clipboard:
   * inside a field, and over selected text.
   */
  function platformMenu(event: MouseEvent) {
    const target = event.target as HTMLElement | null;
    if (target?.closest('input, textarea')) return;
    if ((window.getSelection()?.toString() ?? '') !== '') return;
    event.preventDefault();
  }

  /**
   * The title strip's own menu, which is where a browser puts this same choice.
   *
   * There is no Preferences pane for it because the case it exists for is a window manager
   * that handles an undecorated window badly, and somebody in that case needs the way out to
   * be on the thing that is misbehaving rather than three clicks inside it.
   */
  function stripMenu(event: MouseEvent) {
    const target = event.target as HTMLElement | null;
    // The tabs carry their own menu, and a group its own; only the bare strip answers here.
    if (target?.closest('.tab, .band, button')) return;
    event.preventDefault();
    event.stopPropagation();
    const system = views.current.systemTitleBar;
    menu = {
      x: event.clientX,
      y: event.clientY,
      items: [
        {
          kind: 'item',
          label: system ? 'Hide the system title bar' : 'Use the system title bar',
          run: () => void useSystemTitleBar(!system),
        },
        { kind: 'separator' },
        {
          kind: 'item',
          label: maximised ? 'Restore' : 'Maximise',
          run: () => void toggleMaximise(),
        },
      ],
    };
  }

  /** How far the pointer must move before a press on the strip becomes a window drag. */
  const DRAG_SLOP = 4;

  /**
   * Whether a press landed on the strip itself rather than on something in it.
   *
   * Tabs are dragged with the pointer too, and every control has its own job. A panel's dismiss
   * backdrop is the subtle one: the tab drawer mounts its own inside this strip, and taking the
   * pointer to the window manager meant the click that closes it was never delivered, so
   * pressing outside the drawer did nothing at all.
   */
  function onBareStrip(event: MouseEvent): boolean {
    const target = event.target as HTMLElement | null;
    return !target?.closest('button, a, input, textarea, select, .tab, .scrim');
  }

  /**
   * Maximises or restores the window on a double click of the bare strip, as a desktop's own
   * title bar does.
   *
   * Not `data-tauri-drag-region`, whose double click also lands on a tab: a tab strip is
   * somewhere people click twice by accident, and the window jumping to full size for that is
   * why this was once turned off altogether.
   */
  function stripDoubleClick(event: MouseEvent) {
    if (event.button !== 0 || !onBareStrip(event)) return;
    void toggleMaximise();
  }

  /**
   * Moves the window, by dragging anywhere in the strip that is not something to press.
   *
   * The pointer reaches the window manager only once it has actually moved. Handing it over on
   * the press itself made a plain click a drag of zero distance, and a window manager that
   * snaps a drag near the top of the screen answered that by maximising — so clicking the
   * strip, which is at the top of the screen by definition, threw the window full size.
   */
  function stripDrag(event: MouseEvent) {
    if (event.button !== 0 || !onBareStrip(event)) return;
    event.preventDefault();

    const from = { x: event.clientX, y: event.clientY };
    const moved = (e: MouseEvent) => {
      if (Math.abs(e.clientX - from.x) < DRAG_SLOP && Math.abs(e.clientY - from.y) < DRAG_SLOP) {
        return;
      }
      done();
      void startDragging();
    };
    const done = () => {
      window.removeEventListener('mousemove', moved);
      window.removeEventListener('mouseup', done);
    };
    window.addEventListener('mousemove', moved);
    window.addEventListener('mouseup', done);
  }

  async function useSystemTitleBar(on: boolean) {
    views.set('systemTitleBar', on);
    await setDecorations(on);
    decorated = await isDecorated();
  }

  /** Every ref and where it points, as one string, to tell whether an action moved anything. */
  function refSignature(): string {
    // The stash stack too: the graph draws all of it, and it is a reflog, so dropping a stash
    // below the top moves no ref and left the dropped one drawn.
    const stack = stashes.list.map((s) => `stash@${s.oid}`);
    return [...refs.all.map((r) => `${r.name}@${r.target}`), ...stack].join('\u0000');
  }

  /**
   * A failure titled with the name the engine gave the operation, so it reads as the
   * counterpart of the success it would have been — "tag v1.0 failed" against "tag v1.0
   * complete". Only one that belongs to no named operation says nothing in particular.
   */
  function failedTitle(what: string | null): string {
    return what === null ? 'Something went wrong' : `${what} failed`;
  }

  /**
   * Reads again what a failed action can still have moved.
   *
   * A cleanup refused on its third branch has deleted the first two, and the engine journals
   * them so undo can bring them back. The watcher's word on that arrived while the action held
   * the window and was let go, so without this the panel went on listing two branches that were
   * gone and Undo did not know there was anything to undo.
   */
  async function afterFailure(path: string, before: string) {
    await Promise.all([refs.load(path), worktree.load(path)]);
    if (!inFront(path)) return;
    if (refSignature() !== before) {
      graph.forget();
      await graph.open(path);
      if (!inFront(path)) return;
      await Promise.all([refs.load(path), stashes.load(path)]);
    }
    void readJournal(path);
  }

  /**
   * What the last action failed with, for the form that asked for it.
   *
   * Not `actions.report`: the reload after a failure reads the status, and starting that
   * clears the line along the bottom, so a form reading the report showed nothing by the time
   * the failure could have been read.
   */
  let failure = $state<string | null>(null);

  /**
   * Runs an action and reloads whatever it could have changed.
   *
   * Refs and status always, the graph only when a ref actually moved: rewalking 1.4M commits
   * after a stash that touched no ref would freeze the window for five seconds for nothing.
   *
   * `at` is the repository a step of something larger belongs to. A chain — stash, check out,
   * put back — took each step's repository from whichever tab was in front as it started, and
   * another tab chosen meanwhile had the rest of the chain run in it. Every read after an await
   * asks again whether that repository is still the one in front.
   *
   * False for a push the remote turned away, which ran without failing: a tag's replacement
   * declined too took down the notice that the remote kept its own.
   */
  async function act(action: Action, at: string | null = null): Promise<boolean> {
    const path = at ?? info?.path;
    if (path === undefined) return false;
    const visit = visitOf(path);
    const before = refSignature();
    failure = null;
    // Asked over another tab, which names the host; not once the repository is put away, which
    // a tab not yet shown can leave unsettled for a moment.
    const outcome = await actions.run(path, action, async () => {
      await closedAway.settled(path);
      return visit === visitOf(path);
    });
    // Another tab came to the front while this ran. Its toast says how it went and names the
    // repository; the rest is left alone. Reading this repository again put its branches and
    // files into the window showing the other one, and a follow-up offered here — merge or
    // rebase after a pull that diverged — ran in whichever repository was showing.
    const here = () => inFront(path, visit);
    const away = !here();
    if (away) {
      // The status line names no repository, so the toast, which does, carries it alone.
      const report = actions.report;
      actions.clear();
      if (!outcome && report) toasts.push('error', failedTitle(report.what), report.text, path);
      if (!outcome) return false;
    }
    if (!outcome) {
      failure = actions.report?.text ?? null;
      // A pull that cannot fast-forward is not a failure, it is a question. Answering it with
      // git's own four lines of hints, in a toast, was the worst of both.
      if (action.kind === 'pull' && action.mode === 'ffOnly' && hasDiverged(actions.report?.text)) {
        await offerToIntegrate(action, path, visit);
        return false;
      }
      if (action.kind === 'pull' && action.autostash !== true) {
        const files = inTheWay(actions.report?.text);
        if (files !== null) return offerToStashAround(action, files, path);
        if (refusedToRebase(actions.report?.text)) return offerToStashAround(action, null, path);
      }
      if (action.kind === 'checkout' || (action.kind === 'branchCreate' && action.checkout)) {
        const files = inTheWay(actions.report?.text);
        if (files !== null) return offerToCarry(action, files, path);
      }
      // `actions` keeps the message for the status line; the toast is what carries it to
      // someone who is not looking at the bottom of the window.
      if (actions.report) {
        toasts.push('error', failedTitle(actions.report.what), actions.report.text, path);
      }
      await afterFailure(path, before);
      return false;
    }

    // The user's own fetch is as fresh as one on the timer, so the timer counts from it. The
    // locks live on the server too, and a fetch is when the window asks it what is new.
    if (action.kind === 'fetch' || action.kind === 'pull') {
      autoFetch.fetched(path);
      if (info?.path === path) void lfs.load(path);
    }

    const said = outcomeToast(
      action.kind,
      outcome.what,
      outcome.message,
      outcome.conflicted,
      outcome.stopped,
    );
    const announced = toasts.push(said.kind, said.title, said.detail, path);
    // A push the remote turned away ran without failing, and says so whichever tab is in
    // front by now: read as landed, a tag's refused replacement took down the notice that
    // the remote kept its own.
    const landed = !((action.kind === 'push' || action.kind === 'forcePush') && outcome.conflicted);
    // An operation that stopped on conflicts says so until it is dismissed, which is right for
    // a failure nobody was watching and wrong once the window itself has settled it: the notice
    // sat in the corner through resolving that merge, committing it and everything after.
    // Only for the tab in front: its dismissal follows this tab's merge state.
    if (away) return landed;
    // Not for a push: one the remote turned away comes back marked conflicted too, and a merge
    // begun and ended in the terminal afterwards took its notice down with it.
    if ((outcome.conflicted || outcome.stopped) && action.kind !== 'push' && action.kind !== 'forcePush') {
      stoppedToast = announced;
    }

    // Not for a deletion. A refused delete is refused because the remote will not part with
    // that branch — it is protected, or it is the default one — and neither pulling it nor
    // forcing it changes that. Offering both would be offering to force a deletion, which is
    // not a thing anybody should be one click from.
    if (
      action.kind === 'push' &&
      !action.forceWithLease &&
      !action.delete &&
      wasRejected(outcome.message)
    ) {
      await offerToForce(action, outcome.message, announced, path, visit);
      if (!here()) return landed;
    }

    // Stashes always, not only when a ref moved. The stack is a reflog rather than a ref, so
    // dropping or applying anything but the top leaves `refs/stash` exactly where it was — and
    // the panel went on listing an entry that had been dropped, whose index now names nothing.
    // `git stash list` reads one reflog and costs nothing, kernel or not.
    await Promise.all([
      refs.load(path),
      worktree.load(path),
      merge.load(path),
      bisect.load(path),
      stashes.load(path),
    ]);
    if (!here()) return landed;
    if (outcome.stopped) merge.stoppedBy(outcome.message, outcome.conflicted);
    // A working tree added or removed moves no ref, so nothing below reloads the list, and the
    // watcher does not see it either: a new working tree from a commit's menu was in git and
    // nowhere in the window until something else happened to read the list again.
    if (action.kind === 'worktreeAdd' || action.kind === 'worktreeRemove') {
      await worktrees.load(path);
      if (!here()) return landed;
    }
    const after = refSignature();
    // Fetching more of a shallow clone's history moves no ref and makes the walk longer.
    if (action.kind === 'deepen') {
      const opened = await open(path).catch(() => null);
      if (!here()) return landed;
      if (opened) info = opened;
    }
    if (before !== after || action.kind === 'deepen') {
      // `forget` first, as the scope rewalk does and for the same reason: a ref moved, so the
      // rows on screen are a different set of commits rather than a stale copy of this one.
      // Kept, the graph took the reloading path, which skips the fast first paint and repaints
      // only when the exact walk is done. A pull that brought four months of the kernel
      // therefore left the old tip on screen, saying nothing, for the fifty seconds that took
      // — and the only way anyone found to see the new commits was to close the tab.
      graph.forget();
      await graph.open(path);
      if (!here()) return landed;
      // Again, after the walk. The row a ref carries belongs to the walk it was read from,
      // and an action that moves a ref usually changes the shape of the walk as well — a
      // fetch that brings one commit in shifts every row below it by one. Read before the
      // walk, as they have to be to tell whether anything moved at all, every pill then sat
      // one commit out. The watcher path has always done it in this order and says why.
      await Promise.all([refs.load(path), stashes.load(path)]);
    }

    // The journal is a file beside the repository, so nothing else in the window notices that
    // an action moved it. Left unread until the next thing that reloads everything, undo and
    // redo described the repository as it was two actions ago: the button named one operation
    // in its tooltip and then undid a different one.
    void readJournal(path);

    if (movesHead(action)) {
      const opened = await open(path).catch(() => null);
      if (!here()) return landed;
      if (opened) info = opened;
      await focusHead();
    }
    return landed;
  }

  /**
   * The notice that an operation stopped on conflicts, so it can go when they are settled.
   *
   * Deliberately not `$state`. The effect below must run when the operation ends and not when
   * this is set: the merge state is read after the action returns, so tracking this dismissed
   * the notice in the same breath as raising it.
   */
  let stoppedToast: number | null = null;

  /**
   * Takes that notice down once nothing is stopped any more.
   *
   * A merge can end by being continued, by being aborted, or from the terminal beside it, so
   * this watches the state rather than the button that changed it.
   */
  $effect(() => {
    if (merge.inProgress || stoppedToast === null) return;
    toasts.dismiss(stoppedToast);
    stoppedToast = null;
  });

  /** git's own words for a fast-forward it will not do because both sides have moved. */
  function hasDiverged(message: string | undefined): boolean {
    if (message === undefined) return false;
    return (
      message.includes('Diverging branches') ||
      message.includes('Not possible to fast-forward') ||
      message.includes('not possible to fast-forward')
    );
  }

  /**
   * A pull that cannot fast-forward, put as the choice it actually is.
   *
   * The button pulls fast-forward only, which is the safe reading of "bring me up to date": it
   * writes no merge commit nobody asked for. When both sides have moved git refuses, and
   * refusing is right — but it says so in four lines of advice about `git config pull.rebase`,
   * and the two things that can actually be done from here are already on this button's own
   * caret. This is the same courtesy a refused push has always had.
   */
  async function offerToIntegrate(action: Extract<Action, { kind: 'pull' }>, at: string, visit: number) {
    // A pull goes into whatever is checked out when it runs, and a checkout in a terminal while
    // the question was open rebased that branch instead. Named, the engine refuses it there.
    const into = action.into ?? headName ?? undefined;
    const branch = headName ?? 'This branch';
    const merged = await unpushedMerges(at).catch(() => false);
    if (!inFront(at, visit)) return;
    const { choice } = await ask({
      arrived: true,
      title: `${branch} and the remote have both moved`,
      detail:
        'A pull that only fast-forwards cannot bring these together, because each has commits ' +
        'the other does not. Merging keeps both lines of work and writes a commit that joins ' +
        'them. Rebasing puts the commits made here on top of the remote\'s, which rewrites ' +
        'them and gives them new object ids.' +
        (merged ? `\n\n${MERGE_KEPT}` : ''),
      asksText: false,
      placeholder: '',
      initial: '',
      choices: [
        { id: 'merge', label: 'Pull, merging', primary: merged },
        { id: 'rebase', label: 'Pull, rebasing' },
      ],
    });
    if (choice === 'merge') await act({ ...action, mode: 'merge', into }, at);
    else if (choice === 'rebase') await act({ ...action, mode: 'rebase', into }, at);
  }

  /**
   * A pull that uncommitted work is in the way of, put as the question it is.
   *
   * git refuses rather than overwrite the work, which is right, and the way past it — stash,
   * pull, apply — was three steps nobody was told about. `--autostash` is those three.
   */
  async function offerToStashAround(
    action: Extract<Action, { kind: 'pull' }>,
    files: string[] | null,
    at: string,
  ): Promise<boolean> {
    // Named for the branch it was for, as offerToIntegrate's is.
    const into = action.into ?? headName ?? undefined;
    // null is a rebase, which git refuses over any uncommitted work and names no file for.
    const named = files === null ? null : files.length === 1 ? files[0] : `${files.length} files`;
    const why =
      named === null
        ? 'git will not rebase while there are uncommitted changes, even ones the pull does not touch. '
        : 'The pull changes what you are still working on, and git will not overwrite it. ';
    // Asked once the fetch is done: git turns the pull away only after fetching.
    const { choice } = await ask({
      arrived: true,
      title: named === null ? 'Uncommitted changes are in the way' : `Uncommitted changes to ${named} are in the way`,
      detail:
        why +
        'Coral can stash your changes, pull, and put them back. If they clash with what came ' +
        'in, the clash is marked in the files and your changes stay in the stash.',
      asksText: false,
      placeholder: '',
      initial: '',
      choices: [{ id: 'stash', label: 'Stash, pull and put back', primary: true }],
    });
    return choice === 'stash' ? act({ ...action, autostash: true, into }, at) : false;
  }

  /**
   * A checkout that uncommitted work is in the way of, with the two things that can be meant.
   *
   * Work started on the wrong branch is taken along: stashed, checked out, applied. Work that
   * belongs where it is goes into a stash and stays there. git has no switch for either, and
   * its own answer was the error, in a toast, with nothing to do about it here.
   */
  async function offerToCarry(
    action: Extract<Action, { kind: 'checkout' } | { kind: 'branchCreate' }>,
    files: string[],
    at: string,
  ): Promise<boolean> {
    const target = action.kind === 'checkout' ? action.rev : action.name;
    const named = files.length === 1 ? files[0] : `${files.length} files`;
    const { choice } = await ask({
      arrived: true,
      title: `Uncommitted changes to ${named} are in the way`,
      detail:
        `${target} has a different version, and git will not check it out over your changes. ` +
        'Coral can stash them, check it out, and put them back there; if they clash with it, ' +
        'the clash is marked in the files and they stay in the stash. Or they can stay in the ' +
        'stash for later.',
      asksText: false,
      placeholder: '',
      initial: '',
      choices: [
        { id: 'carry', label: 'Take them along', primary: true },
        { id: 'leave', label: 'Leave them in a stash' },
      ],
    });
    if (choice !== 'carry' && choice !== 'leave') return false;
    if (!(await act({ kind: 'stashPush', message: `before checking out ${target}` }, at))) return false;
    if (!(await act(action, at))) {
      // Back where they were, on the branch they were made on, rather than left in a stash
      // nobody asked for.
      await act({ kind: 'stashApply', index: 0, pop: true }, at);
      return false;
    }
    if (choice === 'leave') return true;
    return act({ kind: 'stashApply', index: 0, pop: true }, at);
  }

  /**
   * Whether git refused a ref rather than failing to reach the remote.
   *
   * Read from the porcelain summary rather than from the exit code, which is the same for a
   * rejection and for a server that would not answer. Only a rejection has a next move.
   */
  function wasRejected(message: string): boolean {
    return /\[rejected\]|non-fast-forward|fetch first|stale info/iu.test(message);
  }

  /**
   * What to do about a push git would not take.
   *
   * Offered from here because a toast cannot be acted on. `notice` is the toast that reported
   * the rejection; it goes once the way out chosen here has worked, or it went on saying the
   * push was rejected beside the pull that had dealt with it.
   *
   * A branch is forced on the plan read here, not on whatever the remote-tracking ref says
   * when the force runs: a fetch landing while this question was open, from the timer or the
   * terminal beside the graph, once let a bare lease force a teammate's commit away.
   */
  async function offerToForce(
    action: Extract<Action, { kind: 'push' }>,
    message: string,
    notice: number,
    at: string,
    visit: number,
  ) {
    if (action.refspec?.startsWith('refs/tags/') === true) {
      await offerToReplaceTag(action, message, notice, at);
      return;
    }
    // A tag sent along with the branch and turned away on its own asks nothing of the branch:
    // a pull answers none of it, and the notice says which tag it was.
    const refused = refusedRefs(message);
    if (!refused.some((ref) => ref.startsWith('refs/heads/'))) return;
    // Read before the plan, whose answer may come with another branch checked out.
    const from = pushedFrom(action);
    const head = headName;
    // A rebase replays a merge's incoming commits as new ones and asks its conflicts again, so
    // with a merge here the pull that keeps it leads. A failure reads as no merge, which is the
    // offer this made before it asked; a plan that cannot be read offers no force at all.
    // Where each remote pushes is read again: one changed in a terminal since the window
    // opened was answered with a pull from where the push no longer goes.
    const [merged, plan] = await Promise.all([
      from.kind === 'elsewhere' ? false : unpushedMerges(at).catch(() => false),
      forcePlan(at, action.remote, action.refspec === null ? null : pushedBranch(action.refspec)).catch(
        () => null,
      ),
      remotes.load(at),
    ]);
    if (!inFront(at, visit)) return;
    // git pushes to every push URL a remote has, and a pull from the fetch URL answers none
    // but that one.
    const pullsWherePushed = (name: string) =>
      !remotes.list.some((r) => r.name === name && !r.pushesWhereItFetches);
    const pull = pullAnswering(message, plan, from, action.remote, head, pullsWherePushed);
    const { detail, choices } = branchRefusal(message, plan, merged, from, pull !== null);
    if (choices.length === 0) return;
    const { choice } = await ask({
      arrived: true,
      title: 'The remote refused it',
      detail,
      asksText: false,
      placeholder: '',
      initial: '',
      choices,
    });
    // The notice goes only when the branch was all that was turned away: for the rest it is
    // the one record of what did not land.
    const settled = refused.length === 1;
    if ((choice === 'rebase' || choice === 'merge') && pull !== null) {
      // A pull goes into whatever is checked out when it runs, and a checkout in the terminal
      // while the question was open rebased that branch instead. Named, it is refused where
      // the window has yet to see such a checkout, which waits on a status of the whole tree.
      if (!inFront(at, visit)) return;
      if (headName !== head) {
        const now = headName ?? 'a detached HEAD';
        toasts.push('info', 'Nothing pulled', `${now} is checked out now, not ${head}. Check ${head} out to pull into it.`, at);
        return;
      }
      const pulled = await act({ kind: 'pull', remote: pull.remote, mode: choice, into: pull.into }, at);
      // A pull that stopped on conflicts has not settled anything yet, and the notice is the
      // record of what still did not land.
      if (pulled && settled && inFront(at, visit) && !merge.inProgress) toasts.dismiss(notice);
      return;
    }
    if (choice !== 'force' || plan === null) return;
    const { remote, branch } = plan.lease;
    // `act` says the push ran, and one refused as stale ran too: only the branch landing where
    // it was sent settles what the notice says did not.
    if ((await act({ kind: 'forcePush', lease: plan.lease }, at)) && settled && inFront(at, visit) && holdsBranch(refs.all, remote, branch)) {
      toasts.dismiss(notice);
    }
  }

  /** A remote branch split at its remote's own name, which may hold a slash. */
  function remoteBranchOf(ref: PlacedRef): RemoteBranch | null {
    const kind = ref.kind;
    return kind.kind === 'remote_branch' ? { remote: kind.remote, branch: ref.short.slice(kind.remote.length + 1) } : null;
  }

  /** Which branch a push sent, as far as the question about its refusal is concerned. */
  function pushedFrom(action: Extract<Action, { kind: 'push' }>): PushedFrom {
    if (action.remote === null && action.refspec === null) return { kind: 'toolbar' };
    const branch = action.refspec === null ? headName : pushedBranch(action.refspec);
    return branch === null || branch === headName ? { kind: 'checkedOut' } : { kind: 'elsewhere', branch };
  }

  /**
   * A tag push git would not take: the remote already has one by that name.
   *
   * Pulling is not offered. It brings a branch's missing commits in and does nothing whatever
   * about a tag the remote already has, so it would be a click that changes nothing.
   */
  async function offerToReplaceTag(
    action: Extract<Action, { kind: 'push' }>,
    message: string,
    notice: number,
    at: string,
  ) {
    const name = action.refspec?.slice('refs/tags/'.length) ?? 'the tag';
    const { choice } = await ask({
      arrived: true,
      title: 'The remote refused it',
      detail:
        `${message.trim()}\n\n` +
        `The remote already has a tag called ${name}, pointing somewhere else. Forcing ` +
        'replaces whatever the remote holds under that name when you answer. Anyone who has ' +
        'already fetched the old one keeps it until they delete it.',
      asksText: false,
      placeholder: '',
      initial: '',
      choices: [{ id: 'force', label: `Replace ${name} on the remote`, danger: true }],
    });
    if (choice === 'force' && (await act({ ...action, forceWithLease: true }, at))) {
      toasts.dismiss(notice);
    }
  }

  /** The row under the pointer, if the loaded frame reaches it. */
  function rightClickRow(event: MouseEvent, row: number) {
    const local = localRow(graph.frame, row);
    if (local === null || !graph.frame) return;
    commitMenu(event, row, oidOf(graph.frame, local));
  }

  /**
   * What the window does when one of the revision menu's lines is chosen.
   *
   * Built here rather than passed down through each call because it is the same for all of
   * them: what changes between the row menu and the panel's is which lines are asked for.
   */
  const revisionActions = $derived<RevisionActions>({
    busy: actions.busy || worktree.busy,
    goTo: (ref) => void goTo(ref),
    checkout: (rev) => void act({ kind: 'checkout', rev }),
    merge: (rev, ffOnly) => void act({ kind: 'merge', rev, mode: ffOnly ? 'ffOnly' : 'auto' }),
    rebase: (onto) => void act({ kind: 'rebase', onto }),
    rebaseInteractively: (onto) => info && void rebase.load(info.path, onto),
    fastForwardBranch: (name, at) => void act({ kind: 'branchFastForward', name, at }),
    moveTag: (name, to) => void moveTag(name, to),
  });

  /**
   * The menu as a bare repository can actually use it.
   *
   * A bare repository has no checkout, and git refuses every operation that needs one:
   * checkout, merge, rebase, cherry-pick, reset, revert and every rewrite. Half the branch
   * menu was offered in one and answered "this operation must be run in a work tree" — the
   * same fault the ancestry lookup already guards against for a different reason.
   *
   * Stripped rather than disabled: a dozen greyed rows say nothing a reader can act on, and
   * the separators around them would be left framing nothing.
   */
  function withAWorktree(items: MenuItem[]): MenuItem[] {
    if (info?.isBare !== true) return items;
    const kept = items.filter((i) => i.kind === 'separator' || i.worktree !== true);
    // Separators that now sit against each other, or at either end, frame nothing.
    return kept.filter((item, i) => {
      if (item.kind !== 'separator') return true;
      const before = kept.slice(0, i).some((o) => o.kind !== 'separator');
      const after = kept.slice(i + 1).some((o) => o.kind !== 'separator');
      return before && after && kept[i - 1]?.kind !== 'separator';
    });
  }

  function checkoutsFor(row: number): MenuItem[] {
    const out = checkoutItems(labelsByRow.get(row) ?? [], headName, revisionActions);
    return out.length === 0 ? out : [...out, { kind: 'separator' }];
  }

  /**
   * Bringing what is on a row into the current branch, or putting the branch on top of it.
   *
   * The same four the ref panel offers, because a commit in the graph is where people reach
   * for them: the row is right there and the branch panel is not. Named for a ref on the row
   * when there is one, since that is what the user is looking at; a row with no label is named
   * by its commit, which merges and rebases just as well.
   */
  function combineFor(row: number, oid: string, where: Ancestry): MenuItem[] {
    const here = labelsByRow.get(row) ?? [];
    // Nothing sensible to say about a detached HEAD, which has no branch to move.
    if (headName === null) return [];

    const named =
      here.find((r) => r.kind.kind === 'local_branch') ??
      here.find((r) => r.kind.kind === 'remote_branch') ??
      here.find((r) => r.kind.kind === 'tag');
    const items = combineItems(named ?? null, oid, headName, where, revisionActions);
    return items.length === 0 ? [] : [...items, { kind: 'separator' }];
  }

  /** Moves a tag to the branch `to`, after saying what that costs anyone who already has it. */
  async function moveTag(name: string, to: string) {
    const yes = await confirmThat(
      `Fast-forward the tag ${name} to ${to}?`,
      `${name} stops pointing at the commit it was made for. Anyone who has already fetched ` +
        'it keeps the old one until they delete theirs, and the remote keeps it until this ' +
        'tag is force pushed.',
    );
    if (!yes) return;
    // The branch by its full name: a tag called like it was where git moved this one.
    await act({ kind: 'tagMove', name, at: `refs/heads/${to}` });
  }

  /** Where a revision stands relative to the current branch, for the menu about to open. */
  async function standingOf(rev: string): Promise<Ancestry> {
    if (!info) return 'diverged';
    try {
      return await revAncestry(info.path, rev);
    } catch {
      // Never the full set on a failure: offering an operation git will refuse is the bug
      // this answers. Diverged is the reading that offers nothing impossible.
      return 'diverged';
    }
  }

  /**
   * What can be done with one branch or tag, from the panel that lists them.
   *
   * The same three things people reach for — go to it, bring it in, put this work on top of it
   * — plus getting rid of it. A tag is checked out like anything else; git detaches for one,
   * and saying so is better than a menu that quietly does something else.
   */
  async function refMenu(event: MouseEvent, ref: PlacedRef) {
    event.preventDefault();
    // Read before the await: the event is recycled, and a menu that opens at 0,0 is worse
    // than one that opens a moment late.
    const at = { x: event.clientX, y: event.clientY };
    const head = headName ?? 'HEAD';
    const current = ref.short === headName;
    const busy = actions.busy || worktree.busy;
    const repo = info?.path;
    const where = ref.kind.kind === 'stash' ? 'diverged' : await standingOf(ref.short);
    // Its items act on the tab in front, and one chosen during the wait is not this ref's.
    if (!inFront(repo)) return;
    const items: MenuItem[] = [];

    if (ref.row !== null) {
      items.push({
        kind: 'item',
        label: 'Show it in the graph',
        run: () => ref.row !== null && void revealAt(ref.row, ref.peeled ?? ref.target),
      });
    }
    if (ref.kind.kind !== 'stash') {
      items.push({
        kind: 'item',
        label: `Compare ${ref.short} with…`,
        run: () => pickToCompare({ oid: ref.peeled ?? ref.target, name: ref.short }),
      });
    }

    // `upstream/main` checks out as `main`, and when `main` is the branch already out that is
    // nothing at all: the item claimed to make it track `upstream/main` and did not.
    const landsOnHead =
      ref.kind.kind === 'remote_branch' && withoutRemote(ref.short) === headName;
    if (!current && !landsOnHead) {
      const [label, hint] = checkoutOf(ref);
      items.push({
        kind: 'item',
        label,
        hint,
        disabled: busy,
        worktree: true,
        run: () => void goTo(ref),
      });
    }

    // With two remotes, a fork and the project it came from, which one a branch follows is
    // what pull brings in and push sends to.
    const follower =
      ref.kind.kind === 'remote_branch'
        ? refs.groups.local.find((r) => r.short === withoutRemote(ref.short))
        : undefined;
    if (ref.kind.kind === 'local_branch' && ref.upstream !== null) {
      items.push({
        kind: 'item',
        label: `Stop tracking ${ref.upstream}`,
        hint: ref.gone ? 'it is gone from the remote' : undefined,
        disabled: busy,
        run: () => void stopFollowing(ref.short, ref.upstream ?? ''),
      });
    }
    if (ref.kind.kind === 'local_branch') {
      items.push({
        kind: 'item',
        label: 'Clean up branches…',
        hint: 'merged and gone',
        disabled: busy,
        run: () => void openCleanup(),
      });
    }

    if (follower && follower.upstream !== ref.short) {
      items.push({
        kind: 'item',
        label: `Make ${follower.short} track ${ref.short}`,
        hint: follower.upstream === null ? undefined : `instead of ${follower.upstream}`,
        disabled: busy,
        run: () => void track(follower.short, ref.short, ref.name),
      });
    }

    // A branch that is only behind what it follows can be brought up to date where it stands.
    // The panel said so with its counter and nothing in its menu acted on it: the one way was
    // to check it out and pull. Not the checked-out one, which the pull button is for.
    if (
      ref.kind.kind === 'local_branch' &&
      !current &&
      ref.upstream !== null &&
      ref.behind > 0 &&
      ref.ahead === 0
    ) {
      const upstream = ref.upstream;
      items.push({
        kind: 'item',
        label: `Fast-forward ${ref.short} to ${upstream}`,
        hint: 'without checking it out',
        disabled: busy,
        run: () => revisionActions.fastForwardBranch(ref.short, upstreamRef(upstream)),
      });
    }

    if (ref.kind.kind === 'local_branch' && hosting.available) {
      items.push({ kind: 'separator' });
      items.push({
        kind: 'item',
        label: `Open a ${requestWord.toLowerCase()} from ${ref.short}`,
        disabled: busy,
        run: () => (proposing = ref.short),
      });
    }

    if (!current && ref.kind.kind !== 'stash' && headName !== null) {
      const combine = combineItems(ref, ref.short, head, where, revisionActions);
      if (combine.length > 0) items.push({ kind: 'separator' }, ...combine);
    }

    // Everything that can be done with the commit the ref is on, as the reference offers it:
    // a branch label is a place in the history as much as it is a name.
    const oid = ref.peeled ?? ref.target;
    items.push({ kind: 'separator' });
    items.push({ kind: 'item', label: 'Create branch here', run: () => void branchAt(oid) });
    items.push({
      kind: 'item',
      label: 'Cherry pick commit…',
      worktree: true,
      run: () => void cherryPick(oid),
    });
    items.push(resetItem(head, resetModes(oid, head), busy));
    items.push({
      kind: 'item',
      label: 'Revert commit',
      disabled: busy,
      worktree: true,
      run: () => void revertCommit(oid),
    });

    // What the graph is drawn from, which is a different question from what can be done to the
    // branch, and so sits in its own group.
    items.push({ kind: 'separator' });
    if (scope.solo === ref.name) {
      items.push({
        kind: 'item',
        label: 'Leave solo',
        hint: 'show every branch again',
        run: () => void soloRef(null),
      });
    } else {
      items.push({
        kind: 'item',
        label: `Solo ${ref.short}`,
        hint: 'walk only this one',
        run: () => void soloRef(ref),
      });
    }
    items.push({
      kind: 'item',
      label: scope.hidden.includes(ref.name) ? `Show ${ref.short}` : `Hide ${ref.short}`,
      // No hint. What hiding actually does — leave the commits another branch still reaches —
      // does not fit on a menu row, and the truncated half of it says the opposite.
      run: () => void toggleHidden(ref),
    });

    items.push({ kind: 'separator' });
    items.push({
      kind: 'item',
      label: ref.kind.kind === 'tag' ? 'Copy the tag name' : 'Copy the branch name',
      hint: ref.short,
      run: () => void copyName(ref.short),
    });
    items.push({ kind: 'item', label: 'Copy commit sha', run: () => void copySha(oid) });

    if (ref.kind.kind === 'local_branch') {
      const push = pushBranchItems(ref.short);
      if (push.length > 0) items.push({ kind: 'separator' }, ...push);
    }

    if (ref.kind.kind === 'local_branch') {
      items.push({ kind: 'separator' });
      items.push({
        kind: 'item',
        label: `Rename ${ref.short}…`,
        disabled: busy,
        run: () => void renameBranch(ref.short),
      });
    }

    if (ref.kind.kind === 'local_branch' && !current) {
      items.push({
        kind: 'item',
        label: `Delete ${ref.short}…`,
        danger: true,
        disabled: busy,
        run: () => void deleteBranch(ref.short),
      });
    } else if (ref.kind.kind === 'remote_branch') {
      items.push({ kind: 'separator' });
      items.push({
        kind: 'item',
        label: `Delete ${ref.short} from the remote…`,
        danger: true,
        disabled: busy,
        run: () => void deleteRemoteBranch(ref.short),
      });
    } else if (ref.kind.kind === 'tag') {
      items.push({ kind: 'separator' });
      items.push(...pushTagItems(ref.short));
      items.push({
        kind: 'item',
        label: `Delete the tag ${ref.short}…`,
        danger: true,
        disabled: busy,
        run: () => void deleteTag(ref.short),
      });
      items.push(...deleteTagRemoteItems(ref.short));
    }

    if (items.length === 0) return;
    menu = { x: at.x, y: at.y, items };
  }

  /**
   * Renames a local branch, including the one that is checked out.
   *
   * The engine and the CLI have had this since the beginning; the window was the one place it
   * could not be done. It leaves the upstream alone: git keeps the tracking configuration, and
   * the branch on the remote keeps the name it was pushed under until it is pushed again.
   */
  async function renameBranch(from: string) {
    await askUntilAccepted(
      from,
      (initial, refused) =>
        askText('Rename the branch', withRefusal(`${from} becomes:`, refused), initial),
      async (to) => (to === from ? true : settled(await act({ kind: 'branchRename', from, to }))),
      refusal,
    );
  }

  /**
   * Removes a branch from the remote it lives on.
   *
   * The remote and the branch are split out of the tracking name, since git wants them apart:
   * `git push github --delete probe/one`, not the name the panel shows. Only the leading
   * segment is the remote; the rest is the branch, however many slashes it has of its own.
   */
  async function deleteRemoteBranch(tracking: string) {
    const at = tracking.indexOf('/');
    if (at < 0) return;
    const remote = tracking.slice(0, at);
    const branch = tracking.slice(at + 1);
    const { choice } = await ask({
      title: `Delete ${branch} from ${remote}?`,
      detail:
        'It goes for everyone, not only here. Anyone who has already fetched it keeps their ' +
        'own copy, and any commit only this branch reached is left with no name on it. ' +
        'Nothing local is touched.',
      asksText: false,
      placeholder: '',
      initial: '',
      choices: [{ id: 'delete', label: `Delete ${branch}`, danger: true }],
    });
    if (choice !== 'delete') return;
    await act({
      kind: 'push',
      remote,
      setUpstream: false,
      refspec: branch,
      tags: false,
      forceWithLease: false,
      delete: true,
    });
  }

  /**
   * The remote a branch must be pushed to before the host can open a request from it, or
   * null when it is there already. The host's remote, as the engine picks it: `origin`, or
   * else the first.
   */
  function unpushedTo(branch: string | null): string | null {
    const remote = remotes.list.find((r) => r.name === 'origin') ?? remotes.list[0];
    if (branch === null || remote === undefined) return null;
    // As it is here, not by name: a refused push answered with a pull fetched the remote's
    // branch of that name, and the request opened from it without this one's commits.
    return filedAsPushed(remote.name, branch) ? null : remote.name;
  }

  /**
   * Whether the remote's branch, as last read, says the host has this one. Not where the
   * remote pushes to several URLs, not all of them where it fetches: git pushes to every one
   * and files the branch as pushed once any of them takes it, and with the host refusing it,
   * the request opened from the host's own. One push URL files it only when that one took it,
   * as for https fetched and ssh pushed to, where taken for nothing the request pushed again
   * each time and a teammate's commit since turned it away.
   */
  function filedAsPushed(remote: string, branch: string): boolean {
    const there = remotes.list.find((r) => r.name === remote);
    const filesWhatLanded = there !== undefined && (there.pushesWhereItFetches || there.pushUrls.length === 1);
    return filesWhatLanded && holdsBranch(refs.all, remote, branch);
  }

  /**
   * Where a push should go when nobody has said: `origin` if it is there, else the only one.
   *
   * Null when there are several and none is called `origin`, which is the case that has to be
   * asked about rather than guessed at.
   */
  const defaultRemote = $derived(
    remotes.list.find((r) => r.name === 'origin')?.name ??
      (remotes.list.length === 1 ? remotes.list[0]?.name ?? null : null),
  );

  /**
   * Sends one tag to a remote.
   *
   * Tags do not travel with a push; git sends them only when they are named, which is why a
   * tag made in the window sat there looking published and was on nobody else's machine.
   */
  function pushTag(name: string, remote: string) {
    void act({
      kind: 'push',
      remote,
      setUpstream: false,
      refspec: `refs/tags/${name}`,
      tags: false,
      forceWithLease: false,
      delete: false,
    });
  }

  /**
   * Takes a tag off a remote, leaving the local one alone.
   *
   * Pushing a tag was the only half of it the window had. Once a tag was out there the only
   * way back was a terminal, and deleting it here said as much: "a copy on a remote stays
   * until it is deleted there too", with nothing offering to do that.
   */
  async function deleteRemoteTag(name: string, remote: string) {
    const at = info?.path;
    const visit = visitOf(at);
    if (at === undefined) return;
    // Asked first, because the menu cannot know: a tag never pushed was offered for deletion
    // from the remote, and confirming it ended in git's "remote ref does not exist".
    // A remote that cannot be reached is left to the push below to report.
    const held = await remoteHasTag(at, remote, name).catch(() => true);
    // Another repository came to the front while the remote was asked. The question would be
    // put under its name, and confirming it deleted that repository's tag of the same name
    // from its own remote.
    if (!inFront(at, visit)) return;
    if (!held) {
      toasts.push(
        'info',
        `${remote} has no tag ${name}`,
        'It was never pushed there, or it has gone already.',
      );
      return;
    }
    const { choice } = await ask({
      arrived: true,
      title: `Delete ${name} from ${remote}?`,
      detail:
        'The tag goes for everyone, not only here. Anyone who has already fetched it keeps ' +
        'their own copy. The tag in this repository is left alone.',
      asksText: false,
      placeholder: '',
      initial: '',
      choices: [{ id: 'delete', label: `Delete ${name} from ${remote}`, danger: true }],
    });
    if (choice !== 'delete') return;
    const push: Action = {
      kind: 'push',
      remote,
      setUpstream: false,
      refspec: `refs/tags/${name}`,
      tags: false,
      forceWithLease: false,
      delete: true,
    };
    await act(push, at);
  }

  /** The menu items for pushing one tag: one remote, or a choice of them. */
  function pushTagItems(name: string): MenuItem[] {
    return tagRemoteItems(name, false);
  }

  /**
   * Sending a branch to a remote, from the branch's own menu.
   *
   * The toolbar's Push only ever means the branch you are standing on, so a branch that was
   * not checked out had no way to reach a remote at all: three topic branches ahead of origin
   * meant checking each one out to send it. The upstream is set, as the toolbar's does, since
   * a branch being pushed for the first time is the case this is for.
   */
  function pushBranchItems(name: string): MenuItem[] {
    return remoteChoice(`Push ${name}`, (remote) => void act(branchPush(remote, name, true)));
  }

  /** The same list again for taking the tag off a remote, which is the other half of pushing. */
  function deleteTagRemoteItems(name: string): MenuItem[] {
    return tagRemoteItems(name, true);
  }

  function tagRemoteItems(name: string, remove: boolean): MenuItem[] {
    const verb = remove ? 'Delete' : 'Push';
    return remoteChoice(
      `${verb} ${name}`,
      (remote) => (remove ? void deleteRemoteTag(name, remote) : pushTag(name, remote)),
      { danger: remove, preposition: remove ? 'from' : 'to', ellipsis: remove },
    );
  }

  /**
   * An action against one remote, as one line or as a choice of them.
   *
   * One remote is one item; more than one is a choice, whether or not one of them is called
   * origin. Falling back to the default when there were several made every other remote
   * unreachable — a repository with a mirror could push to origin and had no way at all to
   * send anything anywhere else.
   */
  function remoteChoice(
    what: string,
    at: (remote: string) => void,
    how: { danger?: boolean; preposition?: string; ellipsis?: boolean } = {},
  ): MenuItem[] {
    if (remotes.list.length === 0) return [];
    const busy = actions.busy || worktree.busy;
    const { danger = false, preposition = 'to', ellipsis = false } = how;
    if (remotes.list.length === 1) {
      const remote = remotes.list[0]?.name ?? 'origin';
      return [
        {
          kind: 'item',
          label: `${what} ${preposition} ${remote}${ellipsis ? '…' : ''}`,
          danger,
          disabled: busy,
          run: () => at(remote),
        },
      ];
    }
    return [
      {
        kind: 'submenu',
        label: `${what} ${preposition} a remote`,
        items: [...remotes.list]
          .sort((a, b) => Number(b.name === defaultRemote) - Number(a.name === defaultRemote))
          .map((r) => ({
            kind: 'item' as const,
            label: r.name,
            danger,
            disabled: busy,
            run: () => at(r.name),
          })),
      },
    ];
  }

  /**
   * Double-clicking a branch pill checks it out, which `docs/ui-spec.md` promised and nothing
   * did: the second click only landed on the row the first had already selected.
   *
   * Branches only. A tag detaches HEAD, which is a state to arrive at deliberately rather than
   * by a click that went one too far, and it stays on the menu where it says so.
   */
  function checkoutPill(label: PlacedRef) {
    if (!info || info.isBare || actions.busy || worktree.busy) return;
    const branch = label.kind.kind === 'local_branch' || label.kind.kind === 'remote_branch';
    if (!branch || label.short === headName) return;
    void goTo(label);
  }

  async function stopFollowing(branch: string, upstream: string) {
    if (!info) return;
    const path = info.path;
    try {
      await branchUnsetUpstream(path, branch);
    } catch (e) {
      toasts.push('error', `Could not stop ${branch} tracking ${upstream}`, messageOf(e));
      return;
    }
    toasts.push('ok', `${branch} follows nothing now.`);
    await Promise.all([refs.load(path), worktree.load(path)]);
  }

  /** Never offered by the cleanup sheet, however merged they are. */
  const LONG_LIVED = ['main', 'master', 'develop', 'development', 'trunk'];

  /** The branches the cleanup sheet offers, once asked for. */
  let cleanup = $state<{ into: string; merged: string[]; gone: string[] } | null>(null);

  /**
   * Finds what can go: branches merged into the one checked out, and branches whose upstream
   * was deleted on the remote. The second are offered but not ticked, since they hold commits.
   */
  async function openCleanup() {
    if (!info || headName === null) return;
    const repo = info.path;
    const visit = visitOf(repo);
    const into = headName;
    const before = openDialogs();
    let merged: string[];
    try {
      merged = await branchesMerged(repo, into);
    } catch (e) {
      toasts.push('error', 'Could not tell which branches are merged', messageOf(e), repo);
      return;
    }
    // The sheet deletes in whatever repository is in front: opened over another tab, it listed
    // this one's branches and deleted that one's of the same names.
    if (!inFront(repo, visit)) return;
    // A dialog that opened while the branches were read is on top, a question or the tab
    // search: opened now, the sheet sat beneath it holding its keys, and Tab and Enter reached
    // "Delete" behind it. Only one that opened since: the palette offers this over
    // Preferences, which was there before the read.
    if (question !== null || openedSince(before)) return;
    // The branches a repository lives on are merged into whatever grew from them, which makes
    // deleting them lossless and still nothing anybody means by cleaning up.
    const kept = (name: string) => LONG_LIVED.includes(name);
    const gone = refs.groups.local
      .filter((r) => r.gone && r.short !== headName && !merged.includes(r.short) && !kept(r.short))
      .map((r) => r.short);
    cleanup = { into, merged: merged.filter((b) => !kept(b)), gone };
  }

  async function deleteBranches(merged: string[], unmerged: string[]) {
    cleanup = null;
    await act({ kind: 'branchDeleteMany', merged, unmerged });
  }

  // `full` to git, which refused a short name a local branch called `origin/foo` shared.
  async function track(branch: string, upstream: string, full: string) {
    if (!info) return;
    const path = info.path;
    try {
      await branchSetUpstream(path, branch, full);
    } catch (e) {
      toasts.push('error', `Could not make ${branch} track ${upstream}`, messageOf(e));
      return;
    }
    toasts.push('ok', `${branch} tracks ${upstream} now.`);
    await Promise.all([refs.load(path), worktree.load(path)]);
  }

  /**
   * Goes to a ref, asking first when a remote branch already has a local branch of its name.
   *
   * `git checkout topic` for `origin/topic` lands on the existing local `topic`, wherever that
   * happens to be. When the two have diverged that is not what asking for the remote one looks
   * like it does, and the local branch quietly wins. So the choice is put to the user, as
   * GitKraken does: go to the local branch as it stands, or move it onto the remote first.
   */
  async function goTo(ref: PlacedRef) {
    const at = info?.path ?? null;
    const visit = visitOf(at ?? undefined);
    const name = withoutRemote(ref.short);
    if (ref.kind.kind !== 'remote_branch' || name === '') {
      // A tag by its full name, which detaches at it: by its short one, a branch of the same
      // name was checked out instead. A branch by its short one, which switches to it.
      await act({ kind: 'checkout', rev: ref.kind.kind === 'tag' ? ref.name : ref.short }, at);
      return;
    }
    const local = refs.groups.local.find((r) => r.short === name);
    if (!local) {
      // Made from the remote branch itself, as git's guess makes it and tracking it as that
      // does: by the name alone git guesses only where nothing else answers to it, and a tag
      // `foo`, or a local `x` for `origin/heads/x`, was checked out detached instead.
      await act({ kind: 'branchCreate', name, at: ref.name, checkout: true }, at);
      return;
    }
    if (local.target === ref.target) {
      await act({ kind: 'checkout', rev: name }, at);
      return;
    }

    const { choice } = await ask({
      title: `${name} is already here`,
      detail: divergence(local, ref),
      asksText: false,
      placeholder: '',
      initial: '',
      choices: [
        { id: 'checkout', label: `Checkout ${name}`, primary: true },
        // A hard reset: local commits lose their name and the working copy goes with them.
        // The detail beside it says so; the button says so too.
        { id: 'reset', label: `Reset ${name} to ${ref.short}`, danger: true },
      ],
    });
    if (choice === null) return;
    // The reset only ever runs on a branch the checkout confirmed we are on. Ordering it the
    // other way, or running it regardless, resets whatever HEAD was left on when the checkout
    // failed — which is the one outcome nobody asked for.
    if (!(await act({ kind: 'checkout', rev: name }, at)) || choice !== 'reset') return;
    if (putAwaySince(at, visit)) return;
    // The remote's by its full name: a local branch named `origin/foo` was reset to instead.
    await act({ kind: 'reset', rev: ref.name, mode: 'hard' }, at);
  }

  /** How the local branch and its remote differ, in the words the reset dialog needs. */
  async function deleteBranch(name: string) {
    const at = info?.path;
    const visit = visitOf(at);
    // Coral deletes with `-D`, so git's own refusal never arrives and this question is the
    // only thing between a misclick and an orphaned commit. It said the same alarming
    // sentence either way, which is wrong twice over: a branch this one already contains
    // loses nothing at all, and a warning that always fires is one nobody reads.
    const where = await standingOf(name);
    // The question belongs to the tab it was asked about; one chosen meanwhile is not it.
    if (!inFront(at, visit)) return;
    const contained = where === 'behind' || where === 'same';
    const { choice } = await ask({
      title: `Delete ${name}?`,
      detail: contained
        ? `The branch goes. Every commit on it is on ${headName ?? 'this branch'} as well, so ` +
          'nothing is lost with the name.'
        : 'The branch goes; the commits on it stay until git collects them, and are hard to ' +
          `find again without it. ${headName ?? 'This branch'} does not have them, so anything ` +
          'only this branch reached is effectively gone.',
      asksText: false,
      placeholder: '',
      initial: '',
      choices: [{ id: 'delete', label: `Delete ${name}`, danger: true }],
    });
    if (choice !== 'delete') return;
    await act({ kind: 'branchDelete', name, force: true }, at);
  }

  async function deleteTag(name: string) {
    const { choice } = await ask({
      title: `Delete the tag ${name}?`,
      detail: 'The tag goes here. A copy on a remote stays until it is deleted there too.',
      asksText: false,
      placeholder: '',
      initial: '',
      choices: [{ id: 'delete', label: `Delete ${name}`, danger: true }],
    });
    if (choice !== 'delete') return;
    await act({ kind: 'tagDelete', name });
  }

  /**
   * Which of a merge's parents to treat as the mainline, or null when the user backed out.
   *
   * A merge has two sides, so undoing or replaying one means saying which side to keep. git
   * requires it and, asked without one, answers "is a merge but no -m option was given" —
   * a sentence about its command line rather than about the repository, which is what the
   * window used to hand over. Undefined for anything that is not a merge, where git refuses
   * the option instead.
   */
  async function mainlineFor(oid: string, verb: string): Promise<number | null | undefined> {
    if (!info) return undefined;
    const path = info.path;
    const visit = visitOf(path);
    const parents = await commitDetail(path, oid)
      .then((d) => d.commit.parents)
      .catch(() => []);
    // Read in another repository than the one in front now: the commit is not this one's.
    if (!inFront(path, visit)) return null;
    if (parents.length < 2) return undefined;

    const { choice } = await ask({
      title: `Which side should the ${verb} keep?`,
      detail:
        'This is a merge, so it has more than one line of history behind it. The side you ' +
        'keep is the one the change is measured against; the other side is what is undone ' +
        'or replayed.',
      asksText: false,
      placeholder: '',
      initial: '',
      choices: parents.map((p, i) => ({
        id: String(i + 1),
        label: `${i === 0 ? 'The branch it was merged into' : 'The branch that came in'} — ${p.slice(0, 7)}`,
        primary: i === 0,
      })),
    });
    return choice === null ? null : Number(choice);
  }

  /** Undoes one commit, asking which side to keep when it is a merge. */
  async function revertCommit(oid: string) {
    const at = info?.path ?? null;
    const mainline = await mainlineFor(oid, 'revert');
    if (mainline === null) return;
    await act({ kind: 'revert', revs: [oid], mainline }, at);
  }

  /**
   * Cherry picking, and whether to record it straight away.
   *
   * Two different things, and the reference asks rather than choosing: committing lands it on
   * this branch now, while stopping short leaves it staged so it can be changed, split, or
   * folded into something else first.
   */
  async function cherryPick(oid: string) {
    const at = info?.path ?? null;
    const mainline = await mainlineFor(oid, 'cherry pick');
    if (mainline === null) return;
    const commit = await commitPicked(1);
    if (commit === null) return;
    await act({ kind: 'cherryPick', revs: [oid], commit, mainline }, at);
  }

  async function cherryPickMany(revs: string[]) {
    const commit = await commitPicked(revs.length);
    if (commit === null) return;
    await act({ kind: 'cherryPick', revs, commit, mainline: undefined });
  }

  /** Whether cherry-picked changes are committed at once or left staged; null for neither. */
  async function commitPicked(count: number): Promise<boolean | null> {
    const { choice } = await ask({
      title: 'Commit the cherry picked changes?',
      detail:
        (count === 1
          ? 'Yes records a commit on this branch straight away.\n'
          : `Yes records ${count} commits on this branch straight away, one for each.\n`) +
        'No leaves the changes staged, so they can be edited, split, or folded into ' +
        'something else before anything is recorded.',
      asksText: false,
      placeholder: '',
      initial: '',
      choices: [
        { id: 'yes', label: 'Yes', primary: true },
        { id: 'no', label: 'No' },
      ],
    });
    return choice === null ? null : choice === 'yes';
  }

  /**
   * The verdicts a commit can be given, which is also how a bisect is started: marking the
   * first commit bad or good begins one.
   */
  function bisectFor(oid: string): MenuItem[] {
    const mark = (verdict: Verdict) => () => void act({ kind: 'bisectMark', verdict, rev: oid });
    if (!bisect.active) {
      return [
        { kind: 'item', label: 'Bisect: this commit is bad', hint: 'find what broke it', run: mark('bad') },
        { kind: 'item', label: 'Bisect: this commit is good', run: mark('good') },
      ];
    }
    const given = bisect.marks.get(oid);
    return [
      { kind: 'item', label: `Mark ${bisect.word('bad')}`, hint: 'bisect', disabled: given === 'bad', run: mark('bad') },
      { kind: 'item', label: `Mark ${bisect.word('good')}`, hint: 'bisect', disabled: given === 'good', run: mark('good') },
      { kind: 'item', label: 'Skip in the bisect', disabled: given === 'skip', run: mark('skip') },
      { kind: 'item', label: 'End bisect', run: () => void act({ kind: 'bisectReset' }) },
    ];
  }

  /** Selects a commit by its object id, wherever it is in the list. */
  async function showCommit(oid: string) {
    if (!info) return;
    const row = await graphRowOf(info.path, oid).catch(() => null);
    if (row !== null) await revealAt(row, oid);
  }

  /**
   * Saves a file as one side of a change has it, wherever the dialog says.
   *
   * Through the engine, which writes the bytes straight from git: a file at a commit is not on
   * disk anywhere to copy, and it may be anything, image or archive.
   */
  async function saveFileAs(side: BlobSide, file: string) {
    if (!info) return;
    const path = info.path;
    const to = await chooseSavePath(file.slice(file.lastIndexOf('/') + 1)).catch(() => null);
    if (to === null) return;
    try {
      await saveBlob(path, side, file, to);
      toasts.push('info', 'Saved', to);
    } catch (e) {
      toasts.push('error', 'Could not save the file', messageOf(e));
    }
  }

  /**
   * Opens the code search on a revision: HEAD from the keyboard and the palette, any commit
   * from its menu. A diff that was open goes, since the search takes the same pane.
   */
  function searchCode(rev: string, label: string) {
    if (!info) return;
    diff.close();
    grep.open({ repo: info.path, rev, label });
  }

  /**
   * Goes to a commit a blame names, closing the diff to show the graph it is in.
   *
   * A branch hidden or soloed away can leave it outside the walk, with no row to go to.
   * Widening undoes what somebody chose to hide, so it is asked rather than done.
   */
  async function showBlamed(oid: string) {
    if (!info) return;
    const path = info.path;
    diff.close();
    let row = await graphRowOf(path, oid).catch(() => null);
    if (!inFront(path)) return;
    if (row === null && (scope.solo !== null || scope.hidden.length > 0)) {
      const { choice } = await ask({
        title: 'That commit is outside what the graph shows',
        detail:
          'It is only on branches that are hidden, or not on the one shown on its own. Showing ' +
          'every branch puts it back in the graph.',
        asksText: false,
        placeholder: '',
        initial: '',
        choices: [{ id: 'everything', label: 'Show every branch', primary: true }],
      });
      if (choice !== 'everything') return;
      await showEverything();
      row = await graphRowOf(path, oid).catch(() => null);
      if (!inFront(path)) return;
    }
    if (row !== null) await revealAt(row, oid);
    else toasts.push('info', 'That commit is not in the graph', 'It is not reachable from any branch or tag shown.');
  }

  /**
   * What right-clicking a commit offers.
   *
   * Grouped as the reference groups them: where to go, what to bring in, what to make here,
   * how to rewrite the history, what to copy, and what to tag. The history edits are refused
   * by the engine for a commit that is not on this branch or for a range holding a merge, so
   * nothing here has to guess at whether they are safe.
   */
  async function commitMenu(event: MouseEvent, row: number, oid: string) {
    event.preventDefault();
    // Right-clicking one of several picked commits is about all of them, and must not undo the
    // picking by selecting that one alone.
    const picks = selection.picked;
    if (picks.length > 1 && picks.some((p) => p.row === row)) {
      manyMenu(event, picks);
      return;
    }
    pick(row);
    // A stash sits on a row of its own but is not a commit on this branch, so most of what
    // follows is a rewrite the engine would refuse — and "Drop commit" beside "Move commit up"
    // reads as an offer to throw the stash away with a wholly different meaning. It gets the
    // menu its row in the panel gets, which is the one that fits it.
    const stash = stashes.list.find((s) => s.oid === oid);
    if (stash !== undefined) {
      stashMenu(event, stash);
      return;
    }
    const short = oid.slice(0, 8);
    const branch = headName ?? 'HEAD';
    const summary = visibleMeta.get(row)?.summary ?? '';
    const at = { x: event.clientX, y: event.clientY };
    const repo = info?.path;
    const where = await standingOf(oid);
    // Its items act on the tab in front, and one chosen during the wait is not this commit's.
    if (!inFront(repo)) return;
    // A rewrite replays the branch from this commit up, so it has to be on the branch. The
    // engine refuses one that is not, but only after a new message has been typed for it.
    const offBranch = where === 'same' || where === 'behind' ? null : `not on ${branch}`;

    menu = {
      x: at.x,
      y: at.y,
      items: [
        // The refs on this row first, each checked out by its own name. Checking the commit out
        // is a different act with a different result — a detached HEAD — and offering only that
        // meant every checkout from the graph detached, whatever branch was sitting on the row.
        ...checkoutsFor(row),
        {
          kind: 'item',
          label: 'Checkout this commit',
          hint: `${short}, detached`,
          worktree: true,
          run: () => void act({ kind: 'checkout', rev: oid }),
        },
        { kind: 'item', label: 'Create worktree from this commit', run: () => void worktreeAt(oid) },
        { kind: 'separator' },
        ...combineFor(row, oid, where),
        { kind: 'item', label: 'Create branch here', run: () => void branchAt(oid) },
        {
          kind: 'item',
          label: 'Cherry pick commit…',
          worktree: true,
          run: () => void cherryPick(oid),
        },
        resetItem(branch, resetModes(oid, branch), actions.busy),
        {
          kind: 'item',
          label: 'Revert commit',
          worktree: true,
          run: () => void revertCommit(oid),
        },
        { kind: 'separator' },
        {
          kind: 'item',
          label: 'Interactive rebase from this commit',
          hint: offBranch ?? `${short} and newer`,
          disabled: offBranch !== null,
          worktree: true,
          run: () => info && void rebase.load(info.path, `${oid}~1`),
        },
        {
          kind: 'item',
          label: 'Edit commit message',
          hint: offBranch ?? undefined,
          disabled: offBranch !== null,
          worktree: true,
          run: () => void reword(oid, summary),
        },
        {
          kind: 'item',
          label: 'Move the commits above this onto…',
          hint: offBranch ?? (where === 'same' ? 'none are above it' : 'it stays'),
          disabled: where !== 'behind' || actions.busy,
          worktree: true,
          run: () => void moveAbove(oid, short),
        },
        {
          kind: 'item',
          label: 'Fix up with the staged changes',
          hint: offBranch ?? (worktree.staged.length === 0
            ? 'nothing is staged'
            : `${worktree.staged.length} staged ${worktree.staged.length === 1 ? 'file' : 'files'}`),
          disabled: offBranch !== null || worktree.staged.length === 0 || actions.busy,
          worktree: true,
          run: () => void fixupInto(oid, summary),
        },
        ...actionItems('commit', { commit: oid, branch: headName }),
        {
          kind: 'item',
          label: 'Note on this commit…',
          hint: 'kept beside it, not in it',
          run: () => void editNote(oid),
        },
        {
          kind: 'item',
          label: 'Drop commit',
          hint: offBranch ?? undefined,
          danger: true,
          disabled: offBranch !== null,
          worktree: true,
          run: () => void confirmDrop(oid, summary),
        },
        {
          kind: 'item',
          label: 'Move commit up',
          hint: offBranch ?? (where === 'same' ? 'it is the newest' : undefined),
          disabled: offBranch !== null || where === 'same',
          worktree: true,
          run: () => void act({ kind: 'rewrite', rev: oid, how: 'moveNewer', message: null }),
        },
        {
          kind: 'item',
          label: 'Move commit down',
          hint: offBranch ?? undefined,
          disabled: offBranch !== null,
          worktree: true,
          run: () => void act({ kind: 'rewrite', rev: oid, how: 'moveOlder', message: null }),
        },
        { kind: 'separator' },
        ...bisectFor(oid),
        { kind: 'separator' },
        {
          kind: 'item',
          label: 'Compare with working tree',
          run: () => info && void selection.compareWithWorktree(info.path, { oid, name: short }),
        },
        { kind: 'item', label: 'Search code at this commit…', run: () => searchCode(oid, short) },
        { kind: 'item', label: 'Copy commit sha', hint: short, run: () => void copySha(oid) },
        { kind: 'item', label: 'Copy link to this commit', run: () => void copyLink(oid) },
        ...(hosting.view?.host
          ? [{
              kind: 'item' as const,
              label: `Open on ${forgeOf(hosting.view.host.kind).label}`,
              run: () => void openOnHost(oid),
            }]
          : []),
        { kind: 'item', label: 'Create patch from commit', run: () => void patchOf(oid) },
        {
          kind: 'item',
          label: 'Apply a patch file…',
          hint: 'onto this branch',
          disabled: actions.busy,
          worktree: true,
          run: () => void applyPatch(),
        },
        { kind: 'separator' },
        { kind: 'item', label: 'Create tag here', run: () => void tagAt(oid, false) },
        { kind: 'item', label: 'Create annotated tag here', run: () => void tagAt(oid, true) },
      ],
    };
  }

  /**
   * What git said about the last refused name, for the dialog that asks again. Not the report,
   * which the reload after the failure has cleared by now.
   */
  function refusal(): string | null {
    return failure;
  }

  /**
   * Whether a name dialog is finished with, given how the work it asked for went.
   *
   * Only a name git refused is worth asking about again. Creating a branch here also switches
   * to it, so it can fail over a file in the way — and the dialog reopening on that said the
   * name was wrong and left no name that would work.
   */
  function settled(ok: boolean): boolean {
    return ok || !nameWasRefused(failure);
  }

  async function branchAt(oid: string) {
    await askUntilAccepted(
      '',
      (initial, refused) =>
        askText(
          'Create branch here',
          withRefusal(`At ${oid.slice(0, 8)}.`, refused),
          initial,
          1,
          'feature/…',
        ),
      // A bare repository keeps branches and checks nothing out.
      async (name) =>
        settled(await act({ kind: 'branchCreate', name, at: oid, checkout: info?.isBare !== true })),
      refusal,
    );
  }

  /**
   * Keeps a lost commit by naming it, without switching to it.
   *
   * Not `branchAt`, which checks the new branch out: work being recovered is often found with
   * other work still uncommitted, and a checkout that failed over that took the branch with it,
   * so the commit stayed lost.
   */
  async function keepAt(oid: string) {
    await askUntilAccepted(
      '',
      (initial, refused) =>
        askText(
          'Keep this commit on a branch',
          withRefusal(`At ${oid.slice(0, 8)}. You stay where you are.`, refused),
          initial,
          1,
          'feature/…',
        ),
      async (name) => settled(await act({ kind: 'branchCreate', name, at: oid, checkout: false })),
      refusal,
    );
  }

  async function tagAt(oid: string, annotated: boolean) {
    await askUntilAccepted(
      '',
      (initial, refused) =>
        askText(
          annotated ? 'Create annotated tag here' : 'Create tag here',
          withRefusal(`At ${oid.slice(0, 8)}.`, refused),
          initial,
          1,
          'v1.2.0',
        ),
      async (name) => {
        let message: string | null = null;
        if (annotated) {
          message = await askText('Tag message', `For ${name}.`, '');
          // Cancelled at the message rather than refused at the name: there is nothing to
          // correct, so the name is not asked for again.
          if (message === null) return true;
        }
        return settled(await act({ kind: 'tagCreate', name, at: oid, message }));
      },
      refusal,
    );
  }

  async function worktreeAt(oid: string) {
    // A folder beside the repository that does not exist yet, which git makes. It used to be a
    // folder picker opened at the repository's parent, which offered that parent as the
    // answer and git refused it for not being empty: every folder a picker can choose exists.
    const parent = beside(info?.path);
    const suggested = parent && info ? `${parent}/${baseName(info.path)}-${oid.slice(0, 8)}` : '';
    const placed = await ask({
      title: 'Where should the new working tree go?',
      detail: 'A new folder, which git makes. It may not be inside this repository.',
      asksText: true,
      placeholder: '',
      initial: suggested,
      choices: [{ id: 'next', label: 'Next', primary: true }],
    });
    if (placed.choice === null || placed.text.trim() === '') return;
    const where = placed.text.trim();
    const named = await ask({
      title: 'Branch for the new working tree',
      detail:
        'Leave it empty to check the commit out detached. Two working trees may not share a branch.',
      asksText: true,
      optional: true,
      placeholder: 'no branch: detached',
      initial: '',
      choices: [{ id: 'create', label: 'Create working tree', primary: true }],
    });
    if (named.choice === null) return;
    const branch = named.text;
    await act({
      kind: 'worktreeAdd',
      path: where,
      rev: oid,
      branch: branch.trim() === '' ? null : branch.trim(),
    });
  }

  /**
   * Applies patch files somebody sent.
   *
   * The choice is the same one cherry picking asks, and for the same reason: a patch is either
   * a commit you want on this branch now, or a change you want to look at before anything is
   * recorded. The file dialog takes several, because a series is several files.
   */
  async function applyPatch() {
    if (!info) return;
    const at = info.path;
    const visit = visitOf(at);
    const files = await pickPatchFiles('Which patch files should be applied?', at);
    // Picked for the repository the picker was opened over, not whichever is in front now.
    if (files.length === 0 || !inFront(at, visit)) return;
    const { choice } = await ask({
      title: files.length === 1 ? 'Commit the patch?' : `Commit the ${files.length} patches?`,
      detail:
        'Yes records a commit for each patch, keeping the author and message it carries.\n' +
        'No leaves the changes in the working copy, so they can be read and edited before ' +
        'anything is recorded.',
      asksText: false,
      placeholder: '',
      initial: '',
      choices: [
        { id: 'yes', label: 'Yes', primary: true },
        { id: 'no', label: 'No' },
      ],
    });
    if (choice === null) return;
    await act({ kind: 'applyPatch', files, commit: choice === 'yes' }, at);
  }

  /** Past this many, exporting a range is worth confirming rather than just doing. */
  const MANY_PATCHES = 50;

  /** How much more history one press fetches into a shallow clone. */
  const DEEPEN_BY = 100;

  /**
   * What the P button does, which depends on what is selected.
   *
   * Two commits picked is a request to export what lies between them; anything else is a
   * request to take a patch in. One button because they are the two halves of the same
   * exchange, and the selection says plainly which half is meant.
   */
  async function patchButton() {
    if (!info) return;
    const pair = selection.pair;
    if (pair === null) {
      await applyPatch();
      return;
    }
    // How many, before a directory is chosen. Two commits picked far apart is a file per
    // commit between them, and on a repository the size of the kernel that is very nearly a
    // million and a half files written into whichever folder was clicked.
    const at = info.path;
    const visit = visitOf(at);
    const count = await patchRangeSize(at, pair.from.oid, pair.to.oid).catch(() => -1);
    if (!inFront(at, visit)) return;
    if (count === 0) {
      toasts.push('warn', 'Nothing to write', 'There are no commits between those two.');
      return;
    }
    if (count > MANY_PATCHES) {
      const { choice } = await ask({
        title: `Write about ${count.toLocaleString()} patch files?`,
        detail:
          'About, because a merge has no single patch and is skipped: that is the number of ' +
          'commits between the two you picked, and the number of files will be that or fewer. ' +
          'Picking two commits far apart on a large repository can be a great many of them.',
        asksText: false,
        placeholder: '',
        initial: '',
        // One choice: the dialog carries its own Cancel, and offering a second one beside it
        // put two buttons saying Cancel next to each other.
        choices: [{ id: 'yes', label: 'Write them' }],
      });
      if (choice !== 'yes') return;
    }

    const where = await pickDirectory('Where should the patches be written?', at);
    if (where === null || !inFront(at, visit)) return;
    await act({ kind: 'patch', rev: pair.to.oid, from: pair.from.oid, directory: where }, at);
  }

  async function patchOf(oid: string) {
    const at = info?.path;
    const visit = visitOf(at);
    const where = await pickDirectory('Where should the patch be written?', at);
    if (where === null || at === undefined || !inFront(at, visit)) return;
    await act({ kind: 'patch', rev: oid, from: null, directory: where }, at);
  }

  /**
   * Rewrites one commit's message.
   *
   * Seeded with the whole message, not the summary the row shows. The field used to be one
   * line holding the summary and whatever came back replaced the entire message, so rewording
   * any commit with a body — which on a kernel means every commit, with its explanation and
   * its Signed-off-by lines — silently threw the body away.
   */
  async function reword(oid: string, summary: string) {
    if (!info) return;
    const at = info.path;
    const visit = visitOf(at);
    const whole = await commitDetail(at, oid)
      .then((d) => (d.commit.body === '' ? d.commit.summary : `${d.commit.summary}\n\n${d.commit.body}`))
      .catch(() => summary);
    if (!inFront(at, visit)) return;
    const message = await askText(
      'Edit commit message',
      'Everything above this commit is replayed, so their object ids change.',
      whole,
      10,
    );
    if (message === null || message.trim() === '') return;
    await act({ kind: 'rewrite', rev: oid, how: 'reword', message: message.trim() }, at);
  }

  /**
   * A branch to work on an issue in, named for it: its number and the first words of its
   * title, read from the host, which the name can still be changed from.
   */
  async function branchFromIssue() {
    const typed = await askText('Create a branch from an issue', 'The issue\'s number.', '');
    const number = Number((typed ?? '').replace(/^\D+/u, ''));
    if (!Number.isInteger(number) || number <= 0) return;
    const at = info?.path;
    const visit = visitOf(at);
    const found = await hosting.issue(number);
    // The issue is on the host of the repository that was in front when it was asked for.
    if (at === undefined || !inFront(at, visit)) return;
    if (found === null) {
      toasts.push('error', `Could not read issue ${number}`, 'It may not exist, or the token cannot see it.');
      return;
    }
    // Asked once the host has answered, which takes a moment of its own.
    const { choice, text: name } = await ask({
      title: `Branch for: ${found.issue.title}`,
      detail: 'Created at HEAD and checked out.',
      asksText: true,
      placeholder: '',
      initial: found.branch,
      choices: [{ id: 'ok', label: 'OK', primary: true }],
      arrived: true,
    });
    if (choice === null || name.trim() === '') return;
    await act({ kind: 'branchCreate', name: name.trim(), at: null, checkout: true }, at);
  }

  /**
   * Puts a drafted message in the commit box, for the user to read and change before anything
   * is committed. A message already being written is not replaced without asking.
   */
  async function draftMessage() {
    if (!info) return;
    const path = info.path;
    if (commitDraft.summary.trim() !== '' || commitDraft.description.trim() !== '') {
      const replace = await confirmThat(
        'Replace the message being written?',
        'The draft takes the place of what is in the summary and description now.',
      );
      if (!replace) return;
    }
    const made = await assist.draft(path);
    if (made === null) {
      toasts.push('error', 'No draft', assist.error ?? '');
      return;
    }
    if (info?.path !== path) return;
    commitDraft.summary = made.summary;
    commitDraft.description = made.body;
  }

  /**
   * Asks what an unrecognised server runs and remembers the answer, then offers to sign in.
   *
   * A self-hosted Gitea or Forgejo can be called anything, and nothing in its name says what
   * it is; GitHub Enterprise and GitLab can be installed under any name too.
   */
  async function placeHost() {
    const server = hosting.view?.unplaced;
    if (!server) return;
    const at = info?.path;
    const visit = visitOf(at);
    const { choice } = await ask({
      title: `What runs ${server}?`,
      detail:
        'Coral can list its pull requests and their checks once it knows. The answer is kept for this server, and a remote on any other is still told apart by its name.',
      asksText: false,
      placeholder: '',
      initial: '',
      choices: [
        { id: 'gitea', label: 'Gitea or Forgejo', primary: true },
        { id: 'gitlab', label: 'GitLab' },
        { id: 'github', label: 'GitHub Enterprise' },
      ],
    });
    if (choice !== 'gitea' && choice !== 'gitlab' && choice !== 'github') return;
    if (!inFront(at, visit)) return;
    const before = openDialogs();
    await hosting.declare(choice, () => inFront(at, visit));
    // The sign-in is for this repository's server, in its own tab: over another, the token
    // given went to that tab's host to be checked.
    if (!inFront(at, visit)) return;
    if (hosting.error !== null) {
      toasts.push('error', `Could not remember what ${server} is`, hosting.error);
      return;
    }
    // Not under a dialog that opened while the answer was kept, a question or a sheet: opened
    // now, this one sat beneath it holding its keys. The status bar still offers it.
    if (question !== null || openedSince(before)) return;
    if (hosting.view?.host && hosting.view.token === 'none') openHostAccount();
  }

  /**
   * Replays the current branch's commits above `oid` onto another base, leaving `oid` and what
   * is below it behind: a branch cut from a feature branch, moved to main without the feature.
   */
  async function moveAbove(oid: string, short: string) {
    const branch = headName ?? 'HEAD';
    const onto = await askText(
      `Move ${branch}'s commits above ${short} onto…`,
      `A branch, tag or commit. ${short} and everything below it stay where they are; the commits above it are replayed on top of what you name, so their object ids change.`,
      '',
    );
    if (onto === null || onto.trim() === '') return;
    await act({ kind: 'rebase', onto: onto.trim(), from: oid });
  }

  /**
   * Commits what is staged as a fixup of an older commit, then offers to fold it in.
   *
   * The two halves stay separate because they are: a fixup is an ordinary commit that can be
   * pushed for review as it is, and folding it in rewrites everything above its target.
   */
  async function fixupInto(oid: string, summary: string) {
    if (!info) return;
    const path = info.path;
    const visit = visitOf(path);
    const refused = await worktree.fixup(oid);
    // Refused once another tab is in front, where the panel's error is not shown: said here,
    // in the name of the repository it was for.
    if (refused !== null) {
      toasts.push('error', 'The fixup was not made', refused, path);
      return;
    }
    if (!inFront(path, visit)) return;
    // Asked once the commit is made, past any hook it ran.
    const { choice } = await ask({
      arrived: true,
      title: 'Fixup recorded',
      detail: `fixup! ${summary}\n\nFold it into that commit now? Everything above the commit is replayed, so their object ids change.`,
      asksText: false,
      placeholder: '',
      initial: '',
      choices: [{ id: 'fold', label: 'Fold it in now', primary: true }],
    });
    if (choice === 'fold' && info?.path === path) await rebase.load(path, `${oid}~1`);
  }

  async function confirmDrop(oid: string, summary: string) {
    const { choice } = await ask({
      title: 'Drop this commit?',
      detail: `${summary}\n\nIt is removed and everything above it is replayed, so their object ids change.`,
      asksText: false,
      placeholder: '',
      initial: '',
      choices: [{ id: 'drop', label: 'Drop the commit', danger: true }],
    });
    if (choice === null) return;
    await act({ kind: 'rewrite', rev: oid, how: 'drop', message: null });
  }

  /** What each reset actually runs, for whichever menu offers the line. */
  function resetModes(oid: string, branch: string): ResetModes {
    return {
      soft: () => void act({ kind: 'reset', rev: oid, mode: 'soft' }),
      mixed: () => void act({ kind: 'reset', rev: oid, mode: 'mixed' }),
      hard: () => void confirmHardReset(oid, branch),
    };
  }

  async function confirmHardReset(oid: string, branch: string) {
    const { choice } = await ask({
      title: `Reset ${branch} hard?`,
      detail:
        'Uncommitted changes in the working copy are discarded and cannot be recovered. The ' +
        'commits themselves stay in the reflog.',
      asksText: false,
      placeholder: '',
      initial: '',
      // Not the Enter key's. The panel's own note puts it plainly: a dialog that reads "cannot
      // be recovered" must not be one Enter answers, because Enter is what people press to make
      // a dialog go away. This is the one button in the window that throws away work nothing
      // can bring back.
      choices: [{ id: 'reset', label: 'Discard and reset', danger: true }],
    });
    if (choice === null) return;
    await act({ kind: 'reset', rev: oid, mode: 'hard' });
  }

  async function copyName(name: string) {
    if (await copyText(name)) toasts.push('ok', 'Copied', name);
    else toasts.push('error', 'Could not reach the clipboard');
  }

  async function copySha(oid: string) {
    if (await copyText(oid)) toasts.push('ok', 'Copied', oid);
    else toasts.push('error', 'Could not reach the clipboard');
  }

  /** The commit's page on the repository's host, in the browser. */
  async function openOnHost(oid: string) {
    if (!info) return;
    const url = await commitUrl(info.path, oid, null).catch(() => null);
    if (url === null) {
      toasts.push('info', 'No web address for this commit', 'The remote is not a host Coral knows.');
      return;
    }
    await openInBrowser(url).catch((e: unknown) =>
      toasts.push('error', 'Could not open the browser', messageOf(e)),
    );
  }

  async function copyLink(oid: string) {
    if (!info) return;
    const url = await commitUrl(info.path, oid, null).catch(() => null);
    if (url === null) {
      toasts.push('info', 'No web address for this commit', 'The remote is not a host Coral knows.');
      return;
    }
    if (await copyText(url)) toasts.push('ok', 'Copied', url);
    else toasts.push('error', 'Could not reach the clipboard');
  }

  /**
   * The refs a row had no room for.
   *
   * The overflow chip has to lead somewhere: a row can carry a dozen tags, and a count that
   * cannot be opened only says how many are being hidden from you.
   */
  function refsMenu(event: MouseEvent, hidden: PlacedRef[]) {
    event.stopPropagation();
    const box = (event.currentTarget as HTMLElement).getBoundingClientRect();
    menu = {
      x: box.left,
      y: box.bottom + 2,
      items: hidden.map((r) => ({
        kind: 'submenu' as const,
        label: r.short,
        items: [
          {
            kind: 'item' as const,
            label: 'Go to it',
            disabled: r.row === null,
            run: () => r.row !== null && void reveal(r.row),
          },
          {
            kind: 'item' as const,
            label: checkoutOf(r)[0],
            run: () => void goTo(r),
          },
        ],
      })),
    };
  }

  /**
   * Throws away working-tree changes, once the user has agreed to exactly what goes.
   *
   * The dialog splits the files rather than the engine, because the two halves are not the
   * same promise. A tracked file goes back to what HEAD holds and its content is still in the
   * object database; a file git has never seen is deleted from disk and exists nowhere else.
   * So the count of each is named, deleting the new ones is a separate button, and neither is
   * what the Enter key does.
   */
  async function discardChanges(entries: StatusEntry[]) {
    if (!info || entries.length === 0) return;
    const untracked = entries.filter((e) => e.worktree === 'untracked').map((e) => e.path);
    const tracked = entries.filter((e) => e.worktree !== 'untracked').map((e) => e.path);

    const staged = tracked.filter((path) => worktree.staged.some((e) => e.path === path)).length;
    const unborn = info.head.kind === 'unborn';
    const words = discardWords(tracked.length, untracked, headName, staged, unborn);
    const { choice } = await ask({
      title: 'Discard changes?',
      detail: words.detail,
      asksText: false,
      placeholder: '',
      initial: '',
      choices: words.choices,
    });
    if (choice === null) return;

    await worktree.discard(tracked, choice === 'all' ? untracked : []);
    if (!worktree.error) toasts.push('ok', 'Changes discarded.');
  }

  /**
   * What can be done with one stash.
   *
   * Three separate things, and only applying is reversible: popping removes the entry once it
   * has landed, and dropping removes it without landing it at all. So dropping asks first and
   * says what it is about to lose, and neither destructive one is the primary.
   */
  function stashMenu(event: MouseEvent, stash: PlacedStash) {
    event.preventDefault();
    menu = {
      x: event.clientX,
      y: event.clientY,
      items: [
        {
          kind: 'item',
          label: 'Apply it, and keep it',
          hint: 'the stash stays on the stack',
          disabled: worktree.busy || actions.busy,
          run: () => void act({ kind: 'stashApply', index: stash.index, pop: false }),
        },
        {
          kind: 'item',
          label: 'Pop it',
          hint: 'apply it and take it off the stack',
          disabled: worktree.busy || actions.busy,
          run: () => void act({ kind: 'stashApply', index: stash.index, pop: true }),
        },
        {
          kind: 'item',
          label: 'Make a branch from it…',
          hint: 'where it was taken',
          disabled: worktree.busy || actions.busy,
          worktree: true,
          run: () => void branchFromStash(stash),
        },
        { kind: 'separator' },
        {
          kind: 'item',
          label: 'Drop it…',
          hint: 'throw it away without applying it',
          disabled: worktree.busy || actions.busy,
          run: () => void dropStash(stash),
        },
      ],
    };
  }

  /**
   * A branch where the stash was taken, with the stash applied on it.
   *
   * The way back for a stash that no longer applies where you are: on the commit it was made
   * from, it applies as it was made. git drops it once it has.
   */
  async function branchFromStash(stash: PlacedStash) {
    // git makes the branch and checks it out before applying the stash, and an apply refused
    // over changes of the user's own leaves them on a new branch with nothing applied. Said
    // before anything is done instead.
    const mine = worktree.staged.length > 0 || worktree.unstaged.some((e) => e.worktree !== 'untracked');
    if (mine) {
      await ask({
        title: 'Your changes are in the way',
        detail:
          'Making a branch from a stash checks out the commit it was taken from and applies the ' +
          'stash there, which needs a working copy with no changes of its own. Commit or stash ' +
          'yours first, then make the branch.',
        asksText: false,
        placeholder: '',
        initial: '',
        choices: [{ id: 'ok', label: 'OK', primary: true }],
      });
      return;
    }
    await askUntilAccepted(
      '',
      (initial, refused) =>
        askText(
          'Make a branch from this stash',
          withRefusal(
            `${stash.message}\n\nThe branch starts where the stash was taken, is checked out, and ` +
              'has the stash applied on it. The stash is dropped once it applies.',
            refused,
          ),
          initial,
        ),
      async (name) => settled(await act({ kind: 'stashBranch', name, index: stash.index })),
      refusal,
    );
  }

  /**
   * Writes one file into the working copy as a commit or a stash has it, staging nothing.
   *
   * Like discarding, it replaces what is on disk and leaves nothing to undo it with, so when
   * the file holds changes of the user's own it says so and asks first.
   */
  async function takeFile(from: TakeFrom, file: string, what: string) {
    if (!info) return;
    const changed = [...worktree.staged, ...worktree.unstaged].some((e) => e.path === file);
    if (changed) {
      const { choice } = await ask({
        title: `Replace your changes to ${file}?`,
        detail:
          `${what} goes into the working copy in place of what is there now. Your changes to ` +
          'it are not kept anywhere, and this cannot be undone.',
        asksText: false,
        placeholder: '',
        initial: '',
        choices: [{ id: 'replace', label: 'Replace them', danger: true }],
      });
      if (choice === null) return;
    }
    await worktree.take(from, [file]);
    if (worktree.error) toasts.push('error', `Could not take ${file}`, worktree.error);
    else toasts.push('ok', `Took ${file}`, `${what}, as a change to stage or not.`);
  }

  /** What one file in a commit or a stash can be taken back as, for its menu. */
  function takeItems(file: string): MenuItem[] {
    const detail = selection.detail;
    if (detail === null) return [];
    const rev = detail.commit.oid;
    const stash = stashes.list.find((s) => s.oid === rev);
    if (stash !== undefined) {
      return [
        {
          kind: 'item',
          label: 'Take this file from the stash',
          hint: 'into the working copy',
          disabled: worktree.busy,
          run: () => void takeFile({ kind: 'stash', index: stash.index }, file, `${file} from ${stash.name}`),
        },
      ];
    }
    const change = detail.files.find((f) => f.path === file)?.change;
    const short = rev.slice(0, 8);
    const items: MenuItem[] = [];
    if (change !== 'deleted') {
      items.push({
        kind: 'item',
        label: 'Take this version',
        hint: `as of ${short}`,
        disabled: worktree.busy,
        run: () => void takeFile({ kind: 'commit', rev }, file, `${file} as of ${short}`),
      });
    }
    if (change !== 'added' && detail.commit.parents.length > 0) {
      items.push({
        kind: 'item',
        label: 'Take the version before this commit',
        hint: `as of ${short}^`,
        disabled: worktree.busy,
        run: () =>
          void takeFile({ kind: 'commit', rev: `${rev}^` }, file, `${file} as it was before ${short}`),
      });
    }
    return items;
  }

  async function dropStash(stash: PlacedStash) {
    const { choice } = await ask({
      title: `Drop ${stash.name}?`,
      detail:
        // Not "these changes are nowhere else": a stash that stopped on conflicts when it was
        // popped is kept, and its changes are by then in the working copy too.
        `${stash.message}\n\nWhatever in it has not been applied or committed somewhere else ` +
        'goes with it. This cannot be undone.',
      asksText: false,
      placeholder: '',
      initial: '',
      // Nothing is primary, so Enter does not drop it.
      choices: [{ id: 'drop', label: `Drop ${stash.name}`, danger: true }],
    });
    if (choice !== 'drop') return;
    await act({ kind: 'stashDrop', index: stash.index });
  }

  /**
   * Stores a token and closes on success.
   *
   * Left open on a refusal, which is the only place the user can read it: the host does not
   * check a token when it is stored, so an expired one is not refused until the first request.
   */
  async function signInToHost(token: string) {
    // Shown only where it was asked: under another profile on the same repository, that
    // profile was shown signed in with a token of its own, and its Sign out dropped it. And
    // only that sheet closes: closed in another tab, its half-typed token went with it.
    const at = info?.path;
    const visit = visitOf(at);
    const asked = () => inFront(at, visit);
    const sheet = hostAccountSheet;
    await hosting.signIn(token, asked);
    // Only the sheet it was typed in: closed and opened again meanwhile, the new one went with
    // what was being typed in it.
    if (asked() && hosting.error === null && sheet === hostAccountSheet) showHostAccount = false;
  }

  async function signOutOfHost() {
    const at = info?.path;
    const visit = visitOf(at);
    await hosting.signOut(() => inFront(at, visit));
  }

  function openRecover() {
    if (!info) return;
    showRecover = true;
    void reflog.load(info.path);
  }

  /** Closes the sheet first, so the branch prompt and what it does are seen over the graph. */
  function recoverBy(run: () => Promise<unknown>) {
    showRecover = false;
    void run();
  }

  function openActivity() {
    if (info) activity.repo(info.path);
    showActivity = true;
    void activity.load();
  }

  /**
   * Whether a sheet is on top, the only dialog the palette opens over. Preferences, the code
   * search and the other views opened from it are drawn beneath one, and took the keys there
   * out of sight.
   */
  function underSheet(): boolean {
    return topModal()?.dataset.layer === 'sheet';
  }

  /**
   * Whether any dialog is on top, where Ctrl+comma opens nothing. The gear, the profile chip
   * and the status bar are still in reach under Recover, the activity logs, the remotes and
   * the request form, and Preferences or the logs opened from them came up beneath it with
   * the keys, so Escape closed what nobody could see.
   */
  function underDialog(): boolean {
    return topModal() !== undefined;
  }

  /** Opens the settings page, on a named pane when something asked for one. */
  function openPreferences(pane: string | null = null) {
    showPrefs = true;
    prefsPane = pane;
    void experimental.load();
  }


  /** Points Coral at a git of the user's choosing, from the Experimental page. */
  async function chooseGitProgram() {
    const path = await pickGitProgram();
    if (path === null) return;
    await experimental.chooseGit({ kind: 'custom', path });
  }

  /** What the current branch tracks, or null while it tracks nothing. */
  const upstreamOfHead = $derived(
    refs.groups.local.find((r) => r.short === headName)?.upstream ?? null,
  );

  /** What a push can send beyond the current branch. Tags are the whole of it. */
  function pushMenu(event: MouseEvent) {
    const box = (event.currentTarget as HTMLElement).getBoundingClientRect();
    const busy = actions.busy || worktree.busy;
    const tags = refs.groups.tags;
    menu = {
      x: box.left,
      y: box.bottom + 2,
      items: [
        {
          kind: 'item',
          label: 'Push this branch',
          // Only where it would: on a branch that already tracks one, the push sets nothing,
          // and naming what it will send to is more use than describing an absent side effect.
          hint: upstreamOfHead === null ? 'sets the upstream' : `to ${upstreamOfHead}`,
          disabled: busy,
          run: () =>
            void act({
              kind: 'push',
              remote: null,
              setUpstream: true,
              refspec: null,
              tags: false,
              forceWithLease: false,
              delete: false,
            }),
        },
        {
          kind: 'item',
          label: 'Force push this branch',
          hint: 'with lease',
          danger: true,
          disabled: busy,
          run: () => void confirmForcePush(),
        },
        {
          kind: 'item',
          label: 'Push this branch and every tag',
          hint: tags.length === 0 ? 'no tags here' : `${tags.length} tag${tags.length === 1 ? '' : 's'}`,
          disabled: busy || tags.length === 0,
          run: () =>
            void act({
              kind: 'push',
              remote: null,
              setUpstream: true,
              refspec: null,
              tags: true,
              forceWithLease: false,
              delete: false,
            }),
        },
      ],
    };
  }

  /**
   * Forcing on purpose, rather than after git has already said no.
   *
   * Asked for every time. `--force-with-lease` refuses when the remote has moved since Coral
   * last fetched, which is the case that would destroy somebody else's work — but it does not
   * refuse when the commits being replaced are only the user's own, and that is worth a
   * sentence before it happens rather than a toast afterwards.
   */
  async function confirmForcePush() {
    const at = info?.path;
    const visit = visitOf(at);
    if (at === undefined) return;
    let plan: ForcePlan | null;
    try {
      plan = await forcePlan(at, null, null);
    } catch (e) {
      if (inFront(at, visit)) toasts.push('error', 'Could not read what a force would replace', messageOf(e), at);
      return;
    }
    if (!inFront(at, visit)) return;
    if (plan === null) {
      toasts.push(
        'warn',
        'Nothing to force push',
        'Force push needs a branch checked out whose push goes to a branch of the same name, ' +
          'fetched from that remote at least once.',
        at,
      );
      return;
    }
    const { title, detail } = forceQuestion(plan);
    const { choice } = await ask({
      title,
      detail,
      asksText: false,
      placeholder: '',
      initial: '',
      choices: [{ id: 'force', label: 'Force push', danger: true }],
    });
    if (choice !== 'force') return;
    await act({ kind: 'forcePush', lease: plan.lease }, at);
  }

  /** How a pull should integrate, offered at the caret beside the Pull button. */
  function pullMenu(event: MouseEvent) {
    const box = (event.currentTarget as HTMLElement).getBoundingClientRect();
    menu = {
      x: box.left,
      y: box.bottom + 2,
      items: [
        {
          kind: 'item',
          label: 'Pull, fast-forward only',
          hint: 'never a merge commit',
          run: () => void act({ kind: 'pull', remote: null, mode: 'ffOnly' }),
        },
        {
          kind: 'item',
          label: 'Pull, merging',
          run: () => void act({ kind: 'pull', remote: null, mode: 'merge' }),
        },
        {
          kind: 'item',
          label: 'Pull, rebasing',
          run: () => void act({ kind: 'pull', remote: null, mode: 'rebase' }),
        },
        { kind: 'separator' },
        {
          kind: 'item',
          label: 'Fetch every remote',
          run: () => void act({ kind: 'fetch', remote: null }),
        },
      ],
    };
  }

  /** What right-clicking a remote, or the Remote section itself, offers. */
  function remoteMenu(event: MouseEvent, remote: string | null) {
    event.preventDefault();
    const items: MenuItem[] = [
      { kind: 'item', label: 'Add a remote…', run: () => (showRemotes = { focus: null }) },
    ];
    if (remote !== null) {
      const found = remotes.list.find((r) => r.name === remote);
      items.unshift(
        {
          kind: 'item',
          label: `Remote details: ${remote}`,
          hint: found?.fetchUrl ? '' : undefined,
          run: () => (showRemotes = { focus: remote }),
        },
        { kind: 'item', label: 'Edit URL or rename…', run: () => (showRemotes = { focus: remote }) },
        { kind: 'separator' },
        { kind: 'item', label: `Fetch ${remote}`, run: () => void act({ kind: 'fetch', remote }) },
        {
          kind: 'item',
          label: `Push ${headName ?? 'this branch'} to ${remote}`,
          // Named rather than left to git. `git push <remote>` with no refspec asks git to
          // work out which branch, and with no upstream on that remote it answers "the
          // current branch has no upstream branch" instead of pushing — which is every push
          // to a second remote until one exists.
          hint: 'the upstream stays where it is',
          disabled: headName === null || actions.busy || worktree.busy,
          run: () => {
            if (headName !== null) void act(branchPush(remote, headName, false));
          },
        },
        {
          kind: 'item',
          label: 'Prune branches that are gone',
          run: () => void pruneRemote(remote),
        },
        { kind: 'separator' },
        {
          kind: 'item',
          label: `Copy ${remote}'s URL`,
          disabled: !found,
          run: () => void copyRemoteUrl(remote),
        },
        {
          kind: 'item',
          label: `Remove ${remote}`,
          danger: true,
          run: () => void confirmRemoveRemote(remote),
        },
        { kind: 'separator' },
      );
    }
    menu = { x: event.clientX, y: event.clientY, items };
  }

  async function pruneRemote(remote: string) {
    const path = info?.path ?? null;
    if (await remotes.edit({ kind: 'prune', name: remote })) {
      toasts.push('ok', `Pruned ${remote}`, '', path);
      if (info) await refs.load(info.path);
    } else {
      toasts.push('error', `Could not prune ${remote}`, remotes.error ?? '', path);
    }
  }

  async function copyRemoteUrl(remote: string) {
    const url = remotes.list.find((r) => r.name === remote)?.fetchUrl ?? '';
    if (url && (await copyText(url))) toasts.push('ok', 'Copied', url);
    else toasts.push('error', 'Could not reach the clipboard');
  }

  async function confirmRemoveRemote(remote: string) {
    const { choice } = await ask({
      title: `Remove the remote ${remote}?`,
      detail: 'Its tracking branches go with it. Nothing on the server is touched.',
      asksText: false,
      placeholder: '',
      initial: '',
      choices: [{ id: 'remove', label: 'Remove it', danger: true }],
    });
    if (choice === null) return;
    if (await remotes.edit({ kind: 'remove', name: remote })) {
      toasts.push('ok', `Removed ${remote}`);
      if (info) await refs.load(info.path);
    } else {
      toasts.push('error', `Could not remove ${remote}`, remotes.error ?? '');
    }
  }

  /** Opens a working-tree file's diff, from whichever half of the panel it was clicked in. */
  function openWorkingFile(file: string, staged: boolean) {
    if (!info) return;
    void diff.openWorking(info.path, staged, file);
  }

  /**
   * Adds, changes or removes a commit's note.
   *
   * A note leaves the commit as it is, which is its point: it can be added to history already
   * shared. It is also not pushed unless asked for, which surprises everyone once, so the
   * dialog says so.
   */
  async function editNote(oid: string) {
    if (!info) return;
    const path = info.path;
    const visit = visitOf(path);
    const current = await commitNote(path, oid).catch(() => null);
    if (!inFront(path, visit)) return;
    const { choice, text } = await ask({
      title: current === null ? `Add a note to ${oid.slice(0, 8)}` : `Note on ${oid.slice(0, 8)}`,
      detail:
        'Kept in refs/notes/commits, beside the commit rather than in it. git push sends ' +
        'notes only when asked: git push origin refs/notes/commits.',
      asksText: true,
      lines: 5,
      placeholder: 'Reviewed by…, shipped in…, see issue…',
      initial: current ?? '',
      choices: [
        ...(current === null ? [] : [{ id: 'remove', label: 'Remove the note', danger: true }]),
        { id: 'save', label: 'Save', primary: true },
      ],
    });
    if (choice === null) return;
    try {
      await setNote(path, oid, choice === 'remove' ? '' : text);
    } catch (e) {
      toasts.push('error', 'Could not save the note', messageOf(e));
      return;
    }
    await selection.reloadNote(path);
  }

  /** The commit HEAD is on, by object id, so a file at it can be told from one in history. */
  const headOid = $derived(
    info?.head.kind === 'detached'
      ? info.head.oid
      : (refs.groups.local.find((r) => r.short === headName)?.target ?? null),
  );

  /**
   * Stops tracking a committed file and ignores it, once the user has been told what that
   * does to everyone else.
   *
   * The file stays here, but the commit records it as deleted, and git deletes it from every
   * copy that pulls the commit. That is the surprise this exists to prevent, so it is said
   * before anything is done.
   */
  async function stopTrackingFile(file: string, folder = false) {
    if (!info) return;
    const path = info.path;
    const { choice } = await ask({
      title: `Stop tracking ${baseName(file)}${folder ? '/' : ''}?`,
      detail: folder
        ? `Everything in it stays on disk here, and /${file} goes into .gitignore. The next ` +
          'commit records every file in it as deleted, and anyone who pulls that commit has ' +
          'them deleted from their copy.'
        : `It stays on disk here, and /${file} goes into .gitignore. The next commit records ` +
          'it as deleted, and anyone who pulls that commit has it deleted from their copy.',
      asksText: false,
      placeholder: '',
      initial: '',
      // No Enter answer: what it deletes is in other people's copies.
      choices: [{ id: 'stop', label: 'Stop tracking', danger: true }],
    });
    if (choice !== 'stop') return;
    try {
      await stopTracking(path, file);
    } catch (e) {
      toasts.push('error', `Could not stop tracking ${file}`, messageOf(e));
      return;
    }
    toasts.push('ok', `${file} is no longer tracked. Commit to make it so for everyone.`);
    await worktree.load(path);
  }

  /**
   * What Git LFS can do with a file: put its kind in LFS, and lock it or let go of it.
   *
   * Tracking is offered wherever git-lfs is installed. Locks only where the repository keeps
   * something in LFS and its server answered, because a lock lives on that server and nowhere
   * else; asking a server that does not do locking would offer a menu of refusals.
   */
  async function lfsItems(file: string, lockable = true): Promise<MenuItem[]> {
    const items: MenuItem[] = [];
    // A file LFS already keeps needs no offer to put it there.
    const kept =
      lfsInstalled && info ? await lfsKept(info.path, [file]).catch(() => []) : [];
    if (lfsInstalled && !kept.includes(file)) {
      const ext = ignoreChoices(file).find((c) => c.what.kind === 'pattern');
      if (ext && ext.what.kind === 'pattern') {
        const pattern = ext.what.pattern;
        items.push({
          kind: 'item',
          label: `Track every ${pattern.slice(1)} file with LFS`,
          hint: pattern,
          disabled: lfs.busy,
          run: () => void lfsStep(lfs.track(pattern), `${pattern} goes into LFS from now on.`),
        });
      }
      items.push({
        kind: 'item',
        label: 'Track this file with LFS',
        hint: file,
        disabled: lfs.busy,
        run: () => void lfsStep(lfs.track(file), `${file} goes into LFS from now on.`),
      });
    }
    if (lockable && lfs.locks !== null) {
      const held = lfs.byPath.get(file);
      if (held === undefined) {
        items.push({
          kind: 'item',
          label: 'Lock it for editing',
          hint: 'others are told',
          disabled: lfs.busy,
          run: () => void lfsStep(lfs.lock(file), `${file} is locked to you.`),
        });
      } else if (held.ours) {
        items.push({
          kind: 'item',
          label: 'Unlock it',
          disabled: lfs.busy,
          run: () => void lfsStep(lfs.unlock(file, false), `${file} is unlocked.`),
        });
      } else {
        items.push(
          {
            kind: 'item',
            label: `Locked by ${held.owner || 'somebody else'}`,
            disabled: true,
            run: () => undefined,
          },
          {
            kind: 'item',
            label: 'Force the lock off',
            hint: 'their work may be lost',
            danger: true,
            disabled: lfs.busy,
            run: () => void forceUnlock(file, held.owner),
          },
        );
      }
    }
    return items.length === 0
      ? []
      : [{ kind: 'separator' }, { kind: 'submenu', label: 'LFS', items }];
  }

  /** Runs one LFS step and says how it went; tracking also changes `.gitattributes`. */
  async function lfsStep(step: Promise<string | null>, done: string) {
    const path = info?.path ?? null;
    const refused = await step;
    if (refused !== null) {
      toasts.push('error', 'Git LFS refused', refused, path);
      return;
    }
    toasts.push('ok', done, '', path);
    if (info) await worktree.load(info.path);
  }

  async function forceUnlock(file: string, owner: string) {
    const { choice } = await ask({
      title: `Take ${owner ? `${owner}'s` : 'their'} lock off ${baseName(file)}?`,
      detail:
        'They are told the file is free, and nothing stops two people changing it at once. ' +
        'A file kept in LFS does not merge, so one of the two copies is lost.',
      asksText: false,
      placeholder: '',
      initial: '',
      choices: [{ id: 'force', label: 'Force the lock off', danger: true }],
    });
    if (choice === 'force') await lfsStep(lfs.unlock(file, true), `${file} is unlocked.`);
  }

  /** Runs one of the user's own actions and says how it went. */
  async function runAction(action: CustomAction, context: ActionContext) {
    const path = info?.path ?? null;
    const ran = await tools.run(action.id, context);
    if (typeof ran === 'string') {
      toasts.push('error', `Could not run ${action.name}`, ran, path);
      return;
    }
    toasts.push(ran.success ? 'ok' : 'error', ran.success ? `${action.name} finished` : `${action.name} failed`, ran.output, path);
  }

  /** A "Run" submenu of the actions about one kind of thing, or nothing when there are none. */
  function actionItems(on: CustomAction['on'], context: ActionContext): MenuItem[] {
    const own = tools.actionsOn(on);
    if (own.length === 0) return [];
    return [
      { kind: 'separator' },
      {
        kind: 'submenu',
        label: 'Run',
        items: own.map((action) => ({
          kind: 'item' as const,
          label: action.name,
          run: () => void runAction(action, context),
        })),
      },
    ];
  }

  /** Says why a program outside Coral did not start, when it did not. */
  async function launched(started: Promise<string | null>, what: string) {
    const why = await started;
    if (why !== null) toasts.push('error', `Could not start the ${what}`, why);
  }

  /** Open in the editor, and in git's diff tool when one is set, for a file's menus. */
  function toolItems(file: string, of: DiffOf | null): MenuItem[] {
    const items: MenuItem[] = [
      {
        kind: 'item',
        label: 'Open in editor',
        hint: tools.view?.settings.editor ? undefined : "the desktop's choice",
        worktree: true,
        run: () => void launched(tools.edit(file), 'editor'),
      },
    ];
    if (of !== null) {
      items.push({
        kind: 'item',
        label: 'Open in diff tool',
        hint: tools.diff ?? 'set diff.tool in git',
        disabled: tools.diff === null,
        run: () => void launched(tools.diffTool(file, of), 'diff tool'),
      });
    }
    return items;
  }

  /** A file in a commit's list: copy its path, or stop tracking it at the checked-out commit. */
  async function commitFileMenu(event: MouseEvent, file: string) {
    event.preventDefault();
    // Read before the await, as every other menu does: the event is recycled.
    const at = { x: event.clientX, y: event.clientY };
    const atHead = selection.detail !== null && selection.detail.commit.oid === headOid;
    const rev = selection.detail?.commit.oid ?? null;
    const repo = info?.path;
    const items: MenuItem[] = [
      {
        kind: 'item',
        label: 'Copy the path',
        hint: file,
        run: () => void copyName(file),
      },
      { kind: 'separator' },
      ...(rev === null ? [] : [{ kind: 'item' as const, label: 'Save as…', run: () => void saveFileAs({ kind: 'commit', rev }, file) }]),
      { kind: 'separator' },
      ...takeItems(file),
      { kind: 'separator' },
      ...toolItems(file, rev === null ? null : { kind: 'commit', rev }),
      ...actionItems('file', { file, commit: rev, branch: headName }),
    ];
    if (atHead) {
      items.push(
        { kind: 'separator' },
        {
          kind: 'item',
          label: 'Stop tracking and ignore it',
          hint: 'it stays on disk',
          disabled: worktree.busy,
          run: () => void stopTrackingFile(file),
        },
        ...(await lfsItems(file)),
      );
      // Another tab came to the front while LFS was asked: this menu's items act on whatever
      // repository is in front, and untracking or taking a file there is not what was opened.
      if (!inFront(repo)) return;
    }
    menu = { ...at, items };
  }

  /** A folder in a commit's tree: the same as a file, for everything in it. */
  function commitFolderMenu(event: MouseEvent, folder: string) {
    event.preventDefault();
    const atHead = selection.detail !== null && selection.detail.commit.oid === headOid;
    const items: MenuItem[] = [
      { kind: 'item', label: 'Copy the path', hint: `${folder}/`, run: () => void copyName(folder) },
    ];
    if (atHead) {
      items.push(
        { kind: 'separator' },
        {
          kind: 'item',
          label: 'Stop tracking and ignore it',
          hint: 'it stays on disk',
          disabled: worktree.busy,
          run: () => void stopTrackingFile(folder, true),
        },
      );
    }
    menu = { x: event.clientX, y: event.clientY, items };
  }

  async function ignorePath(what: Ignored, line: string) {
    if (!info) return;
    const path = info.path;
    try {
      await ignore(path, what);
    } catch (e) {
      toasts.push('error', 'Could not add it to .gitignore', messageOf(e));
      return;
    }
    toasts.push('ok', `Added ${line} to .gitignore.`);
    await worktree.load(path);
  }

  /**
   * What can be done with one file in the working tree.
   *
   * Deleting is the only thing here that leaves nothing behind, so it is set apart and asked
   * about first. Everything else is reversible with the button beside it.
   */
  async function fileMenu(event: MouseEvent, entry: StatusEntry, staged: boolean) {
    event.preventDefault();
    const at = { x: event.clientX, y: event.clientY };
    const busy = worktree.busy;
    const unborn = info?.head.kind === 'unborn';
    const repo = info?.path;
    // A new file can be put in LFS before its first commit, which is the best time to; only a
    // file the repository already has can be locked.
    const lfsPart = await lfsItems(entry.path, entry.worktree !== 'untracked');
    // Its items act on the tab in front, and one chosen during the wait is not this file's.
    if (!inFront(repo)) return;
    // git lists a directory nobody has added as one entry, `build/`, rather than its files.
    const thing = entry.path.endsWith('/') ? 'folder' : 'file';
    const items: MenuItem[] = [
      {
        kind: 'item',
        label: 'Open the diff',
        run: () => openWorkingFile(entry.path, staged),
      },
      ...toolItems(
        entry.path,
        entry.worktree === 'untracked' ? null : { kind: staged ? 'staged' : 'unstaged' },
      ),
      ...actionItems('file', { file: entry.path, branch: headName }),
      { kind: 'separator' },
      staged
        ? {
            kind: 'item',
            label: 'Unstage it',
            disabled: busy,
            run: () => void worktree.stage([entry.path], false),
          }
        : {
            kind: 'item',
            label: 'Stage it',
            disabled: busy,
            run: () => void worktree.stage([entry.path], true),
          },
      { kind: 'separator' },
      {
        kind: 'item',
        label: `Stash this ${thing}`,
        // git finds a file to stash by its name on disk or in the index, and a staged deletion
        // is in neither: it refuses with a message about pathspecs that says nothing useful.
        // Nor can anything be stashed before the first commit, as the toolbar already says.
        hint: unborn
          ? 'after the first commit'
          : entry.index === 'deleted'
            ? 'git cannot stash a deletion by name'
            : 'leave the rest',
        disabled: busy || actions.busy || unborn || entry.index === 'deleted',
        // By its new name alone for a rename: git refuses the old one, which is on disk and in
        // the index nowhere, so the deletion stays staged until the stash comes back.
        run: () => void act({ kind: 'stashPush', message: null, paths: [entry.path] }),
      },
      ...(worktree.staged.length > 0
        ? [
            {
              kind: 'item' as const,
              label: 'Stash the staged changes',
              hint: unborn
                ? 'after the first commit'
                : `${worktree.staged.length} ${worktree.staged.length === 1 ? 'file' : 'files'}`,
              disabled: busy || actions.busy || unborn,
              run: () => void act({ kind: 'stashPush', message: null, staged: true }),
            },
          ]
        : []),
      // Untracked only: a line in .gitignore does nothing for a file git already tracks, and
      // offering it there reads as if it would stop the changes showing.
      ...(entry.worktree === 'untracked' && !staged
        ? [
            { kind: 'separator' as const },
            {
              kind: 'submenu' as const,
              label: 'Ignore',
              items: ignoreChoices(entry.path).map((choice) => ({
                kind: 'item' as const,
                label: choice.label,
                hint: choice.hint,
                disabled: busy,
                run: () => void ignorePath(choice.what, choice.hint),
              })),
            },
          ]
        : []),
      // A file the last commit has and the working copy still holds. Ignoring alone does
      // nothing to a tracked file, which is the trap the item exists to get people out of.
      ...(entry.worktree !== 'untracked' &&
      entry.index !== 'added' &&
      entry.index !== 'deleted' &&
      entry.worktree !== 'deleted'
        ? [
            { kind: 'separator' as const },
            {
              kind: 'item' as const,
              label: 'Stop tracking and ignore it',
              hint: 'it stays on disk',
              disabled: busy,
              run: () => void stopTrackingFile(entry.path),
            },
          ]
        : []),
      ...lfsPart,
      { kind: 'separator' },
      // Only for a file git already has a copy of. An untracked one has no last commit to go
      // back to, so this read "Discard its changes — back to the last commit" about a file
      // whose only copy is on disk, and did the same thing as the line under it.
      ...(entry.worktree === 'untracked'
        ? []
        : [
            {
              kind: 'item' as const,
              label: 'Discard its changes',
              hint: unborn ? 'nothing committed yet: it is deleted' : 'back to the last commit',
              disabled: busy,
              danger: true,
              run: () => void discardChanges([entry]),
            },
          ]),
      {
        kind: 'item',
        label: `Delete the ${thing}`,
        disabled: busy,
        danger: true,
        run: () => void confirmDelete(entry),
      },
    ];
    menu = { ...at, items };
  }

  /**
   * Stages one hunk as rewritten, not as the working tree has it: drop a debugging line, fix a
   * typo in what is about to be recorded, keep the file on disk as it is.
   */
  async function editHunk(hunk: number, text: string) {
    const file = diff.path;
    if (!info || file === null || diff.atCommit !== null) return;
    const lines = text.split('\n').length;
    const { choice, text: edited } = await ask({
      title: `Stage this hunk of ${file.split('/').at(-1) ?? file} as edited`,
      detail:
        'What is staged is what you leave here. The file on disk keeps its own lines, so the edit shows as an unstaged change afterwards. Ctrl+Enter stages.',
      asksText: true,
      lines: Math.min(24, Math.max(6, lines + 1)),
      code: true,
      optional: true,
      placeholder: '',
      initial: text,
      choices: [{ id: 'stage', label: 'Stage as edited', primary: true }],
    });
    if (choice !== 'stage') return;
    await worktree.stageEdited(file, hunk, edited, diff.reading);
    if (worktree.error) {
      toasts.push('error', 'Could not stage that', worktree.error);
      return;
    }
    await reloadDiff(info.path);
  }

  /**
   * Stages, unstages or discards part of the file on screen.
   *
   * Discarding asks first: it is the only one of the three that throws work away, and a hunk
   * is small enough to click by accident.
   */
  async function applyPart(
    part: 'stage' | 'unstage' | 'discard',
    hunk: number,
    lines: number[],
  ) {
    const file = diff.path;
    // The hunk is counted in the working copy's diff, and a commit from the history is not it.
    if (!info || file === null || diff.atCommit !== null) return;

    if (part === 'discard') {
      const { what, detail } = partWords(
        file,
        lines.length,
        worktree.staged.some((e) => e.path === file),
      );
      const { choice } = await ask({
        title: `Discard ${what}?`,
        detail,
        asksText: false,
        placeholder: '',
        initial: '',
        choices: [{ id: 'discard', label: `Discard ${what}`, danger: true }],
      });
      if (choice !== 'discard') return;
    }

    await worktree.applyPart(file, part, hunk, lines, diff.reading);
    if (worktree.error) {
      toasts.push('error', 'Could not apply that', worktree.error);
      return;
    }
    // The file's diff on this side is a different diff now, and may be empty.
    await reloadDiff(info.path);
  }

  /** Deleting a file cannot be undone, so it is asked about by name. */
  async function confirmDelete(entry: StatusEntry) {
    const untracked = entry.worktree === 'untracked';
    // A file staged as added is in the index and in no commit, so the sentence about the last
    // commit still having it is not true of one: staging a new file and then deleting it was
    // reassured about a copy that does not exist.
    const inACommit = !untracked && entry.index !== 'added';
    // Only a folder git has never seen is listed as one entry, so it is never in a commit.
    const folder = entry.path.endsWith('/');
    const { choice } = await ask({
      title: `Delete ${entry.path}?`,
      detail: folder
        ? 'The folder and everything in it are removed from the working tree. None of it is in ' +
          'any commit, so there is nothing to bring it back from.'
        : inACommit
          ? 'The file is removed from the working tree and its deletion staged. Committing ' +
            'that makes it permanent; until then the last commit still has it.'
          : 'The file is removed from the working tree. It is in no commit, so there is ' +
            'nothing to bring it back from.',
      asksText: false,
      placeholder: '',
      initial: '',
      choices: [{ id: 'delete', label: `Delete ${entry.path}`, danger: true }],
    });
    if (choice !== 'delete') return;
    await worktree.delete(untracked ? [] : [entry.path], untracked ? [entry.path] : []);
  }

  /**
   * Opens one of the selected commit's files in the diff viewer, or one of the pair's.
   *
   * The name it had before goes with it. git sees a rename by pairing a deletion with an
   * addition, so asking for the new name alone leaves it nothing to pair and it answers with
   * the whole file as added — which for a file moved with a one-line edit is every line of it.
   */
  function openFile(file: string) {
    if (!info) return;
    const revs = selection.againstRevs;
    if (revs !== null) {
      const was = selection.compared.find((f) => f.path === file)?.oldPath ?? null;
      if (revs.to === null) void diff.openSince(info.path, revs.from, file, was);
      else void diff.openCompare(info.path, revs.from, revs.to, file, was);
      return;
    }
    const pair = selection.pair;
    if (pair !== null) {
      const was = selection.compared.find((f) => f.path === file)?.oldPath ?? null;
      void diff.openCompare(info.path, pair.from.oid, pair.to.oid, file, was);
      return;
    }
    const rev = selection.detail?.commit.oid;
    if (rev === undefined) return;
    const was = selection.detail?.files.find((f) => f.path === file)?.oldPath ?? null;
    void diff.open(info.path, rev, file, was);
  }

  /** Drops the comparison and goes back to the newer of the two on its own. */
  function clearCompare() {
    if (selection.against !== null) {
      diff.close();
      selection.clear();
      return;
    }
    const pair = selection.pair;
    if (!info || pair === null) return;
    diff.close();
    void selection.select(info.path, pair.to.row, pair.to.oid, listingFor(pair.to.oid));
  }

  /** What a shallow clone can fetch more of, as a menu over the chip that says it is one. */
  function deepenMenu(event: MouseEvent) {
    const box = (event.currentTarget as HTMLElement).getBoundingClientRect();
    menu = {
      x: box.left,
      y: box.top - 4,
      items: deepenItems(),
    };
  }

  function deepenItems(): MenuItem[] {
    return [
      {
        kind: 'item',
        label: `Fetch ${DEEPEN_BY} more commits of history`,
        disabled: actions.busy,
        run: () => void act({ kind: 'deepen', remote: null, how: { kind: 'by', commits: DEEPEN_BY } }),
      },
      {
        kind: 'item',
        label: 'Fetch all history',
        hint: 'no longer shallow',
        disabled: actions.busy,
        run: () => void act({ kind: 'deepen', remote: null, how: { kind: 'all' } }),
      },
    ];
  }

  /** The palette, opened to choose one thing rather than to run any command. */
  let choosing = $state<{ placeholder: string; commands: Command[] } | null>(null);

  /** Offers every branch and tag to compare `from` with, in the palette. */
  function pickToCompare(from: Named) {
    const kinds: Record<string, string> = { local_branch: 'Branch', remote_branch: 'Remote', tag: 'Tag' };
    choosing = {
      placeholder: `Compare ${from.name} with…`,
      commands: refs.all
        .filter((r) => r.kind.kind in kinds && r.short !== from.name)
        .map((r) => ({
          id: r.name,
          label: r.short,
          group: kinds[r.kind.kind] ?? '',
          run: () => {
            if (info) void selection.compareRefs(info.path, from, { oid: r.peeled ?? r.target, name: r.short }, true);
          },
        })),
    };
  }

  /** Between the tips, or only what the second gained since the two parted. */
  function measureFromBase(sinceTheyParted: boolean) {
    const a = selection.against;
    if (!info || a?.kind !== 'refs') return;
    diff.close();
    void selection.compareRefs(info.path, a.from, a.to, sinceTheyParted);
  }

  function swapCompared() {
    const a = selection.against;
    if (!info || a?.kind !== 'refs') return;
    diff.close();
    void selection.compareRefs(info.path, a.to, a.from, a.base !== null);
  }

  /** What the details panel says about the comparison on screen, if there is one. */
  const comparison = $derived.by(() => {
    const a = selection.against;
    if (a?.kind === 'worktree') {
      return {
        from: a.from.oid,
        to: null,
        files: selection.compared,
        title: `${a.from.name} against the working tree`,
        fromName: a.from.name,
        toName: 'The working tree',
        base: null,
        note: 'Staged and unstaged changes alike. Untracked files are not compared.',
        leave: 'Done comparing',
      };
    }
    if (a?.kind === 'refs') {
      return {
        from: a.from.oid,
        to: a.to.oid,
        files: selection.compared,
        title: `${a.from.name} against ${a.to.name}`,
        fromName: a.from.name,
        toName: a.to.name,
        base: a.base,
        note: null,
        leave: 'Done comparing',
      };
    }
    const pair = selection.pair;
    if (pair === null) return null;
    return { from: pair.from.oid, to: pair.to.oid, files: selection.compared };
  });

  /**
   * Everything the palette offers.
   *
   * Built from the repository rather than a fixed list, so a branch can be checked out, merged
   * or rebased onto by name without a submenu for each.
   */
  const commands = $derived.by<Command[]>(() => {
    const out: Command[] = [
      ...(bisect.active
        ? ([
            { id: 'bisect-good', label: `Bisect: the checked-out commit is ${bisect.word('good')}`, group: 'Bisect', run: () => void act({ kind: 'bisectMark', verdict: 'good', rev: null }) },
            { id: 'bisect-bad', label: `Bisect: the checked-out commit is ${bisect.word('bad')}`, group: 'Bisect', run: () => void act({ kind: 'bisectMark', verdict: 'bad', rev: null }) },
            { id: 'bisect-skip', label: 'Bisect: skip the checked-out commit', group: 'Bisect', run: () => void act({ kind: 'bisectMark', verdict: 'skip', rev: null }) },
            { id: 'bisect-end', label: 'End bisect', group: 'Bisect', run: () => void act({ kind: 'bisectReset' }) },
          ] satisfies Command[])
        : []),
      { id: 'fetch', label: 'Fetch', group: 'Remote', run: () => void act({ kind: 'fetch', remote: null }) },
      { id: 'cleanup', label: 'Clean up branches…', group: 'Branch', run: () => void openCleanup() },
      { id: 'grep', label: 'Search the code…', group: 'Repository', run: () => searchCode('HEAD', headName ?? 'HEAD'), opens: true },
      ...(info && !info.isBare
        ? [{ id: 'submodule-add', label: 'Add a submodule…', group: 'Repository', run: () => openNewSubmodule(), opens: true } satisfies Command]
        : []),
      ...(absentSubmodules.length > 0
        ? [{ id: 'submodule-init', label: 'Initialise the submodules not cloned yet', group: 'Repository', run: () => void initSubmodules(absentSubmodules, false) } satisfies Command]
        : []),
      ...(info?.shallow
        ? [
            {
              id: 'deepen',
              label: `Fetch ${DEEPEN_BY} more commits of history`,
              group: 'Remote',
              run: () => void act({ kind: 'deepen', remote: null, how: { kind: 'by', commits: DEEPEN_BY } }),
            },
            {
              id: 'unshallow',
              label: 'Fetch all history',
              group: 'Remote',
              run: () => void act({ kind: 'deepen', remote: null, how: { kind: 'all' } }),
            },
          ]
        : []),
      { id: 'pull', label: 'Pull (fast-forward only)', group: 'Remote', run: () => void act({ kind: 'pull', remote: null, mode: 'ffOnly' }) },
      { id: 'pull-rebase', label: 'Pull, rebasing', group: 'Remote', run: () => void act({ kind: 'pull', remote: null, mode: 'rebase' }) },
      { id: 'push', label: 'Push', group: 'Remote', run: () => void act({ kind: 'push', remote: null, setUpstream: true, refspec: null, tags: false, forceWithLease: false, delete: false }) },
      // Both only when there is something to act on, like the theme entry below: popping with
      // nothing stashed answered with git's own `stash@{0}`, and stashing a clean working copy
      // did nothing at all.
      ...(worktree.dirty && info?.head.kind !== 'unborn'
        ? [{ id: 'stash', label: 'Stash changes', group: 'Stash', run: () => void act({ kind: 'stashPush', message: null }) } satisfies Command]
        : []),
      ...(worktree.staged.length > 0 && info?.head.kind !== 'unborn'
        ? [{ id: 'stash-staged', label: 'Stash the staged changes', group: 'Stash', run: () => void act({ kind: 'stashPush', message: null, staged: true }) } satisfies Command]
        : []),
      ...(stashes.list.length > 0
        ? [{ id: 'pop', label: 'Pop the latest stash', group: 'Stash', run: () => void act({ kind: 'stashApply', index: 0, pop: true }) } satisfies Command]
        : []),
      // Named for what they would act on, and offered only when there is one, for the reason
      // above: "Undo" alone says nothing about which of the last twenty operations it means,
      // and on a repository nothing has happened in it answered with a git error.
      ...(journal.undo === null
        ? []
        : [{ id: 'undo', label: `Undo ${journal.undo}`, group: 'History', run: () => void act({ kind: 'undo' }) } satisfies Command]),
      ...(journal.redo === null
        ? []
        : [{ id: 'redo', label: `Redo ${journal.redo}`, group: 'History', run: () => void act({ kind: 'redo' }) } satisfies Command]),
      {
        id: 'theme',
        label: theme.current === 'dark' ? 'Switch to the light theme' : 'Switch to the dark theme',
        group: 'View',
        run: () => theme.toggle(),
      },
      // Offered only when it would change something, so the list stays as short as it can be.
      ...(theme.following
        ? []
        : [
            {
              id: 'theme-system',
              label: 'Let the desktop choose the theme',
              group: 'View',
              run: () => theme.set('system'),
            },
          ]),
      {
        id: 'panel-left',
        label: SIDEBAR_NEXT[views.current.sidebar],
        group: 'View',
        run: () => cycleSidebar(),
      },
      {
        id: 'panel-right',
        label: views.current.details ? 'Hide the right panel' : 'Show the right panel',
        group: 'View',
        run: () => views.set('details', !views.current.details),
      },
      {
        id: 'terminal',
        label: terminal.open ? 'Hide the terminal' : 'Show the terminal',
        group: 'View',
        run: () => terminal.toggle(),
      },
      {
        id: 'terminal-dock',
        label: `Move the terminal to the ${terminal.dock === 'bottom' ? 'right' : 'bottom'}`,
        group: 'View',
        run: () => terminal.setDock(terminal.dock === 'bottom' ? 'right' : 'bottom'),
      },
      {
        id: 'signing',
        label: 'SSH keys and commit signing',
        group: 'View',
        run: openPreferences,
        opens: true,
        needsRepository: true,
      },
      {
        id: 'recover',
        label: 'Recover lost work',
        group: 'View',
        run: openRecover,
        opens: true,
        needsRepository: true,
      },
      {
        id: 'activity',
        label: 'Activity logs',
        group: 'View',
        run: openActivity,
        opens: true,
      },
      {
        id: 'updates',
        label: 'Check for updates',
        group: 'View',
        run: () => {
          openPreferences('about');
          void updates.check();
        },
        opens: true,
      },
      // Only once a check has found something this copy can install over itself.
      ...(updates.result?.installable === true
        ? [{
            id: 'install-update',
            label: `Install Coral ${updates.result.latest} and restart`,
            group: 'View',
            run: () => {
              openPreferences('about');
              void updates.install();
            },
            opens: true,
          } satisfies Command]
        : []),
    ];

    for (const r of refs.groups.local) {
      if (r.short === headName) continue;
      out.push({ id: `co:${r.name}`, label: `Checkout ${r.short}`, group: 'Branch', run: () => void act({ kind: 'checkout', rev: r.short }) });
      // A branch is checked out by its short name, which switches to it; merged and rebased
      // onto by its full one, which git cannot read as a tag of the same name.
      out.push({ id: `merge:${r.name}`, label: `Merge ${r.short} into ${headName ?? 'HEAD'}`, group: 'Branch', run: () => void act({ kind: 'merge', rev: r.name, mode: 'auto' }) });
      out.push({ id: `rebase:${r.name}`, label: `Rebase onto ${r.short}`, group: 'Branch', run: () => void act({ kind: 'rebase', onto: r.name }) });
      out.push({ id: `irebase:${r.name}`, label: `Rebase onto ${r.short}, interactively`, group: 'Branch', run: () => info && void rebase.load(info.path, r.name) });
    }
    // Every tag, not the first few hundred. The palette scores the whole list and shows the
    // best sixty, so a capped list is not a shorter list — it is a tag that cannot be found at
    // all, and the kernel carries five thousand of them.
    for (const r of refs.groups.tags) {
      out.push({ id: `co:${r.name}`, label: `Checkout tag ${r.short}`, group: 'Tag', run: () => void act({ kind: 'checkout', rev: r.name }) });
    }
    if (hosting.available) {
      out.push({ id: 'issue-branch', label: 'Create a branch from an issue…', group: 'Branch', run: () => void branchFromIssue() });
    }
    for (const action of tools.actionsOn('repository')) {
      out.push({ id: `action:${action.id}`, label: action.name, group: 'Your actions', run: () => void runAction(action, { branch: headName }) });
    }
    const picked = selection.detail?.commit.oid ?? null;
    if (picked !== null) {
      for (const action of tools.actionsOn('commit')) {
        out.push({ id: `action:${action.id}`, label: `${action.name}: ${picked.slice(0, 8)}`, group: 'Your actions', run: () => void runAction(action, { commit: picked, branch: headName }) });
      }
    }
    return out;
  });

  // Over a sheet nothing that opens a view of its own, and over the start page only what acts
  // on the window: Fetch there fetched the repository beneath it, or one whose tab had closed,
  // and Recover checked out there.
  const offered = $derived(
    commands.filter(
      (c) =>
        (!overSheet || c.opens !== true) &&
        (!onStart || (c.group === 'View' && c.needsRepository !== true)),
    ),
  );

  /** The pill being dragged and the one under it, so both can be marked. */
  // The ref itself, not its short name: a local branch called `origin/foo` and the remote's
  // `origin/foo` share one, and a branch and a tag can.
  let dragged = $state<PlacedRef | null>(null);
  let dragOver = $state<string | null>(null);

  function startPillDrag(event: DragEvent, ref: PlacedRef) {
    dragged = ref;
    // The name as text too, so a drop into another application gets something useful.
    event.dataTransfer?.setData('text/plain', ref.short);
    if (event.dataTransfer) event.dataTransfer.effectAllowed = 'move';
  }

  function endPillDrag() {
    dragged = null;
    dragOver = null;
  }

  function overPill(event: DragEvent, ref: PlacedRef) {
    if (dragged === null || dragged.name === ref.name || !isBranch(ref)) return;
    // Preventing the default is what marks this a valid drop target.
    event.preventDefault();
    if (event.dataTransfer) event.dataTransfer.dropEffect = 'move';
    dragOver = ref.name;
  }

  function dropOnPill(event: DragEvent, ref: PlacedRef) {
    event.preventDefault();
    const source = dragged;
    endPillDrag();
    if (source !== null && source.name !== ref.name) void dropRef(source, ref);
  }

  /** Whether `name` is a tracking branch, which is what decides a drop's direction. */
  function isBranch(ref: PlacedRef): boolean {
    return ref.kind.kind === 'local_branch' || ref.kind.kind === 'remote_branch';
  }

  /**
   * A branch dropped onto another.
   *
   * The reference reads the gesture as "bring `source` into `target`", which needs `target`
   * checked out first — dropping onto a branch you are not on otherwise merges into the wrong
   * one silently. A branch and its own tracking branch are the exception: there the gesture is
   * a transfer, and which way round it is decides whether that is a push or a pull.
   */
  async function dropRef(dropped: PlacedRef, on: PlacedRef) {
    // A branch is brought in, and lands, only on a branch: dropped on a tag, the tag's name was
    // checked out, which was the branch of that name where there was one.
    if (!isBranch(dropped) || !isBranch(on)) return;
    const at = info?.path ?? null;
    const visit = visitOf(at ?? undefined);
    // Read before the question: after it, another tab may be the one in front.
    const head = headName;
    const from = remoteBranchOf(dropped);
    const onto = remoteBranchOf(on);
    const source = dropped.short;
    const target = on.short;
    // The same branch in the opposite order, which is the whole of the gesture. A local
    // branch's slashes are its own name: `wip/login` read as `login` and was pushed beside
    // `origin/login`, and `fix/login` was not taken for the branch of `origin/fix/login`.
    const sameBranch = (from?.branch ?? source) === (onto?.branch ?? target);
    // The branch dropped, to the remote dropped on. Sent as the toolbar's push, it pushed
    // whatever was checked out, to origin, whichever pill was dragged onto which.
    if (sameBranch && from === null && onto !== null) {
      await act(branchPush(onto.remote, source, true), at);
      return;
    }
    // From the remote dragged, which the branch need not follow.
    if (sameBranch && from !== null && onto === null) {
      if (target !== head && !(await act({ kind: 'checkout', rev: target }, at))) return;
      if (putAwaySince(at, visit)) return;
      // Named: a checkout in the terminal the window has not read yet left `head` stale, and
      // the pull fast-forwarded whatever was checked out instead.
      await act({ kind: 'pull', remote: from.remote, mode: 'ffOnly', into: target }, at);
      return;
    }
    // A remote branch moves only by a push, which is the drop of its own branch above. Merged
    // into, it was checked out detached and the merge refused, which left HEAD off its branch
    // with nothing merged; and a local branch called like it, checked out, took the merge.
    if (onto !== null) {
      // The push is offered only where its branch is here to drag.
      const own = refs.all.some((r) => r.name === `refs/heads/${onto.branch}`);
      const push = own ? `, or drop ${onto.branch} onto ${target} to push it` : '';
      toasts.push(
        'info',
        `Nothing brought into ${target}`,
        `${target} is a branch on ${onto.remote}, which only a push moves. Drop ${source} onto a branch here${push}.`,
        at,
      );
      return;
    }

    // Opening a request is only offered where there is a host signed in to talk to, and only
    // for two local branches: a tracking branch is already on the host.
    const canPropose = hosting.available && from === null;
    const choices = [
      { id: 'merge', label: 'Merge', primary: true },
      { id: 'rebase', label: 'Rebase' },
      ...(canPropose ? [{ id: 'propose', label: requestWord }] : []),
    ];

    const { choice } = await ask({
      title: `Bring ${source} into ${target}?`,
      detail:
        target === head
          ? ''
          : `${target} will be checked out first, since that is the branch the work lands on.`,
      asksText: false,
      placeholder: '',
      initial: '',
      choices,
    });
    if (choice === null) return;
    if (choice === 'propose') {
      proposing = source;
      return;
    }
    // Only onto the branch the checkout confirmed: merged into whatever HEAD was left on when
    // it failed is the very thing checking it out first is for. By its short name, which
    // switches to the branch.
    if (target !== head && !(await act({ kind: 'checkout', rev: target }, at))) return;
    if (putAwaySince(at, visit)) return;
    // Named: one checked out in the terminal meanwhile is refused by the app, where it took the
    // merge or rebase the question asked of `target`. The one dropped by its full name, which
    // git cannot read as a tag of the same name, or as a local branch called like a remote one.
    if (choice === 'rebase') await act({ kind: 'rebase', onto: dropped.name, into: target }, at);
    else await act({ kind: 'merge', rev: dropped.name, mode: 'auto', into: target }, at);
  }

  /** The toolbar's seven buttons, each the commonest form of its action. */
  function toolbarAction(name: string) {
    const branch = headName;
    switch (name) {
      case 'patch': return void patchButton();
      case 'undo': return void act({ kind: 'undo' });
      case 'redo': return void act({ kind: 'redo' });
      case 'fetch': return void act({ kind: 'fetch', remote: null });
      case 'pull': return void act({ kind: 'pull', remote: null, mode: 'ffOnly' });
      // set-upstream on every push: it is a no-op once one is configured, and without it the
      // first push of a new branch fails with advice instead of pushing.
      case 'push': return void act({ kind: 'push', remote: null, setUpstream: true, refspec: null, tags: false, forceWithLease: false, delete: false });
      case 'stash': return void act({ kind: 'stashPush', message: null });
      case 'pop': return void act({ kind: 'stashApply', index: 0, pop: true });
      case 'terminal': return terminal.toggle();
      // The same two the keyboard reaches, so a panel folded away by one comes back by the
      // other and the choice is remembered either way.
      case 'panel.left': return cycleSidebar();
      case 'panel.right': return views.set('details', !views.current.details);
      case 'branch': {
        // A bare repository keeps branches and checks nothing out.
        const checkout = info?.isBare !== true;
        void askUntilAccepted(
          '',
          async (initial, refused) => {
            const { choice, text } = await ask({
              title: 'New branch',
              detail: withRefusal(
                `Created at ${branch ?? 'HEAD'}${checkout ? ' and checked out' : ''}.`,
                refused,
              ),
              asksText: true,
              placeholder: 'feature/…',
              initial,
              choices: [{ id: 'create', label: 'Create branch', primary: true }],
            });
            return choice === null ? null : text;
          },
          async (name) => settled(await act({ kind: 'branchCreate', name, at: null, checkout })),
          refusal,
        );
        return;
      }
      default:
        return;
    }
  }

  function pickWip() {
    showWip = true;
    selection.clear();
    if (info) void worktree.load(info.path);
  }

  /**
   * What the WIP row summarises: how many files are waiting, by kind.
   *
   * Split into edits and additions rather than one total, as the reference does — nine new
   * files and nine changed ones are very different amounts of work to review.
   */
  const wip = $derived.by(() => {
    let edits = 0;
    let adds = 0;
    for (const entry of worktree.status?.entries ?? []) {
      const change = entry.index !== 'unmodified' ? entry.index : entry.worktree;
      if (change === 'added' || change === 'untracked') adds += 1;
      else edits += 1;
    }
    return { edits, adds };
  });

  /**
   * Scrolls a row into view and selects it.
   *
   * Following a branch in the sidebar should land on that commit, not merely somewhere near
   * it: without the selection the detail panel still describes whatever was picked last, and
   * nothing on the row that was scrolled to says it is the one that was asked for.
   */
  async function reveal(row: number) {
    scrollToRow(row);
    // A ref can point anywhere in the history, which is very unlikely to be inside whatever
    // frame is loaded, so the rows have to arrive before there is anything to select.
    await graph.ensureRows(row, row);
    pick(row);
  }

  /**
   * The same, for a caller that already knows which commit is on the row.
   *
   * Selecting through the frame means waiting for the right window to win a race against the
   * scroll's own fetch, and on the kernel it did not always win: a tag clicked in the side
   * panel scrolled a million rows into view and stayed unselected. A ref carries its object
   * id, and the selection needs nothing else — only the drawing needs the rows.
   */
  async function revealAt(row: number, oid: string) {
    // Going to a commit is looking at it, as a click on its row is: the staging panel stayed up
    // beside a branch picked from the sidebar, with the working copy still marked as chosen.
    showWip = false;
    scrollToRow(row);
    if (info) void selection.select(info.path, row, oid, listingFor(oid));
    await graph.ensureRows(row, row);
  }

  /**
   * Walks the repository again after the set of tips changed, and replaces everything placed
   * on it.
   *
   * The same sequence a ref move takes and in the same order: the walk first, then the refs
   * and stashes that are resolved to rows against it. `forget` is the one addition — the graph
   * skips its fast first paint when it is reopening the repository already on screen, which is
   * right for a reload and wrong here, where the rows are about to mean a different set of
   * commits.
   */
  async function rewalkForScope(path: string) {
    // The walk held is the repository in front's; a change of scope finishing after it was
    // left must not throw that walk away.
    if (!front.admits(path)) return;
    graph.forget();
    await graph.open(path);
    await refs.load(path);
    await stashes.load(path);
  }

  // Another order is every row somewhere else, as a change of scope is, so the repository in
  // front is walked again the same way; one behind a tab is walked when it comes back.
  $effect(() => {
    const order = views.current.graphOrder;
    if (order === graph.order) return;
    graph.order = order;
    if (info) void rewalkForScope(info.path);
  });

  /** Takes a branch or tag out of the walk, or puts it back. */
  async function toggleHidden(ref: PlacedRef) {
    if (!info) return;
    const path = info.path;
    await scope.toggleHidden(path, ref.name);
    await rewalkForScope(path);
  }

  /** Walks only this ref, or leaves solo when it is the one already soloed. */
  async function soloRef(ref: PlacedRef | null) {
    if (!info) return;
    const path = info.path;
    await scope.setSolo(path, ref?.name ?? null);
    await rewalkForScope(path);
  }

  /** Back to the whole graph, from the banner. */
  async function showEverything() {
    if (!info) return;
    const path = info.path;
    await scope.showEverything(path);
    await rewalkForScope(path);
  }

  /**
   * Goes to a ref in the graph, widening the view first when it is not in it.
   *
   * Without this a soloed repository has a sidebar of rows that do nothing, since every branch
   * but one is outside the walk and has no row to scroll to. Clicking one is a clear enough
   * statement of wanting to see it.
   */
  async function selectRef(ref: PlacedRef) {
    if (ref.row !== null) {
      await revealAt(ref.row, ref.peeled ?? ref.target);
      return;
    }
    if (!info || scope.walks(ref.name)) return;
    const path = info.path;
    await scope.reveal(path, ref.name);
    await rewalkForScope(path);
    const again = refs.all.find((r) => r.name === ref.name);
    if (again?.row != null) await revealAt(again.row, again.peeled ?? again.target);
  }

  /**
   * Scrolls the commit list, rather than leaving it to the browser.
   *
   * Two reasons, and the second is why it is here at all. Above `MAX_SPACER_PX` the scrollable
   * area no longer stands for the row range one pixel per row, so a wheel notch of 100px covers
   * a different number of commits depending on how large the repository is; converting the
   * delta to rows first makes a notch three commits everywhere. And the platform's own wheel
   * handling has proved unreliable in this webview, which leaves a list that can only be moved
   * by dragging a scrollbar thumb five pixels tall.
   *
   * `deltaMode` is honoured because a mouse reports lines and a trackpad reports pixels; taking
   * `deltaY` as pixels either way makes a mouse scroll three pixels a notch.
   */
  function wheel(event: WheelEvent) {
    if (!scroller) return;
    if (event.ctrlKey) return;

    const lines = event.deltaMode === 1 ? event.deltaY : event.deltaY / 40;
    const pages = event.deltaMode === 2 ? event.deltaY : 0;
    const rows =
      pages * Math.max(1, rowsPerScreen(rowsViewport, metrics) - 1) + lines * 3;
    if (rows === 0) return;

    const total = graph.totalRows;
    const reach = Math.max(1, maxScroll(total, metrics, rowsViewport));
    // Below the cap a row is a whole pixel; above it the scrollable area is compressed, so the
    // same number of rows is a smaller number of pixels.
    const perRow = total > 0 ? reach / Math.max(1, total - 1) : metrics.rowHeight;

    const next = Math.max(0, Math.min(reach, scroller.scrollTop + rows * perRow));
    if (next !== scroller.scrollTop) {
      scroller.scrollTop = next;
      scrollTop = next;
    }
    event.preventDefault();
  }

  function scrollToRow(row: number) {
    if (!graph.frame || !scroller) return;
    const total = graph.totalRows;
    const reach = maxScroll(total, metrics, rowsViewport);
    // Three rows of context above the target, where there is history to show above it.
    const above = Math.max(0, row - 3);

    // Below the height cap a row is a whole pixel and the offset is exact. The fraction below
    // is for the compressed range only: applied here it overshot by the ratio between the rows
    // on screen and the rows in the graph, which on a small repository is several times over.
    if (!isCompressed(total, metrics)) {
      scroller.scrollTo({ top: Math.min(reach, above * metrics.rowHeight) });
      return;
    }
    // Above it a row is a fraction of a pixel, so the target is a fraction of the range.
    const lastTop = Math.max(1, total - rowsPerScreen(rowsViewport, metrics));
    scroller.scrollTo({ top: Math.min(reach, (above / lastTop) * reach) });
  }

  async function load(path: string) {
    // Said before anything is asked, so every store refuses the repository being left from
    // here on, whoever asks about it and however late.
    front.set(path);
    error = null;
    forgetTheLastRepository();
    // A newer load, or a profile change, has put something else in front. Everything below
    // is an answer about this repository, and none of it belongs under that one.
    const left = () => !front.admits(path);
    try {
      const opened = await open(path);
      if (left()) return;
      front.alias(opened.path);
      foundAt.set(path, opened.path);
      closedAway.found(path, opened.path);
      info = opened;
      if (tabs.active?.missing === true) void tabs.refresh();
      // Read once, here. Every await below is a turn in which another tab can be chosen, and
      // choosing one empties `info`: its path read after an await threw, and the throw landed
      // in the catch below and blanked the tab that had just been chosen.
      const at = opened.path;
      // Deliberately not awaited. The engine holds the scope and walks by it, so a repository
      // left soloed is already narrowed by the time the rows arrive; this is only what the
      // panel draws with — which row carries the struck eye, and whether the banner is up.
      void scope.load(at);
      void readJournal(at);
      // Before the walk rather than after it. The branch list needs a row per ref, and the
      // engine answers from whatever walk it has, so this fills the panel in a moment instead
      // of leaving it saying the kernel has no branches for the six seconds the real walk
      // takes. It is asked again below, once the rows are the real ones.
      void refs.load(at);
      // Beside the walk rather than after it. It needs nothing the walk gives, and read after
      // it the toolbar greyed out and "Working…" came and went as the kernel's last seconds of
      // walking ended: the first screen kept changing for a reason that had nothing to do
      // with it.
      const status = worktree.load(at);
      await graph.open(at);
      if (left()) return;
      await refs.load(at);
      if (left()) return;
      await stashes.load(at);
      await status;
      if (left()) return;
      void worktrees.load(at);
      // A repository can be opened mid-merge, so the tool has to be there on arrival rather
      // than only after an action of ours stopped.
      await merge.load(at);
      if (left()) return;
      void bisect.load(at);
      void remotes.load(at);
      // Deliberately not awaited: a host that is slow or unreachable must not hold up the
      // window, and the section simply appears when the answer arrives.
      void hosting.load(at);
      // For the file and commit menus, which offer the diff tool and the user's own actions
      // only when they exist. A few config reads, and nothing waits on them.
      void tools.load(at);
      // Its tracker is what an `ABC-123` in a message links to.
      void repoConfig.load(at);
    } catch (e) {
      // Failing to open a repository that has since been left says nothing about the one in
      // front, and blanking it would.
      if (left()) return;
      // Nothing is open. The tab is named for the path that failed, and the last repository's
      // rows under that name are worse than an empty pane with the reason across the top:
      // every count along the bottom and every name in the crumb would be another tab's.
      info = null;
      graph.clear();
      refs.clear();
      worktree.clear();
      worktrees.clear();
      stashes.clear();
      error = messageOf(e);
      // Read again so a tab whose folder has gone is marked as gone, and says so.
      void tabs.refresh();
    }
  }

  /**
   * Drops everything that meant something only in the repository being left.
   *
   * A commit, the diff opened from it, a half-composed rebase, a scroll position: none of them
   * name anything in the next repository, and leaving them up shows one repository's contents
   * under another's name. The engine state is reloaded per repository anyway; this is the view
   * state that has no owner to reload it.
   */
  function forgetTheLastRepository() {
    selection.clear();
    diff.close();
    grep.close();
    rebase.close();
    merge.close();
    actions.clear();
    menu = null;
    showRemotes = null;
    showActivity = false;
    showRecover = false;
    // Everything the panels show belongs to the repository being left. Left up, it is another
    // repository's branches and another repository's changes under the new one's name — and it
    // is what the loading screen exists to replace.
    //
    // The rows go with them, and so does what was read about the repository itself. Both were
    // replaced only once the new repository had been read, and on a kernel-sized one that read
    // is long enough to stand and look at: the tab and the crumb said rpi-linux while the
    // list, the lanes, the branch and "1,482,171 commits" were still the repository just left.
    // The loading screen asks whether there is a frame, so leaving one up is also what kept it
    // from appearing.
    info = null;
    journal = { undo: null, redo: null };
    graph.clear();
    stashes.clear();
    refs.clear();
    scope.clear();
    worktree.clear();
    worktrees.clear();
    // The panels and bars beside the graph, each of which acts on the repository it read:
    // left up, the remotes listed were another repository's to prune and the bisect bar's
    // verdicts landed on this one.
    remotes.clear();
    hosting.clear();
    bisect.clear();
    lfs.clear();
    tools.clear();
    repoConfig.clear();
    showSubmodule = null;
    submoduleAt = null;
    submoduleKey = null;
    showNewSubmodule = false;
    showWip = false;
    scrollTop = 0;
    if (scroller) scroller.scrollTop = 0;
    // The lane column's fitted width belongs to the graph it was fitted to.
    panes.refit();
  }

  /**
   * Restores the session, then opens whatever it was left on.
   *
   * CORAL_REPO still wins when set, so the app can be pointed at a repository for
   * benchmarking without disturbing the saved tabs.
   */
  async function start() {
    await tabs.refresh();
    const requested = await initialRepo();
    // `.` means nothing was asked for. Opening it would open whatever directory the process
    // happens to have been launched from, which on a packaged application is somebody's home
    // or the root of the disk; the start page is the honest answer to "nothing yet".
    if (requested !== '.') await tabs.open(requested);
    // The effect below loads whatever ends up active; loading here as well would walk the
    // graph twice on launch, which on a large repository is two five-second walks.
  }
  void start();
  void profiles.load();

  /**
   * What the gear in the title strip offers: settings, and the theme.
   *
   * The theme is named here rather than drawn as a sun or a moon, and the choice in force is
   * ticked, including following the desktop, which a single switch could never show.
   */
  function settingsMenu(event: MouseEvent) {
    event.preventDefault();
    event.stopPropagation();
    const box = (event.currentTarget as HTMLElement).getBoundingClientRect();
    const themed = (choice: ThemeChoice, label: string): MenuItem => ({
      kind: 'item',
      label,
      checked: theme.choice === choice,
      run: () => theme.set(choice),
    });
    menu = {
      x: box.right,
      y: box.bottom + 4,
      items: [
        { kind: 'item', label: 'Settings…', hint: 'Ctrl ,', disabled: underDialog(), run: () => openPreferences() },
        { kind: 'separator' },
        themed('light', 'Light theme'),
        themed('dark', 'Dark theme'),
        themed('system', 'Follow the desktop'),
      ],
    };
  }

  /**
   * The menu on the profile chip: every profile, then the way to manage them.
   *
   * Built here rather than inside the chip so it goes through the window's own `Menu`, which
   * already dismisses on an outside click and already knows to stay inside the window.
   */
  function profileMenu(event: MouseEvent) {
    event.preventDefault();
    event.stopPropagation();
    const box = (event.currentTarget as HTMLElement).getBoundingClientRect();
    menu = {
      x: box.left,
      y: box.bottom + 4,
      items: [
        ...profiles.all.map((profile): MenuItem => ({
          kind: 'item',
          label: profile.name,
          // The colour is how a profile is recognised in the chip above this menu and in the
          // settings list; the one place it was missing was the list you choose from.
          swatch: laneColour(profile.colour),
          hint: profile.id === profiles.currentId ? 'current' : undefined,
          disabled: profile.id === profiles.currentId,
          run: () => void changeProfile(profile.id),
        })),
        { kind: 'separator' },
        { kind: 'item', label: 'Manage profiles…', disabled: underDialog(), run: () => openPreferences('profiles') },
      ],
    };
  }

  /**
   * Changes profile, and rebuilds the window around the workspace that comes with it.
   *
   * Order matters throughout. The outgoing repository is put away before the incoming tabs
   * arrive, or the graph, the sidebar and the watcher are left pointed at a tab that has just
   * closed. `loadedPath` is then cleared rather than left: it is what the effect below
   * compares against, so two profiles whose active repository is the same path would otherwise
   * switch the tabs and never load anything.
   */
  async function changeProfile(id: string) {
    if (id === profiles.currentId) return;
    const answer = await profiles.switchTo(id);
    if (answer === null) {
      toasts.push('error', profiles.error ?? 'Could not change profile');
      return;
    }
    adoptWorkspace(answer.session);
  }

  /** Removes a profile, after asking: it closes everything that profile had open. */
  async function removeProfile(id: string) {
    const doomed = profiles.all.find((p) => p.id === id);
    if (!doomed) return;
    const yes = await confirmThat(
      `Remove the ${doomed.name} profile?`,
      'Its open tabs and its recent repositories are forgotten. The repositories themselves ' +
        'are not touched.',
    );
    if (!yes) return;
    const before = profiles.currentId;
    const answer = await profiles.remove(id);
    if (answer === null) {
      toasts.push('error', profiles.error ?? 'Could not remove the profile');
      return;
    }
    // Only a removal of the profile in use moves to another. Another one removed changes
    // nothing on screen, and taken up again regardless, the repository in front was put away
    // with a push in it still waiting to ask about its refusal.
    if (profiles.currentId !== before) adoptWorkspace(answer.session);
  }

  /**
   * Puts the repository in front away with nothing to take its place, as when the last tab
   * closes or another profile is taken up. Nothing is in front from here on, so whatever was
   * waiting on it answers to no one: left in front, a pull's question, a sheet still being
   * read and Recover left up acted on the closed repository from over the start page.
   */
  function putTheRepositoryAway() {
    visits += 1;
    front.set('');
    leaveTheRepository();
    forgetTheLastRepository();
    signing.clear();
    ssh.clear();
    graph.forget();
    info = null;
    identity = null;
    loadedPath = '';
  }

  /** Puts the current repository away and takes up whatever the incoming profile had open. */
  function adoptWorkspace(session: Session) {
    // Nothing is in front until the incoming profile's tab is read, so a load of the outgoing
    // repository still walking cannot fill the incoming one's panels when it ends. The effect
    // below only puts the last repository away when there was one; with the path cleared here
    // it never sees one, and a question asked about it would be answered there.
    putTheRepositoryAway();
    terminal.open = false;
    // Each profile numbers its tabs from 1: kept, the incoming profile's tab 1 held what the
    // outgoing one's had shown, and closing a repository's only tab put nothing away.
    shownBy = new Map();
    tabs.session = session;
    startPage.form = 'none';
    showStart = session.tabs.length === 0;
  }

  /** Writes the current profile's identity into the repository on screen. */
  async function applyProfileHere() {
    if (loadedPath === '') return;
    if (await profiles.applyHere(loadedPath)) {
      identity = await repoIdentity(loadedPath).catch(() => null);
      toasts.push('ok', `${profiles.current.name} applied to this repository`);
    } else {
      toasts.push('error', profiles.error ?? 'Could not apply the profile');
    }
  }

  // Whether to offer a draft is a setting of the app's, read once; the pane changes it in place.
  $effect(() => {
    void assist.load();
  });

  // The Start page asks every tab's host what is open each time it is shown, which is when
  // somebody is choosing what to work on next; nothing waits on the answer.
  $effect(() => {
    if (showStart && tabs.session.tabs.length > 0) void openRequests.load();
  });

  // The window's language, and the document's, which is what screen readers and the
  // spelling check in a text box go by.
  $effect(() => {
    locale.language = resolveLanguage(views.current.language, navigator.languages ?? []);
    document.documentElement.lang = locale.language;
  });

  // The window's scale, applied whenever it changes and once at start, since the webview
  // starts at its own and knows nothing of the stored one.
  $effect(() => {
    void setZoom(views.current.zoom);
  });

  // A repository is put away when the last tab to have shown it closes, as one is with the
  // window's last tab: its count moves, so a wait begun there asks nothing once it is opened
  // again. Stepping into a submodule and back in the same tab puts nothing away: counted by what
  // tabs showed at the moment, a push's refusal there lost its question.
  $effect(() => {
    const now = new Map<number, Set<string>>();
    for (const tab of tabs.session.tabs) {
      const seen = new Set(shownBy.get(tab.id));
      seen.add(tab.path);
      seen.add(TabsState.workingPath(tab));
      now.set(tab.id, seen);
    }
    // Each by the path git names it by too, which a wait asks with: a tab opened through a link
    // or on its `.git` folder closed beside another, and the repository reopened, still had
    // its push's refusal asked and forced.
    const named = (seen: Set<string>) => [...seen].flatMap((p) => [p, foundAt.get(p) ?? p]);
    const still = new Set([...now.values()].flatMap(named));
    const gone = new Set<string>();
    for (const [id, seen] of shownBy) {
      if (now.has(id)) continue;
      for (const path of named(seen)) if (!still.has(path)) gone.add(path);
    }
    const held = new Set([...now.values()].flatMap((seen) => [...seen]));
    closedAway.kept(held);
    const unknown = [...held].filter((p) => !foundAt.has(p));
    for (const path of gone) closedAway.lost(path, unknown);
    if (gone.size > 0) for (const tab of unknown) void locate(tab);
    shownBy = now;
  });

  // What a tab not yet shown holds, asked of the engine once a repository's going waits on it:
  // left until the user happened to show it, the repository read as still open, and a push
  // there asked its question over another tab and ran again; a tab on a folder gone never
  // answered at all.
  const locating = new Set<string>();
  async function locate(tab: string) {
    if (locating.has(tab)) return;
    locating.add(tab);
    try {
      const at = (await open(tab)).path;
      foundAt.set(tab, at);
      closedAway.found(tab, at);
    } catch {
      closedAway.found(tab, null);
    } finally {
      locating.delete(tab);
    }
  }

  // Switching tabs loads that repository, and closing the last one puts it away; nothing else
  // in the shell needs to know.
  let loadedPath = $state('');
  $effect(() => {
    // What the tab is showing, which is the submodule when one is open inside it.
    const path = tabs.workingPath;
    if (path && path !== loadedPath) {
      if (loadedPath !== '') untrack(leaveTheRepository);
      loadedPath = path;
      void load(path);
    } else if (tabs.session.tabs.length === 0 && loadedPath !== '') {
      untrack(putTheRepositoryAway);
    }
  });

  /**
   * Puts away what was open about the repository being left: a question, and the panels
   * about it. Each acts on whichever repository is in front when it is answered, so one left
   * up over another tab — chosen from the keyboard under a question, or with the mouse beside
   * a sheet — went on to delete, reset or check out there what had been asked about here.
   */
  function leaveTheRepository() {
    question?.answer(null, '');
    choosing = null;
    filterWanted = false;
    revealSection = null;
    commitDraft.caretTaken();
    menu = null;
    showRemotes = null;
    showSubmodule = null;
    showNewSubmodule = false;
    showRecover = false;
    showHostAccount = false;
    cleanup = null;
    reviewing = null;
    proposing = null;
    rebase.close();
  }

  /**
   * Keeps the settings page on the repository the tab strip is showing.
   *
   * Two of its four panes are about one repository, and they were read once, when the page was
   * opened. Clicking a tab with settings up therefore left the previous repository's ssh key
   * and signing configuration on screen underneath the new tab, with nothing on the page
   * saying which of the two it was describing. None over the start page, which shows no
   * repository: with the last tab closed, it read the one that tab had shown.
   */
  $effect(() => {
    if (!showPrefs || loadedPath === '' || onStart) return;
    const path = loadedPath;
    void signing.load(path);
    void ssh.load(path);
    void repoConfig.load(path);
    void tools.load(path);
    // Read here rather than when a repository opens: it is only ever shown on this page, and
    // it is two git invocations nobody waiting for a graph should pay for.
    void repoIdentity(path)
      .then((read) => {
        if (front.admits(path)) identity = read;
      })
      .catch(() => {
        if (front.admits(path)) identity = null;
      });
  });

  /**
   * Moves the selection to whatever HEAD now points at.
   *
   * Checking a branch out and leaving the view where it was is the commonest way to end up
   * reading the wrong branch's commits: the row that is selected still belongs to the branch
   * that was just left. This follows the checkout, whether it was made here or in the terminal.
   */
  async function focusHead() {
    if (!info) return;
    if (info.head.kind === 'detached') {
      // No ref names it, so the row has to be looked up by object id. Picking some branch
      // instead — which is what this used to do — moved the view to a commit that was not the
      // one just checked out.
      const { path, head } = info;
      const row = await graphRowOf(path, head.oid).catch(() => null);
      // Another tab may be in front by now, whose graph that row number means nothing in.
      if (row !== null && inFront(path)) await revealAt(row, head.oid);
      return;
    }
    const name = info.head.name;
    const target = refs.groups.local.find((r) => r.short === name);
    if (target?.row === undefined || target.row === null) return;
    await reveal(target.row);
  }

  /**
   * Reacts to the repository changing on disk.
   *
   * Reloads only what the change touched: rewalking 1.4M commits because a build wrote an
   * object file would freeze the window for five seconds, repeatedly. A ref change is the one
   * that can move HEAD, so it is the one that also moves the selection.
   */
  let heldChange = $state.raw<RepoChanged | null>(null);
  $effect(() => {
    if (heldChange === null || actions.busy || worktree.busy || merge.busy) return;
    const change = heldChange;
    heldChange = null;
    void repoChanged(change);
  });

  async function repoChanged(change: RepoChanged) {
    if (!info) return;
    // Every kind of busy, not only an action. Reloading reads the status, which refreshes the
    // index and takes its lock, and staging a hunk or continuing a merge is a write holding
    // that same lock: the two collided and the user's write failed with a lock-file error for
    // something a background refresh did. The engine waits such a lock out now; this keeps the
    // window from starting the fight in the first place. What changed is kept for afterwards:
    // dropped, an edit saved during a status read never reached the window.
    if (actions.busy || worktree.busy || merge.busy) {
      heldChange = heldFor(heldChange, change);
      return;
    }
    const path = info.path;
    const wasHead = headMark;

    if (change.index || change.worktree) {
      await worktree.load(path);
      if (!inFront(path)) return;
      // A submodule cloned or emptied from a terminal, or a `.gitmodules` edited by hand, is a
      // change to the files and moves no ref; without this the window went on saying a
      // submodule had no working copy after one had been made.
      void refs.loadSubmodules(path);
      // The diff on screen is of a file in that working tree, and a diff of what a file used
      // to say is worse than no diff at all.
      await reloadDiff(path);
      if (!inFront(path)) return;
    }
    if (change.ops) await Promise.all([merge.load(path), bisect.load(path)]);
    if (!change.refs && !change.graph) return;
    if (!inFront(path)) return;

    const opened = await open(path).catch(() => null);
    if (!inFront(path)) return;
    if (opened) info = opened;
    // Before the walk, and awaited, unlike on open. A ref change is how a soloed branch stops
    // existing — deleted from a terminal, or by another client — and the engine walks by the
    // name it was given. Reading the scope is what prunes a name the repository no longer has,
    // so doing it after the walk left an empty graph under a banner naming a branch that had
    // just been deleted, with the walk already done against the dead name.
    if (change.refs) await scope.load(path);
    if (!inFront(path)) return;
    // The walk first, then the things that are placed on it. Refs and stashes are resolved to
    // the row they sit on by the graph store, so loading them against the previous walk left
    // anything new — a stash above all, whose commit no branch reaches — with no row and a row
    // is what makes it clickable. Switching tabs appeared to fix it because that path has
    // always been in this order.
    if (change.refs || change.graph) {
      // As above: a ref that moved outside the window means the rows mean something else.
      graph.forget();
      await graph.open(path);
      if (!inFront(path)) return;
    }
    await refs.load(path);
    await stashes.load(path);
    if (!inFront(path)) return;
    // A working tree is added and removed under .git, so the watcher is what notices one
    // appearing or going away.
    void worktrees.load(path);
    // Only when it actually moved: following HEAD on every commit would drag the view away
    // from whatever the user was reading.
    if (headMark !== wasHead) await focusHead();
  }

  /**
   * True when the worktree could not be watched, so file changes will not arrive on their own.
   *
   * On Linux inotify has a per-user watch limit that a tree the size of the kernel exhausts.
   * The engine reports that rather than going quietly stale, and the window has to do something
   * with the answer: say so once, and refresh when the window is looked at again.
   */
  let watchIsPartial = $state(false);

  /**
   * Fetches the repository in front of you because the timer said so.
   *
   * Nothing a reload needs is done here: the fetch writes under `refs/remotes`, the watcher
   * sees that, and `repoChanged` reloads what it always reloads for a fetch run from a
   * terminal. A repository with no remote has nothing to fetch, and one already talking to
   * its server is left to finish.
   */
  async function fetchInBackground(path: string): Promise<void> {
    if (info?.path !== path || remotes.list.length === 0) return;
    if (transfer.running.some((t) => t.key === path)) return;
    try {
      const done = await actions.quietly(path, { kind: 'fetch', remote: null, background: true });
      if (done !== null) {
        autoFetch.settled(null);
        if (info?.path === path) void lfs.load(path);
      }
    } catch (e) {
      // Stopped from the bar is somebody's decision, not a failure to report back to them.
      if (codeOf(e) === 'cancelled') return;
      const why = messageOf(e);
      if (autoFetch.settled(why) && !actions.busy) {
        actions.report = { text: `Could not fetch in the background: ${why}`, tone: 'warn', what: null };
      }
    }
  }

  // The timer follows the tab in front of you, and that repository's own interval with it.
  $effect(() => {
    const path = loadedPath;
    autoFetch.follow(path === '' ? null : path, fetchInBackground);
  });
  $effect(() => {
    const own = repoConfig.config?.autoFetch ?? null;
    autoFetch.override = repoConfig.path === loadedPath ? own : null;
  });
  $effect(() => () => autoFetch.stop());

  // One watch, following whichever repository the active tab is showing.
  $effect(() => {
    const path = loadedPath;
    if (!path) return;
    void watchRepo(path)
      .then((watching) => {
        watchIsPartial = !watching.complete;
        if (watching.complete) return;
        toasts.push(
          'info',
          'Watching this working tree only partly',
          `${watching.detail ?? 'The system refused to watch it.'}\nCoral will refresh when ` +
            'you come back to the window.',
        );
      })
      .catch(() => {
        // Nothing is watching, so the same fallback applies.
        watchIsPartial = true;
      });
    return () => void unwatchRepo().catch(() => undefined);
  });

  /**
   * Refreshes what a file change would have told us, when nothing is telling us.
   *
   * Status and refs only. Rewalking the graph every time the window is focused would freeze it
   * for seconds on a large repository, and a commit made elsewhere arrives with the next
   * action anyway.
   */
  async function refreshOnFocus() {
    if (!watchIsPartial || !info || actions.busy) return;
    const path = info.path;
    await Promise.all([worktree.load(path), refs.load(path)]);
  }

  $effect(() => {
    const stop = onRepoChanged((change) => void repoChanged(change));
    return () => void stop.then((off) => off());
  });

  // Subscribed for the life of the window rather than per operation: a clone is started on the
  // start page and a fetch from the toolbar, and both report through the same channel.
  $effect(() => {
    const stop = onTransfer((report) => transfer.take(report));
    return () => void stop.then((off) => off());
  });

  /**
   * The start page, which is what a new tab is.
   *
   * It used to be a directory picker, which is fine when the repository is already on the
   * machine and no help at all when it is not. Opening, cloning and creating are the three
   * ways to arrive at one, and this is where they are.
   */
  function openAnother() {
    showStart = true;
  }

  /*
   * The page reads what it shows when it appears, whether it was asked for or is simply what
   * is left when nothing is open.
   */
  $effect(() => {
    if (showStart || tabs.session.tabs.length === 0) {
      void startPage.load();
      // The clone form offers a key, and the keys are on this machine rather than in any
      // repository, so there may be none open to have read them already.
      void ssh.loadKeys();
      void ssh.loadApp();
    }
  });

  /**
   * What opens a repository being cloned or created: in a tab, unless another profile has been
   * taken up by the time it is done. The repository has this one's identity and key, and opened
   * under the other it joined that one's tabs and recent list.
   */
  function opener(made: 'cloned' | 'created'): (path: string, notes?: string) => void {
    const under = profiles.currentId;
    const name = profiles.current.name;
    return (path, notes) => {
      if (profiles.currentId === under) {
        void openFromStart(path, notes);
        return;
      }
      const title = made === 'cloned' ? 'Cloned, not opened' : 'Created, not opened';
      toasts.push('info', title, `${path} was ${made} under ${name}, with its identity and key. It opens from there.`);
    };
  }

  /** Opens a repository from the start page, and puts the page away. */
  async function openFromStart(path: string, notes?: string) {
    showStart = false;
    await tabs.open(path);
    // Said after the tab is up rather than on the screen that just went away: a clone can
    // exit 0 and check nothing out, and this is the only word anybody gets about it.
    if (notes !== undefined && notes !== '') {
      toasts.push('warn', 'The clone left something to say', notes);
    }
  }

  /**
   * Shows a submodule inside the tab that declares it.
   *
   * Not a tab of its own. A submodule belongs to the repository that declares it, at the commit
   * that repository records; opening a second tab loses that relationship and leaves two
   * entries in the bar with no way to tell which came from which. The reference shows it as
   * another step in the same tab's breadcrumb, and so does this.
   */
  async function openSubmodule(relative: string) {
    const tab = tabs.active;
    if (!tab) return;
    // One that has never been checked out has nothing to open; the menu offers to fetch it.
    const known = refs.submodules.find((s) => s.path === relative);
    if (known && !known.initialised) {
      await initSubmodules([relative], false);
      return;
    }
    if (tab.submodule === relative) await tabs.leaveSubmodule(tab.id);
    else await tabs.enterSubmodule(tab.id, relative);
  }

  /** The submodules with no working copy, which is what "initialise" is offered for. */
  const absentSubmodules = $derived(
    refs.submodules.filter((s) => !s.initialised).map((s) => s.path),
  );

  /**
   * Initialises or updates the submodules at `paths`, or every one of them when it is empty.
   *
   * `remote` is a different operation, not a variation: without it the working copy moves to
   * the commit the superproject records, with it git fetches the configured branch and moves
   * to its tip — which changes what the superproject will record next.
   *
   * The submodules inside are taken along, as `git clone --recurse-submodules` takes them:
   * a working copy whose own submodules are missing is not one anybody can build. Not with
   * `remote`, though, which would move each nested one off the commit its own superproject
   * records, and nobody asked for that.
   */
  async function initSubmodules(paths: string[], remote: boolean) {
    if (!info) return;
    const what = paths.length === 0
      ? 'every submodule'
      : paths.length === 1 ? (paths[0] ?? '') : `${paths.length} submodules`;
    const initialising = !remote && paths.length > 0 && paths.every((p) => absentSubmodules.includes(p));
    const { choice } = await ask({
      title: remote
        ? `Update ${what} to ${paths.length === 1 ? 'its' : 'their'} branch tip?`
        : initialising ? `Initialise ${what}?` : `Update ${what}?`,
      detail: remote
        ? 'git fetches the configured branch and checks out its tip. That is a change the ' +
          'repository will record on the next commit.'
        : initialising
          ? 'Cloned at the commit this repository records, with any submodules inside. This ' +
            'reaches the network.'
          : 'Cloned or moved to the commit this repository records, and so is every submodule ' +
            'inside. This reaches the network.',
      asksText: false,
      placeholder: '',
      initial: '',
      choices: [{ id: 'go', label: initialising ? 'Initialise' : 'Update', primary: true }],
    });
    if (choice === null) return;
    await act({ kind: 'submoduleInit', paths, recursive: !remote, remote });
    await refs.load(info.path);
    await refreshSubmodule();
  }

  /** What the dots on the Submodules section offer, and what a right-click on its header does. */
  function submodulesMenu(event: MouseEvent) {
    event.preventDefault();
    event.stopPropagation();
    const at = event.currentTarget instanceof HTMLElement
      ? event.currentTarget.getBoundingClientRect()
      : null;
    menu = {
      x: at && event.type === 'click' ? at.right : event.clientX,
      y: at && event.type === 'click' ? at.bottom + 2 : event.clientY,
      items: [
        { kind: 'item', label: 'Add a submodule…', run: () => openNewSubmodule() },
        { kind: 'separator' },
        {
          kind: 'item',
          label: absentSubmodules.length === 0
            ? 'Initialise submodules'
            : `Initialise ${absentSubmodules.length === 1 ? 'the one' : `the ${absentSubmodules.length}`} not cloned yet`,
          hint: 'nested ones too',
          disabled: absentSubmodules.length === 0,
          run: () => void initSubmodules(absentSubmodules, false),
        },
        {
          kind: 'item',
          label: 'Update every submodule',
          hint: 'to the recorded commits',
          disabled: refs.submodules.length === 0,
          run: () => void initSubmodules([], false),
        },
      ],
    };
  }

  function openNewSubmodule() {
    // A failure left over from something else would read as this form's own.
    failure = null;
    // The keys are on this machine rather than in the repository; see `openSubmodulePanel`.
    void ssh.loadKeys();
    showNewSubmodule = true;
    newSubmoduleForm += 1;
  }

  async function addSubmodule(request: SubmoduleRequest) {
    // Landed once the form was closed and another opened, in another repository or this one,
    // closing it took what was typed there.
    const form = newSubmoduleForm;
    const done = await act({ kind: 'submoduleAdd', ...request });
    // Refused once its form was closed and a submodule's panel opened, its error read as that
    // submodule's, in the line the two share. The toast names what was refused.
    if (form !== newSubmoduleForm || !showNewSubmodule) {
      if (!done) failure = null;
    } else if (done) {
      showNewSubmodule = false;
    }
  }

  /**
   * What the dots beside a submodule offer, and what a right-click on its row does.
   *
   * The row itself is not a control. Opening a submodule is one of four things that can be
   * done with it, and making it the one a click performs leaves the other three hidden.
   */
  function submoduleMenu(event: MouseEvent, submodule: Submodule) {
    event.preventDefault();
    event.stopPropagation();
    const at = event.currentTarget instanceof HTMLElement
      ? event.currentTarget.getBoundingClientRect()
      : null;
    menu = {
      x: at && event.type === 'click' ? at.right : event.clientX,
      y: at && event.type === 'click' ? at.bottom + 2 : event.clientY,
      items: [
        {
          kind: 'item',
          label: 'Edit this submodule…',
          run: () => void openSubmodulePanel(submodule),
        },
        {
          kind: 'item',
          label: 'Choose an ssh key…',
          run: () => void openSubmodulePanel(submodule, true),
        },
        // One with no working copy has nothing to open and nothing to update: what it needs
        // is cloning, so that is what it is offered, in so many words.
        ...(submodule.initialised
          ? ([
              {
                kind: 'item',
                label: 'Open this submodule',
                run: () => void openSubmodule(submodule.path),
              },
              {
                kind: 'submenu',
                label: 'Update this submodule',
                items: [
                  {
                    kind: 'item',
                    label: 'To the commit this repository records',
                    run: () => void initSubmodules([submodule.path], false),
                  },
                  {
                    kind: 'item',
                    label: 'To the tip of its branch',
                    run: () => void initSubmodules([submodule.path], true),
                  },
                ],
              },
            ] satisfies MenuItem[])
          : ([
              {
                kind: 'item',
                label: 'Initialise this submodule',
                hint: 'nested ones too',
                run: () => void initSubmodules([submodule.path], false),
              },
            ] satisfies MenuItem[])),
        { kind: 'separator' },
        {
          kind: 'item',
          label: 'Copy its URL',
          disabled: submodule.url === '',
          run: () => void copyUrl(submodule.url),
        },
        {
          kind: 'item',
          label: 'Delete this submodule',
          danger: true,
          // Opened as any panel is, so a deletion under way elsewhere knows it for another's.
          run: () => {
            void openSubmodulePanel(submodule);
            void removeSubmodule();
          },
        },
      ],
    };
  }

  async function copyUrl(url: string) {
    if (await copyText(url)) toasts.push('ok', 'Copied', url);
    else toasts.push('error', 'Could not reach the clipboard');
  }

  /**
   * What the dots beside a working tree offer, and what a right-click on its row does.
   *
   * Opening one is a tab of its own, not a view inside this one: a linked working tree is a
   * separate checkout with its own HEAD and its own uncommitted changes, and showing it under
   * this tab's name would say those belong to this checkout.
   */
  function worktreeMenu(event: MouseEvent, tree: Worktree) {
    event.preventDefault();
    event.stopPropagation();
    const at = event.currentTarget instanceof HTMLElement
      ? event.currentTarget.getBoundingClientRect()
      : null;
    menu = {
      x: at && event.type === 'click' ? at.right : event.clientX,
      y: at && event.type === 'click' ? at.bottom + 2 : event.clientY,
      items: [
        {
          kind: 'item',
          label: 'Open it in a tab',
          run: () => void tabs.open(tree.path),
        },
        {
          kind: 'item',
          label: 'Copy its path',
          run: () => void copyUrl(tree.path),
        },
        // The main tree is listed only from a tab on a linked one, and git will not remove it.
        ...(tree.main ? [] : removeWorktreeItems(tree)),
      ],
    };
  }

  function removeWorktreeItems(tree: Worktree): MenuItem[] {
    return [
      { kind: 'separator' },
      {
        kind: 'item',
        label: 'Remove this working tree…',
        danger: true,
        // git refuses while another process holds it, and saying so here beats letting the
        // refusal come back as a git error under a button that looked available.
        disabled: tree.locked,
        hint: tree.locked ? 'git is using it' : undefined,
        run: () => void removeWorktree(tree),
      },
    ];
  }

  /**
   * What a right-click on a pull or merge request offers.
   *
   * Checking one out fetches its tip by the name the host keeps it under, so it works for a
   * request from a fork as well as for one from a branch of this repository.
   */
  function pullRequestMenu(event: MouseEvent, pr: PullRequest) {
    event.preventDefault();
    event.stopPropagation();
    menu = {
      x: event.clientX,
      y: event.clientY,
      items: [
        {
          kind: 'item',
          label: `Check out ${quoteRequest(hosting.view?.host?.kind, pr.number)} locally`,
          run: () => void act({ kind: 'checkoutProposal', number: pr.number }),
        },
        {
          kind: 'item',
          label: 'Read the review…',
          hint: 'comment, approve',
          run: () => {
            reviewing = pr;
            if (info) void review.load(info.path, pr.number);
          },
        },
        { kind: 'separator' },
        {
          kind: 'item',
          label: 'Open it in the browser',
          run: () => void openInBrowser(pr.webUrl),
        },
        {
          kind: 'item',
          label: 'Copy its link',
          run: () => void copyUrl(pr.webUrl),
        },
      ],
    };
  }

  /**
   * Takes a working tree away, with the files in it.
   *
   * Asked twice over when it holds changes, because those are the one thing here that exists
   * nowhere else: the commits stay in the repository whatever happens to the tree.
   */
  async function removeWorktree(tree: Worktree) {
    const at = info?.path ?? null;
    if (!info) return;
    const { choice } = await ask({
      title: `Remove the working tree at ${tree.path}?`,
      detail:
        'The directory and everything in it goes. The commits stay in the repository: it is ' +
        'the checkout that is removed, not the history.',
      asksText: false,
      placeholder: '',
      initial: '',
      choices: [{ id: 'go', label: 'Remove it', danger: true }],
    });
    if (choice === null) return;
    const before = new Set(toasts.items.map((t) => t.id));
    let done = await act({ kind: 'worktreeRemove', path: tree.path, force: false }, at);
    // Only git's refusal over changes is worth the second question. Any other failure, a
    // locked tree say, is not something throwing changes away would fix.
    if (!done && /modified or untracked files/u.test(failure ?? '')) {
      // Forcing is a second question rather than a flag on the first.
      const { choice: anyway } = await ask({
        arrived: true,
        title: 'It has changes in it. Remove it anyway?',
        detail:
          'git refused because the working tree holds changes that are recorded nowhere else. ' +
          'Removing it now throws those away and they cannot be recovered.',
        asksText: false,
        placeholder: '',
        initial: '',
        choices: [{ id: 'go', label: 'Throw them away', danger: true }],
      });
      if (anyway === null) return;
      done = await act({ kind: 'worktreeRemove', path: tree.path, force: true }, at);
      // The refusal's notice was answered by the question above, and it is gone now: left up,
      // it went on saying the removal failed beside a list that no longer had the tree in it.
      if (done) {
        for (const t of toasts.items) {
          if (!before.has(t.id) && t.kind === 'error') toasts.dismiss(t.id);
        }
      }
    }
    if (done) {
      // A tab still open on the tree pointed at a folder that no longer existed.
      const gone = tree.path.replace(/\/+$/u, '');
      for (const tab of tabs.session.tabs) {
        if (tab.path.replace(/\/+$/u, '') === gone) await tabs.close(tab.id);
      }
    }
    await worktrees.load(info.path);
  }

  /** Opens the submodule panel and reads the commit it is pinned at and the key it uses. */
  async function openSubmodulePanel(submodule: Submodule, onKey = false) {
    submodulePanel += 1;
    showSubmodule = submodule;
    submoduleAt = null;
    submoduleKey = null;
    submoduleOnKey = onKey;
    failure = null;
    // The keys are on this machine rather than in the repository, so nothing has read them
    // unless a settings pane has been opened.
    void ssh.loadKeys();
    void ssh.loadApp();
    await refreshSubmodule();
  }

  async function refreshSubmodule() {
    const at = showSubmodule?.path;
    const repo = info?.path;
    if (repo === undefined || at === undefined) return;
    // The panel is holding the submodule as it was read before the action ran, and
    // `initialised` is what decides whether it offers to fetch a working copy or to open one.
    showSubmodule = refs.submodules.find((s) => s.path === at) ?? showSubmodule;
    // Answered once another submodule's panel was open, its key showed there as that one's.
    const panel = submodulePanel;
    const revision = await submoduleRevision(repo, at).catch(() => null);
    if (panel !== submodulePanel) return;
    submoduleAt = revision;
    const key = await submoduleSsh(repo, at).catch(() => null);
    if (panel === submodulePanel) submoduleKey = key;
  }

  async function setSubmoduleUrl(url: string) {
    const at = showSubmodule?.path;
    const repo = info?.path;
    if (repo === undefined || at === undefined) return;
    await act({ kind: 'submoduleSetUrl', path: at, url }, repo);
    if (info?.path !== repo) return;
    await refs.load(repo);
    await refreshSubmodule();
  }

  async function setSubmoduleSshKey(key: string | null) {
    const at = showSubmodule?.path;
    const repo = info?.path;
    if (repo === undefined || at === undefined) return;
    await act({ kind: 'submoduleSetSshKey', path: at, key }, repo);
    if (info?.path !== repo) return;
    await refreshSubmodule();
  }

  async function removeSubmodule() {
    const submodule = showSubmodule;
    const repo = info?.path;
    if (repo === undefined || !submodule) return;
    const { choice } = await ask({
      title: `Delete the submodule ${submodule.path}?`,
      detail:
        'Its working copy, its entry in .gitmodules and its clone under .git/modules all go. ' +
        'Nothing on the server is touched, and the deletion is staged rather than committed.',
      asksText: false,
      placeholder: '',
      initial: '',
      // Not primary, for the reason the hard reset is not: this is forced, so a submodule with
      // work in it loses that work and no copy of it exists anywhere else.
      choices: [{ id: 'go', label: 'Delete it', danger: true }],
    });
    if (choice === null) return;
    const panel = submodulePanel;
    // Forced: a submodule with local edits refuses otherwise, and the user has just been told
    // exactly what is being removed.
    const done = await act({ kind: 'submoduleRemove', path: submodule.path, force: true }, repo);
    if (info?.path !== repo) return;
    // Only the panel it was asked from, while it is up, and once it went: one opened since, its
    // own again or another's, or the add form, went with what was typed in it, and a refusal
    // there read as that one's. The toast names the submodule refused.
    if (panel !== submodulePanel || showSubmodule?.path !== submodule.path) {
      if (!done) failure = null;
    } else if (done) {
      showSubmodule = null;
      submoduleAt = null;
      submoduleKey = null;
    }
    await Promise.all([refs.load(repo), worktree.load(repo)]);
  }

  async function leaveSubmodule() {
    const tab = tabs.active;
    if (tab) await tabs.leaveSubmodule(tab.id);
  }

  /** The two fixed columns as the pane can actually afford to draw them. */
  const columns = $derived(fitColumns(panes.widths, paneWidth));

  /** The window's own width, which is what the side panels have to fit inside. */
  let frameWidth = $state(0);

  /** The two side panels as the window can actually afford to draw them. */
  const panels = $derived(
    fitPanels(
      {
        sidebar: views.current.sidebar === 'open' ? panes.widths.sidebar : 0,
        details: detailsShowing ? panes.widths.details : 0,
      },
      frameWidth,
    ),
  );

  /** Rows currently worth putting in the DOM. Never the whole graph. */
  function windowRows(frame: Frame | null): number[] {
    if (!frame) return [];
    const perScreen = Math.ceil(rowsViewport / metrics.rowHeight);
    const first = firstRowFor(scrollTop, rowsViewport, frame.totalRows, metrics);
    const last = Math.min(frame.totalRows - 1, first + perScreen + 2);
    const out: number[] = [];
    for (let r = first; r <= last; r++) out.push(r);
    return out;
  }


  const rows = $derived(windowRows(graph.frame));

  /*
   * Keep the highlight on the commit it was put on, whatever the walk renumbered.
   *
   * A commit, an amend, a revert, a cherry-pick, a rebase and a reset all rewrite the rows
   * under the reader, and the selection was a row number. After reverting a commit the
   * highlight sat on the row below the one it had marked, describing a different commit from
   * the panel beside it.
   */
  $effect(() => {
    selection.reanchor(graph.frame);
  });

  /**
   * The lanes canvas's height: a pane's worth, or the whole history when that is shorter.
   *
   * A full pane under the WIP row reached that row's height past the end of a short history,
   * so a six-commit graph could scroll, and the scrollbar that stays showed a bar for it. A
   * longer history still needs the overflow: it is what lets the last row clear the WIP row.
   */
  const canvasHeight = $derived(
    Math.min(rowsViewport, spacerHeight(graph.totalRows, metrics, rowsViewport)),
  );

  /**
   * What is known about each row on screen.
   *
   * The engine's map is keyed by object id, because a row is a position in one walk and the
   * walk is replaced whenever the repository moves. This turns it back into rows for the frame
   * in hand, which is the only frame those rows mean anything in.
   *
   * Derived rather than looked up per use, so a row's object id is built once per repaint
   * instead of once for its initials and again for its summary.
   */
  const visibleMeta = $derived.by(() => {
    const frame = graph.frame;
    const meta = graph.meta;
    const found = new Map<number, CommitMeta>();
    if (!frame) return found;
    for (const row of rows) {
      const local = localRow(frame, row);
      if (local === null) continue;
      const entry = meta.get(oidOf(frame, local));
      if (entry) found.set(row, entry);
    }
    return found;
  });

  /**
   * Reading the metadata here rather than inside the canvas keeps the redraw reactive: the
   * identity of this function changes whenever a metadata block lands, which is the signal the
   * canvas repaints on.
   */
  const nodeInitials = $derived.by(() => {
    const meta = visibleMeta;
    return (row: number) => {
      const author = meta.get(row)?.author;
      return author === undefined ? null : initialsOf(author);
    };
  });

  /**
   * What fixes a node's fill.
   *
   * The email, not the display name: the same person commits as "Linus Torvalds" and
   * "torvalds" over a long history, and a node that changes colour partway down the graph
   * defeats the point of colouring it.
   */
  const nodeAuthor = $derived.by(() => {
    const meta = visibleMeta;
    return (row: number) => {
      const entry = meta.get(row);
      if (entry === undefined) return null;
      return entry.email.trim().toLowerCase() || entry.author;
    };
  });

  /** The selected commit's author's picture, for the details panel. */
  const detailPicture = $derived.by(() => {
    void avatars.version;
    return avatars.url(selection.detail?.commit.author.email);
  });

  /** The author's picture for a row, which the canvas draws in place of the initials. */
  const nodePicture = $derived.by(() => {
    const meta = visibleMeta;
    void avatars.version;
    return (row: number) => avatars.bitmap(meta.get(row)?.email);
  });

  // The pictures of the authors on screen, asked for as their rows arrive.
  $effect(() => {
    const emails = [...visibleMeta.values()].map((m) => m.email);
    untrack(() => avatars.want(emails));
  });

  // Only rows that are on screen are worth an object read, or a frame.
  $effect(() => {
    if (rows.length === 0) return;
    const first = rows[0] ?? 0;
    const last = rows[rows.length - 1] ?? first;
    void graph.ensureRows(first, last);
    void graph.loadMetadata(first, rows.length);
  });

  function laneGap(row: number): number {
    return bandWidth(graph.frame, row, columns.graph, metrics, rows);
  }

  /**
   * How wide the lane column has to be for the lanes on screen.
   *
   * A shipped width cannot be right for both a linear repository and a merge-heavy one, and
   * the corridor of empty pixels the wide setting left between a commit's node and its message
   * is what made the two read as unrelated.
   */
  const laneFit = $derived(columnWidth(graph.frame, rows, paneWidth, metrics));

  /*
   * Whether the column was last fitted to provisional rows. Commit-time order tangles commits
   * that share a timestamp into lanes the real walk does not have, and the column only grows:
   * a twelve-commit straight line made in one second kept a three-lane column for good, with
   * the messages pushed away from the one lane it drew.
   */
  let fittedToProvisional = false;
  /*
   * Applied untracked, because `fitGraph` reads the width before deciding to widen it: tracked,
   * the effect would depend on the very state it writes and re-run itself until Svelte gave up,
   * which shows as a window that renders nothing at all.
   */
  $effect(() => {
    const px = laneFit;
    const provisional = graph.provisional;
    untrack(() => {
      if (fittedToProvisional && !provisional) panes.refit();
      fittedToProvisional = provisional;
      if (px > 0) panes.fitGraph(px);
    });
  });

  function laneOf(row: number): number {
    return laneToken(graph.frame, row);
  }

  const refChars = $derived(pillChars(columns.refs));

  /** Whether the column is wide enough for a name to survive being clipped to fit. */
  const namedPills = $derived(pillNamed(columns.refs));

  /**
   * Which host a tracking branch's remote belongs to.
   *
   * From the remote's URL, not from its name: a remote called `origin` says nothing about who
   * serves it, and a repository can have one on each host.
   */
  function hostFor(short: string): HostMarkKind {
    const remote = remoteOf(short);
    const url = remotes.list.find((r) => r.name === remote)?.fetchUrl ?? '';
    return url === '' ? 'other' : hostOf(url);
  }

</script>

<svelte:window onkeydown={onKey} onfocus={() => void refreshOnFocus()} oncontextmenu={platformMenu} />

<Border active={!decorated} />

<main>
  <!--
    One strip where there were three: the desktop's title bar, Coral's own header and the tab
    strip each carried a row, and between them they took a hundred and twenty pixels off the
    top of the graph to say the window was called Coral. The tabs are the title bar now, the
    way a browser does it, and everything the header held sits along them.
  -->
  <TitleStrip
    {tabs}
    newTab={onStart}
    profile={profiles.current}
    provisional={graph.provisional}
    {decorated}
    {maximised}
    onDrag={stripDrag}
    onDoubleClick={stripDoubleClick}
    onMenu={stripMenu}
    onOpenTab={() => {
      // As Ctrl+T, nothing under a dialog: the start page takes the place of the body the
      // dialog is in, and a request form came back empty.
      if (!underDialog()) openAnother();
    }}
    onCloseNew={() => (showStart = false)}
    onPickTab={() => (showStart = false)}
    onAsk={askText}
    onProfileMenu={profileMenu}
    onSettings={settingsMenu}
    onMinimise={() => void minimise()}
    onMaximise={() => void toggleMaximise()}
    onClose={() => void shut()}
  />

  <!-- Its Undo, Fetch and Push act on the repository: over the start page left when the last
       tab closes, that is one no tab shows. -->
  {#if info && !onStart}
    {#if views.current.toolbar}
    <Toolbar
      repo={TabsState.title(tabs.active ?? { id: 0, path: info.path, submodule: null, group: null, missing: false })}
      path={info.path}
      submodule={tabs.active?.submodule ?? null}
      branch={headName ?? 'detached'}
      busy={worktree.busy || actions.busy}
      comparing={selection.pair !== null || selection.against !== null}
      terminalOpen={terminal.open}
      leftPanel={views.current.sidebar}
      stashes={stashes.list.length}
      dirty={worktree.dirty}
      unborn={info?.head.kind === 'unborn'}
      remoteless={remotes.read && remotes.error === null && remotes.list.length === 0}
      {journal}
      rightPanel={views.current.details}
      rightPanelUsable={!merge.inProgress}
      onAction={toolbarAction}
      onLeaveSubmodule={() => void leaveSubmodule()}
      onPullMenu={pullMenu}
      onPushMenu={pushMenu}
    />
    {/if}
  {/if}

  <!-- Above the panes rather than over them: a fetch of anything large is a long wait, and a
       panel that covers what somebody was reading to tell them to wait is worse than one. -->
  <Transfer {transfer} />

  <!-- Both belong to the repository in the tab, and the start page is not showing it: a page
       offering repositories to open under "not a git repository" reads as a complaint about
       the list. -->
  {#if !onStart}
    {#if graph.transportWarning}
      <p class="banner">{graph.transportWarning}</p>
    {/if}
    {#if error && !gone}
      <p class="banner error">{error}</p>
    {:else if graph.error}
      <p class="banner error">{graph.error}</p>
    {/if}
  {/if}

  <!--
    Preferences and the log sit outside the branch that needs a loaded graph. They were inside
    it, which meant that a machine whose git is too old for Coral to open anything could not
    reach the page that exists to point Coral at a different git — nor the log that would have
    said why.
  -->
  <!-- Preferences is handed the path its panes were loaded with rather than the one the
       window has finished opening: the two differ while a tab switch is in flight, and the
       page has to name what it is actually showing. -->
  {#if showPrefs}
    <div class="screen">
    <Preferences
      {updates}
      {autoFetch}
      {avatars}
      {signing}
      {ssh}
      {repoConfig}
      {tools}
      {assist}
      {experimental}
      {profiles}
      {theme}
      {views}
      {identity}
      pane={prefsPane}
      repository={loadedPath === '' || onStart ? null : loadedPath}
      hasRepository={info !== null && !onStart}
      onPickGit={() => void chooseGitProgram()}
      onSwitchProfile={(id) => void changeProfile(id)}
      onDeleteProfile={(id) => void removeProfile(id)}
      onApplyProfileHere={() => void applyProfileHere()}
      onClose={() => (showPrefs = false)}
      onCopied={(ok, what) =>
        ok
          ? toasts.push('ok', `Copied the ${what}`)
          : toasts.push('error', `Could not copy the ${what}`)}
    />
    </div>
  {/if}
  {#if showActivity}
    <div class="screen">
      <Activity {activity} onClose={() => (showActivity = false)} />
    </div>
  {/if}
  {#if showRecover}
    <div class="screen">
      <Recover
        {reflog}
        onBranch={(oid) => recoverBy(() => keepAt(oid))}
        onCheckout={(oid) => recoverBy(() => act({ kind: 'checkout', rev: oid }))}
        onClose={() => (showRecover = false)}
      />
    </div>
  {/if}

  <!-- Around whatever takes the window's middle, rather than only around the graph, so the
       terminal beside it is not unmounted when the graph makes way for another screen. -->
  <div
    class="workspace"
    class:bare={!graphUp}
    class:beside={showTerminal && terminal.dock === 'right'}
  >
  <!--
    Shown when asked for, and whenever there is nothing else to show. It takes the place of the
    workspace rather than covering the window, so the tab bar it was reached from is still
    there — and a window with no repository in it is no longer an empty grey rectangle that
    says nothing about what to do next.
  -->
  {#if onStart}
    <Start
      start={startPage}
      requests={tabs.session.tabs.length === 0 ? null : openRequests}
      onOpenRequest={(url) => void openInBrowser(url)}
      sshKeys={ssh.keys}
      defaultSshKey={keyOf(profiles.current.settings.ssh) ?? ''}
      profile={profiles.currentId}
      unsetSshKey={everyRepository(ssh.app)}
      onChooseSshKey={() => ssh.chooseFile()}
      onOpen={(path, notes) => void openFromStart(path, notes)}
      onBegun={opener}
      onPickDirectory={pickDirectory}
      onConfirm={confirmThat}
      onClose={tabs.session.tabs.length === 0 ? null : () => (showStart = false)}
    />
  <!--
    Anything with a repository open and no rows yet, not only the moment the walk is running:
    between the session loading and the walk starting there is a beat where none of the other
    branches matched and the body was empty, and that beat is the first thing the window shows.

    Both errors have to be excluded, not just the graph's. A repository that could not be
    opened never reaches the walk, so the graph has no error to report — and a screen that says
    "reading the repository" under a banner explaining that it could not be read is a window
    that has hung, whatever it is really doing.
  -->
  {:else if gone && tabs.active}
    <Gone
      name={TabsState.title(tabs.active)}
      path={tabs.active.path}
      onRetry={() => void lookAgain()}
      onClose={() => tabs.active && void tabs.close(tabs.active.id)}
    />
  {:else if !graph.frame && graph.error === null && error === null}
    <Splash
      repo={loadedPath.split('/').filter(Boolean).at(-1) ?? loadedPath}
      path={loadedPath}
      stage={!info ? 'opening' : graph.provisional ? 'ordering' : 'walking'}
    />
  {:else if graph.frame}
    <div
      class="body"
      bind:clientWidth={frameWidth}
      style:--refs-col="{columns.refs}px"
      style:--graph-col="{columns.graph}px"
      style:--sidebar-w="{panels.sidebar}px"
      style:--details-w="{panels.details}px"
    >
    {#if views.current.sidebar === 'rail'}
      <Rail
        counts={railCounts}
        host={hosting.view?.host?.kind ?? 'other'}
        onOpen={openSidebarAt}
      />
    {/if}
    {#if views.current.sidebar === 'open'}
      <Sidebar
        groups={refs.groups}
        head={headName}
        detachedHead={info?.head.kind === 'detached'
          ? { oid: info.head.oid, row: detachedRow }
          : null}
        stashes={stashes.list}
        submodules={refs.submodules}
        bare={info?.isBare ?? false}
        worktrees={worktrees.others}
        remotes={remotes.list}
        openSubmodule={tabs.active?.submodule ?? null}
        onSelect={reveal}
        onOpenSubmodule={openSubmodule}
        onRemoteMenu={remoteMenu}
        onStashMenu={stashMenu}
        onRefMenu={refMenu}
        onInitAllSubmodules={() => void initSubmodules(absentSubmodules, false)}
        onSubmodulesMenu={submodulesMenu}
        onAddSubmodule={openNewSubmodule}
        onSubmoduleMenu={submoduleMenu}
        onWorktreeMenu={worktreeMenu}
        onDropRef={dropRef}
        pullRequests={hosting.pullRequests}
        checks={hosting.checks}
        onOpenChecks={(pr, found) => void openInBrowser(found.url ?? pr.webUrl)}
        pullRequestLabel={forgeOf(hosting.view?.host?.kind).requests}
        quote={(n) => quoteRequest(hosting.view?.host?.kind, n)}
        focusFilter={filterWanted}
        onFilterFocused={() => (filterWanted = false)}
        reveal={revealSection}
        onRevealed={() => (revealSection = null)}
        collapsed={views.current.collapsed}
        onCollapse={(section, closed) => views.setCollapsed(section, closed)}
        onOpenPullRequest={(pr: PullRequest) => void openInBrowser(pr.webUrl)}
        onPullRequestMenu={pullRequestMenu}
        onCheckoutRef={checkoutPill}
        scope={{ solo: scope.solo, hidden: scope.hidden }}
        onToggleHidden={(r) => void toggleHidden(r)}
        onLeaveSolo={() => void soloRef(null)}
        onShowEverything={() => void showEverything()}
        onSelectRef={(r) => void selectRef(r)}
      />
      <Splitter
        label="Resize the sidebar"
        value={panes.widths.sidebar}
        min={PANE_LIMITS.sidebar.min}
        max={PANE_LIMITS.sidebar.max}
        onresize={(px) => panes.resize('sidebar', px)}
        onreset={() => panes.reset()}
      />
    {/if}
    {#if showSubmodule && info}
      <SubmodulePanel
        submodule={showSubmodule}
        revision={submoduleAt}
        ssh={submoduleKey}
        sshKeys={ssh.keys}
        everyRepository={everyRepository(ssh.app)}
        focusKey={submoduleOnKey}
        busy={actions.busy}
        error={failure}
        onClose={() => (showSubmodule = null)}
        onSetUrl={(url) => void setSubmoduleUrl(url)}
        onSetSshKey={(key) => void setSubmoduleSshKey(key)}
        onOpen={() => {
          const at = showSubmodule?.path;
          showSubmodule = null;
          if (at) void openSubmodule(at);
        }}
        onUpdate={(remote) => {
          const at = showSubmodule?.path;
          if (at) void initSubmodules([at], remote);
        }}
        onRemove={() => void removeSubmodule()}
      />
    {/if}
    {#if showNewSubmodule && info}
      <NewSubmodule
        sshKeys={ssh.keys}
        busy={actions.busy}
        error={failure}
        onClose={() => (showNewSubmodule = false)}
        onAdd={(request) => void addSubmodule(request)}
      />
    {/if}
    {#if reviewing !== null && info}
      <Review
        {review}
        pr={reviewing}
        label={requestWord}
        canRequestChanges={forgeOf(hosting.view?.host?.kind).requestsChanges}
        quoted={quoteRequest(hosting.view?.host?.kind, reviewing.number)}
        onClose={() => (reviewing = null)}
      />
    {/if}
    {#if proposing !== null && info}
      <NewRequest
        repo={info.path}
        source={proposing}
        targets={remoteBranchNames}
        label={requestWord}
        pushTo={unpushedTo(proposing)}
        onPush={async () => {
          const branch = proposing;
          const at = info?.path;
          if (branch === null || at === undefined) return true;
          const visit = visitOf(at);
          // Read again: a push URL added in a terminal since the tab opened is pushed to too,
          // and git filed the branch as pushed once it took the push the host turned away.
          await remotes.load(at);
          if (!inFront(at, visit)) return false;
          const remote = unpushedTo(branch);
          if (remote === null) return true;
          const landed = await act(branchPush(remote, branch, true));
          // Only with its tab in front, whose branches are the ones read: another clone's read
          // as the push landed. A push that landed is its own proof: a shallow or single-branch
          // clone files no remote branch for it, and the form said it was not pushed, every
          // time. One turned away is through only where the remote now has the branch as it is
          // here: a pull answering the refusal fetched the remote's own, which is not this one.
          return inFront(at, visit) && (landed || filedAsPushed(remote, branch));
        }}
        onClose={() => (proposing = null)}
        standing={() => {
          const at = info?.path;
          const visit = visitOf(at);
          return () => inFront(at, visit);
        }}
        onOpened={(made, at) => {
          toasts.push('ok', `${requestWord} opened`, `${quoteRequest(hosting.view?.host?.kind, made.number)} ${made.title}`, at);
          if (inFront(at)) void hosting.load(at);
        }}
      />
    {/if}
    {#if showRemotes && info}
      <Remotes
        {remotes}
        focus={showRemotes.focus}
        onClose={() => (showRemotes = null)}
        onChanged={() => info && void refs.load(info.path)}
      />
    {/if}
    {#if merge.inProgress}
      <!-- A stopped merge or rebase is the only thing that matters until it is settled, so it
           takes the main pane outright rather than sitting behind the graph. -->
      <MergeTool
        {merge}
        mergeTool={tools.merge}
        onMergeTool={(file) => void launched(tools.mergeTool(file), 'merge tool')}
        onDone={reloadAll}
        onRefused={async (message) => needsIdentity(message) && (await sayWhoYouAre())}
        standing={() => {
          const at = info?.path;
          const visit = visitOf(at);
          return () => inFront(at, visit);
        }}
        message={() => commitDraft.edited()}
        onMessageUsed={(words) => commitDraft.clearIfStill(words)}
      />
    {:else if diff.path !== null}
      <DiffView
        {diff}
        {syntax}
        onClose={() => diff.close()}
        onPart={applyPart}
        onEdit={editHunk}
        onShowCommit={(oid) => void showBlamed(oid)}
        onSaveAs={(side, file) => void saveFileAs(side, file)}
      />
    {:else if grep.at !== null}
      <Grep
        {grep}
        onOpen={(match) => grep.at !== null && void diff.openLine(grep.at.repo, grep.at.rev, match.path, match.line)}
        onClose={() => grep.close()}
      />
    {/if}
    <div class="plot" class:hidden={diff.path !== null || merge.inProgress || grep.at !== null}>
      <!-- Above the list it is about, and above the column handles, which run full height. -->
      <BisectBar
        {bisect}
        busy={actions.busy}
        subjectOf={(oid) => graph.meta.get(oid)?.summary ?? null}
        onMark={(verdict) => void act({ kind: 'bisectMark', verdict, rev: null })}
        onEnd={() => void act({ kind: 'bisectReset' })}
        onShow={(oid) => void showCommit(oid)}
      />
      <!--
        The column handles, which used to be the right edge of a header cell. Full height and
        invisible until the pointer is on them: there is no line to draw between the branch
        pills and the nodes they point at without cutting the one thing that ties them
        together, and a rule through the lanes would be worse than none.
      -->
      <div class="handle refs" style:left="var(--refs-col)">
        <Splitter
          label="Resize the branch and tag column"
          value={panes.widths.refs}
          min={PANE_LIMITS.refs.min}
          max={PANE_LIMITS.refs.max}
          onresize={(px) => panes.resize('refs', px)}
          onreset={() => panes.reset()}
        />
      </div>
      <div class="handle graph-col" style:left="calc(var(--refs-col) + var(--graph-col))">
        <Splitter
          label="Resize the graph column"
          value={panes.widths.graph}
          min={PANE_LIMITS.graph.min}
          max={PANE_LIMITS.graph.max}
          onresize={(px) => panes.resize('graph', px)}
          onreset={() => panes.reset()}
        />
      </div>
    <div
      class="graph"
      bind:this={scroller}
      onscroll={(e) => (scrollTop = e.currentTarget.scrollTop)}
      onwheel={wheel}
      bind:clientHeight={viewport}
      bind:clientWidth={paneWidth}
    >
      {#if find.open}
        <!--
          Over the list rather than above it: the bar is transient, and pushing every row down
          by its height moves the commit the reader was looking at just as they open it.
        -->
        <div class="find">
          <input
            bind:this={findField}
            value={find.query}
            oninput={(e) => info && find.type(info.path, e.currentTarget.value)}
            onkeydown={findKey}
            placeholder="Message, author, path or id — code: after: before:"
            aria-label="Find a commit"
          />
          <!--
            The same thing as typing code:, made findable. Its title carries the cost, because
            reading every diff on a history this size is minutes where the other passes are
            seconds.
          -->
          <button
            class="changes"
            class:on={find.readsChanges}
            aria-pressed={find.readsChanges}
            onclick={() => {
              if (!info) return;
              find.type(info.path, inChanges(find.query, !find.readsChanges));
              findField?.focus();
            }}
            title={find.readsChanges
              ? 'Searching what each commit changed. Click to search messages, authors and paths again'
              : 'Search what each commit added or removed instead. Reads every diff, so on a long history it takes minutes'}
          >
            <Icon name="diff" size={13} /> In changes
          </button>
          <span class="tally" aria-live="polite">
            {#if find.searching}
              {find.readsChanges ? 'reading changes…' : 'searching…'}{find.seconds >= 2 ? ` ${find.seconds} s` : ''}
            {:else if find.stopped}
              stopped
            {:else if find.query.trim() === '' || find.error !== null}
              &nbsp;
            {:else if find.matches.length === 0}
              no matches
            {:else}
              {find.at + 1} of {find.matches.length}
            {/if}
          </span>
          <button
            onclick={() => void stepFind(-1)}
            disabled={find.matches.length === 0}
            title="Previous match">↑</button
          >
          <button
            onclick={() => void stepFind(1)}
            disabled={find.matches.length === 0}
            title="Next match">↓</button
          >
          {#if find.searching && find.seconds >= 2}
            <button class="halt" onclick={() => find.stop()} title="Stop this search and keep what was typed">
              Stop
            </button>
          {/if}
          <Close label="Close the search (Esc)" onclick={() => find.close()} />
          {#if find.error !== null}
            <p class="problem" role="alert">{find.error}</p>
          {/if}
        </div>
      {/if}

      {#if worktree.dirty}
        <button class="row wip" class:selected={stagingShowing} onclick={pickWip}>
          <span class="cell refs"></span>
          <span class="cell graph-col"><span class="wip-node"></span></span>
          <span class="cell message">
            <span class="summary">WIP on {headName ?? 'HEAD'}</span>
            {#if wip.edits > 0}
              <span class="tally edit"><Icon name="edit" size={11} />{wip.edits}</span>
            {/if}
            {#if wip.adds > 0}<span class="tally add">+ {wip.adds}</span>{/if}
          </span>
        </button>
      {/if}
      <!--
        A graph with no rows in it. Before this the pane was simply blank, which is what a new
        repository shows on the first screen anybody sees of it, and what a scope that hides
        everything shows on the screen the user is trying to understand.
      -->
      {#if graph.totalRows === 0}
        <p class="nothing">
          {#if scope.solo !== null || scope.hidden.length > 0}
            Nothing is in view. The branch list on the left says what is hidden.
          {:else if worktree.dirty}
            Nothing is committed yet. The panel on the right makes the first commit.
          {:else}
            Nothing is committed yet, and nothing has changed.
          {/if}
        </p>
      {/if}
      <div
        class="spacer"
        style:height="{spacerHeight(graph.totalRows, metrics, rowsViewport)}px"
      >
        <div class="lanes" style:top="{listTop(scrollTop)}px">
          <GraphCanvas
            frame={graph.frame}
            firstRow={rows[0] ?? 0}
            height={canvasHeight}
            width={columns.graph}
            theme={theme.current}
            initials={nodeInitials}
            picture={nodePicture}
            author={nodeAuthor}
            maxLane={widestLane(graph.frame, rows)}
            {headRow}
            base={metrics}
          />
        </div>
        <ul class="rows" style:top="{listTop(scrollTop)}px">
          {#each rows as row (row)}
            <!--
              A row the loaded frame does not reach is left blank rather than read out of the
              wrong end of a typed array, which would show another commit's date and hash.
            -->
            {@const local = localRow(graph.frame, row)}
            {@const labels = orderRefs(labelsByRow.get(row) ?? [], headName, (n) => scope.hides(n))}
            {@const subject = visibleMeta.get(row)?.summary ?? ''}
            {@const split = splitPrefix(subject)}
            <li
              class="row"
              class:merge={hasFlag(graph.frame.rowFlags[local ?? -1] ?? 0, RowFlag.Merge)}
              class:selected={selection.marks(row)}
            class:found={find.rows.has(row)}
            class:here={find.current === row}
              oncontextmenu={(e) => rightClickRow(e, row)}
            >
              <!--
                A click target, not a place to arrive at. Left in the tab order it was a
                million stops, each announced as "Select commit", and it put a focus ring on
                whichever row the pointer last used — which `j` and `k` then moved the
                highlight away from, leaving two rows claiming to be the current one. The list
                is walked with j, k, the arrows, Home and End, all bound on the window, and
                the selected row is what says where you are.
              -->
              <button
                class="hit"
                tabindex="-1"
                onclick={(e) => pick(row, e)}
                aria-label="Select commit"
              ></button>
              <!--
                One name, and a count for the rest. Two pills stacked inside a 28px row left
                each of them ten pixels tall and the name cut to fit, which is the state the
                column was in when it read as noise: a row commonly carries `master` and
                `origin/master`, and half a name twice says less than one name whole.
              -->
              <span class="cell refs">
                {#if labels.length > 1}
                  <!--
                    The marks of what is not shown, rather than only how much. A row carrying
                    `main`, `origin/main` and `github/main` is one branch in three places, and
                    a chip reading "+2" says the number and not the fact. Three marks is where
                    it stops being read at a glance, so past that it counts again.
                  -->
                  {@const rest = labels.slice(1)}
                  <button
                    class="more"
                    title={`Also here: ${rest.map((r) => r.short).join(', ')}`}
                    aria-label={`${rest.length} more ref${rest.length === 1 ? '' : 's'} on this commit: ${rest.map((r) => r.short).join(', ')}`}
                    onclick={(e) => refsMenu(e, rest)}
                  >
                    {#if rest.length <= 3}
                      {#each rest as other (other.name)}
                        {#if other.kind.kind === 'remote_branch'}
                          <HostMark kind={hostFor(other.short)} size={11} />
                        {:else}
                          <RefMark kind={other.kind.kind} />
                        {/if}
                      {/each}
                    {:else}
                      +{rest.length}
                    {/if}
                  </button>
                {/if}
                {#each labels.slice(0, 1) as label (label.name)}
                  <!--
                    A button, so the full name is reachable: hovering shows it, and a keyboard
                    can land on it and read it out. Clicking selects the row, which is what
                    clicking anywhere else on the row does.

                    Tinted with the lane its commit sits in, and right up against the lanes,
                    which is what ties the name to the node beside it. A grey pill floating at
                    the far side of the column leaves the eye to trace the line back itself.
                  -->
                  <button
                    class="pill {label.kind.kind}"
                    class:head={label.kind.kind === 'local_branch' && label.short === headName}
                    class:dragging={dragged?.name === label.name}
                    class:over={dragOver === label.name}
                    style:--tint="var(--lane-{laneOf(row)}-soft)"
                    style:--tint-line="var(--lane-{laneOf(row)})"
                    title="{label.short}&#10;{label.name}"
                    draggable={label.kind.kind === 'local_branch' ||
                    label.kind.kind === 'remote_branch'
                      ? 'true'
                      : 'false'}
                    ondragstart={(e) => startPillDrag(e, label)}
                    ondragend={() => endPillDrag()}
                    ondragover={(e) => overPill(e, label)}
                    ondragleave={() => (dragOver === label.name ? (dragOver = null) : null)}
                    ondrop={(e) => dropOnPill(e, label)}
                    onclick={(e) => pick(row, e)}
                    ondblclick={() => checkoutPill(label)}
                    oncontextmenu={(e) => {
                      // The label's own menu, as in the side panel. Left to the row, a right
                      // click on a tag offered to merge and rebase onto whichever other ref
                      // shared its commit, and never to push or delete the tag itself.
                      e.stopPropagation();
                      pick(row, e);
                      void refMenu(e, label);
                    }}
                  >
                    <!-- The cap says what the ref is; for a tracking branch that is the host
                         it came from, which is more than "a branch" says. -->
                    <span class="cap">
                      {#if label.kind.kind === 'remote_branch'}
                        <HostMark kind={hostFor(label.short)} />
                      {:else}
                        <RefMark kind={label.kind.kind} />
                      {/if}
                    </span>
                    {#if namedPills}
                      <span class="pill-text">{elideRef(label.short, refChars)}</span>
                    {/if}
                  </button>
                {/each}
                <!--
                  Detached HEAD gets a label of its own, because nothing else on the row says
                  the commit is the one checked out and the state is easy to be in by accident.
                -->
                {#if row === detachedRow}
                  <span class="pill head detached" title="HEAD is detached at this commit">
                    <span class="cap"><RefMark kind="other" /></span>
                    <span class="pill-text">HEAD</span>
                  </span>
                {/if}
              </span>
              <span class="cell graph-col"></span>
              <span
                class="cell message"
                style:--row-tint="var(--lane-{laneOf(row)}-soft)"
                style:--row-hover="var(--lane-{laneOf(row)}-hover)"
                style:--row-strong="var(--lane-{laneOf(row)}-strong)"
                style:--row-line="var(--lane-{laneOf(row)})"
              >
                <span class="lane-strip" aria-hidden="true" style:--lane-gap="{laneGap(row)}px"
                ></span>
                {#if bisect.active && local !== null}
                  {@const verdict = bisect.marks.get(oidOf(graph.frame, local))}
                  {#if verdict !== undefined}
                    <span class="verdict {verdict}">{verdict === 'skip' ? 'skipped' : bisect.word(verdict)}</span>
                  {/if}
                {/if}
                <span class="summary"
                  >{#if split}<span class="prefix">{split.prefix}</span> {split.rest}{:else}{subject}{/if}</span
                >
                {#if local !== null}
                  <span class="age">{shortAge(graph.frame.times[local] ?? 0)}</span>
                  <span class="sha mono">{oidOf(graph.frame, local).slice(0, 8)}</span>
                {/if}
              </span>
            </li>
          {/each}
        </ul>
      </div>
    </div>
    </div>
    {#if detailsShowing}
      <Splitter
        label="Resize the detail panel"
        value={panes.widths.details}
        min={PANE_LIMITS.details.min}
        max={PANE_LIMITS.details.max}
        grows="left"
        onresize={(px) => panes.resize('details', px)}
        onreset={() => panes.reset()}
      />
      {#if stagingShowing}
        <aside class="wip-panel" data-panel="files">
          <Staging
            {worktree}
            commit={commitDraft}
            branch={headName}
            openPath={diff.path}
            grouping={views.current.changes}
            onGrouping={(g) => views.set('changes', g)}
            onOpenFile={openWorkingFile}
            onDiscard={(entries) => void discardChanges(entries)}
            onFileMenu={fileMenu}
            onCommit={() => void recordCommit(false)}
            onDraft={assist.ready ? () => void draftMessage() : null}
            drafting={assist.drafting}
            signsOff={repoConfig.config?.signsOff ?? false}
            onSignOff={(on) => void repoConfig.setSignsOff(on)}
            onWantPeople={() => info && void commitDraft.loadPeople(info.path)}
            locks={lfs.byPath}
            {sections}
            {spelling}
            onWordMenu={(at, items, keyed) => {
              menuByKey = keyed;
              menu = { ...at, items };
            }}
            unborn={info?.head.kind === 'unborn'}
          />
        </aside>
      {:else}
        <Details
          detail={selection.detail}
          verification={selection.verification}
          note={selection.note}
          onEditNote={() => selection.detail && void editNote(selection.detail.commit.oid)}
          many={selection.many.map((p) => ({ oid: p.oid, summary: visibleMeta.get(p.row)?.summary ?? '' }))}
          onFileMenu={commitFileMenu}
          onFolderMenu={commitFolderMenu}
          locks={lfs.byPath}
          picture={detailPicture}
          host={hosting.view?.host ?? null}
          tracker={repoConfig.config?.tracker ?? null}
          readIssue={hosting.available ? (n) => hosting.issue(n) : null}
          onOpenUrl={(url) => void openInBrowser(url)}
          onOpenOnHost={(oid) => void openOnHost(oid)}
          repo={info?.path ?? null}
          compare={comparison}
          onSinceBase={selection.against?.kind === 'refs' ? measureFromBase : null}
          onSwap={selection.against?.kind === 'refs' ? swapCompared : null}
          nothing={graph.totalRows === 0}
          loading={selection.loading}
          error={selection.error}
          openPath={diff.path}
          grouping={views.current.commitFiles}
          onGrouping={(g) => views.set('commitFiles', g)}
          onOpenFile={openFile}
          onClearCompare={clearCompare}
          {sections}
          onCopied={(ok, what) =>
            ok
              ? toasts.push('ok', `Copied ${what.toLowerCase()}`)
              : toasts.push('error', `Could not copy ${what.toLowerCase()}`)}
        />
      {/if}
    {/if}
    </div>
  {/if}

  {#if showTerminal}
    <Splitter
      label="Resize the terminal"
      value={terminal.size}
      min={120}
      max={900}
      grows={terminal.dock === 'right' ? 'left' : 'left'}
      vertical={terminal.dock === 'bottom'}
      onresize={(px) => terminal.setSize(px)}
      onreset={() => terminal.setDock(terminal.dock)}
    />
  {/if}
  <!-- Hidden rather than unmounted whenever it is not shown, for the same reason as the panes
       inside it: unmounted, it came back blank in front of shells still running. -->
  {#if terminalsFor.length > 0}
    <div
      class="term"
      hidden={!showTerminal}
      style:height={terminal.dock === 'bottom' ? `${terminal.size}px` : undefined}
      style:width={terminal.dock === 'right' ? `${terminal.size}px` : undefined}
    >
      <!-- One pane per repository whose terminal has been shown, the inactive ones hidden
           rather than unmounted. A single pane showed the shell of whichever tab was open
           first; rebuilding it per tab fixed that but threw away the scrollback and the
           subscription, so coming back to a tab showed a blank pane in front of a shell
           that was still running. -->
      {#each terminalsFor as repo (repo)}
        <div class="pane" hidden={repo !== info?.path}>
          <Terminal
            session={terminal}
            path={repo}
            theme={theme.current}
            fontSize={views.current.terminalFontSize}
            open={showTerminal}
            active={repo === info?.path}
            onClose={() => (terminal.open = false)}
          />
        </div>
      {/each}
    </div>
  {/if}
  </div>

  <!-- Not while the start page is up, a new tab's or the one left when the last tab closes:
       the strip presents it as a tab of its own, and a line naming another tab's branch under
       a page with no repository on it is describing something that is not on screen. -->
  {#if info && !onStart}
    <StatusBar
      branch={headName}
      head={refs.groups.local.find((r) => r.short === headName)}
      commits={graph.totalRows}
      changed={worktree.status?.entries.length ?? 0}
      gitVersion={info.gitVersion}
      host={hosting.view}
      onLogs={() => {
        if (!underDialog()) openActivity();
      }}
      onHost={openHostAccount}
      onPlace={() => void placeHost()}
      update={updates.available ? (updates.result?.latest ?? null) : null}
      onUpdate={() => {
        if (!underDialog()) openPreferences('about');
      }}
      shallow={info.shallow}
      onShallow={(event) => deepenMenu(event)}
      uninitialised={absentSubmodules.length}
      onInitialise={() => void initSubmodules(absentSubmodules, false)}
      fetching={transfer.quietly !== null && transfer.quietly.key === info.path}
      onStopFetching={() => void transfer.cancelQuiet()}
      report={actions.report}
      busy={actions.busy || worktree.busy || merge.busy}
      onDismiss={() => actions.clear()}
    />
  {/if}
</main>

<!--
  Signing in to the host. Reached from the chip in the status bar, which is where the window
  says there is no token and, until now, was the only place it said anything about one.
-->
{#if showHostAccount && hosting.view?.host}
  <HostAccount
    view={hosting.view}
    profile={profiles.current.name}
    shared={hosting.shared}
    error={hosting.error}
    onSignIn={(token) => void signInToHost(token)}
    onSignOut={() => void signOutOfHost()}
    onOpenUrl={(url) => void openInBrowser(url)}
    onClose={() => {
      showHostAccount = false;
      hosting.error = null;
    }}
  />
{/if}

<!-- Keyed: a question asked over another kept the first one's dialog, its typed text and its
     focus, and Enter gave the first one's answer to the second. -->
{#if question}
  {#key question}
    <Ask
      title={question.title}
      detail={question.detail}
      asksText={question.asksText}
      lines={question.lines ?? 1}
      code={question.code ?? false}
      optional={question.optional ?? false}
      placeholder={question.placeholder}
      initial={question.initial}
      choices={question.choices}
      arrived={question.arrived ?? false}
      onAnswer={question.answer}
    />
  {/key}
{/if}

{#if rebase.open}
  <RebasePicker
    {rebase}
    onDone={reloadAll}
    onStopped={rebaseStopped}
    onRefused={(message, path) => toasts.push('error', failedTitle('rebase'), message, path)}
  />
{/if}

{#if showPalette}
  <Palette
    commands={offered}
    onClose={() => (showPalette = false)}
  />
{/if}

{#if cleanup}
  <Cleanup
    into={cleanup.into}
    merged={cleanup.merged}
    gone={cleanup.gone}
    onDelete={(merged, unmerged) => void deleteBranches(merged, unmerged)}
    onClose={() => (cleanup = null)}
  />
{/if}

{#if choosing}
  <Palette
    commands={choosing.commands}
    placeholder={choosing.placeholder}
    onClose={() => (choosing = null)}
  />
{/if}

{#if showHelp}
  <Shortcuts live={LIVE} onClose={() => (showHelp = false)} />
{/if}

{#if menu}
  <Menu
    x={menu.x}
    y={menu.y}
    items={withAWorktree(menu.items)}
    keyed={menuByKey}
    onClose={() => {
      menu = null;
      menuByKey = false;
    }}
  />
{/if}

<Toasts {toasts} here={onStart ? null : (info?.path ?? null)} />

<style>
  :root { --refs-col: 190px; --graph-col: 170px; --strip: 40px; }
  main { display: flex; flex-direction: column; height: 100%; position: relative; }
  /*
   * Preferences and the log take the whole window under the title bar, and stay until they are
   * closed. Under it, not over it: with no desktop title bar there is nothing else on screen
   * that can move, minimise or close the window, and a screen that covered the strip would
   * take all three away for as long as it was open.
   */
  .screen { position: absolute; inset: var(--strip) 0 0; z-index: 12; display: flex; }
  /* Centred across the pane rather than hung under the column headings, because it is
     answering "where is the graph" and that question is about the whole pane. */
  .nothing {
    margin: 0; padding: var(--space-5) var(--space-4);
    text-align: center; color: var(--fg-2); font-size: var(--text-md);
  }
  .banner {
    margin: 0; padding: var(--space-2) var(--space-4);
    background: var(--bg-2); color: var(--fg-1); font-size: var(--text-base);
  }
  .banner.error { color: var(--danger); }
  .muted { color: var(--fg-2); }
  /*
   * A first screen with something to read on it. What is happening and roughly how long it
   * takes, because on a repository the size of the kernel this is several seconds of nothing.
   */
  .empty {
    flex: 1; display: flex; flex-direction: column; justify-content: center; align-items: center;
    gap: var(--space-2); padding: var(--space-5); text-align: center;
  }

  /* Positioned, so the preferences screen can cover the panes without covering the
     window's own chrome. */
  /* The workspace and the terminal. Side by side when it is docked right, stacked when it is
     docked at the bottom, which is the only difference between the two positions. */
  /*
   * The window's ground. The commit list, a diff, the right panel and the terminal are cards
   * on it; the sidebar sits on it directly. The splitters are what is in the gaps, so a gap is
   * also where a pane is resized from.
   */
  .workspace {
    display: flex; flex-direction: column; flex: 1; min-height: 0; min-width: 0;
    gap: var(--space-1); padding: 0 var(--space-2) var(--space-2); background: var(--bg-1);
  }
  .workspace.beside { flex-direction: row; }
  /* The start page, the loading screen and a gone folder are not cards on the ground, and laid
     out as they were before the workspace was around them. */
  .workspace.bare { gap: 0; padding: 0; background: none; }
  .term {
    flex: 0 0 auto; display: flex; min-height: 0; min-width: 0;
    border: var(--hairline) solid var(--border); border-radius: var(--radius-3); overflow: hidden;
  }
  .term[hidden] { display: none; }
  .term .pane { flex: 1; display: flex; min-width: 0; min-height: 0; }
  .term .pane[hidden] { display: none; }
  .term :global(.terminal) { flex: 1; min-width: 0; }
  /* Positioned, so the preferences screen can cover the panes without covering the
     window's own chrome. */
  .body { display: flex; flex: 1; min-height: 0; position: relative; gap: var(--space-1); }
  .graph { flex: 1; min-height: 0; overflow-y: auto; position: relative; background: var(--bg-0); }
  /*
   * A scrollbar that stays, rather than WebKitGTK's overlay one. The overlay bar flashed on its
   * own a few seconds after the kernel's first screen was final and took two more to fade, so
   * the graph kept moving long after it had anything new to show. Resetting the standard
   * properties is what lets the `::-webkit-scrollbar` styles in base.css apply.
   */
  .graph { scrollbar-width: auto; scrollbar-color: auto; }
  /* Hidden rather than unmounted: remounting would refetch the frame and lose the scroll
     position every time a file is opened and closed. The wrapper is what carries the class
     now, so the handles go with it. */
  /*
   * The find bar, pinned to the top of the list it searches.
   */
  .find {
    position: sticky; top: 0; z-index: 3;
    display: flex; flex-wrap: wrap; align-items: center; gap: var(--space-2);
    padding: var(--space-1) var(--space-2);
    background: var(--bg-1); border-bottom: 1px solid var(--border);
  }
  .find input {
    flex: 1; min-width: 0; font: inherit; font-size: var(--text-base);
    background: var(--bg-0); color: var(--fg-0);
    border: 1px solid var(--border); border-radius: var(--radius-1);
    padding: 2px var(--space-2);
  }
  .find .tally {
    flex: 0 0 auto; color: var(--fg-2); font-size: var(--text-sm);
    font-variant-numeric: tabular-nums; min-width: 6em; text-align: right;
  }
  .find button {
    flex: 0 0 auto; font: inherit; font-size: var(--text-base); cursor: pointer; line-height: 18px;
    background: var(--bg-0); border: 1px solid var(--border); border-radius: var(--radius-0);
    color: var(--fg-1); padding: 0 6px;
  }
  .find button:hover:not(:disabled) { background: var(--bg-2); color: var(--fg-0); }
  .find button:disabled { color: var(--fg-2); cursor: default; }
  .find button.changes { display: inline-flex; align-items: center; gap: 4px; white-space: nowrap; }
  .find button.changes.on { background: var(--accent-soft); color: var(--fg-0); border-color: var(--accent); }
  /* Its own line, so a long refusal never squeezes the field it is about. */
  .find .problem { flex: 1 0 100%; margin: 0; color: var(--danger); font-size: var(--text-sm); }

  .columns, .row, .wip {
    display: grid;
    grid-template-columns: var(--refs-col) var(--graph-col) 1fr;
    align-items: center;
  }
  /*
   * The commit list and the two handles that size its columns.
   *
   * There was a header over this: three words in 10px uppercase over a list whose columns are
   * a pill, a drawing and a sentence. It named nothing that was not already obvious and cost
   * twenty-six pixels of every screen, which is a row of history.
   *
   * What it did carry was the handles, so they moved here — outside the scroller, spanning its
   * whole height, so they stay put while the list moves under them.
   */
  .plot {
    position: relative; flex: 1; min-width: 0; display: flex; flex-direction: column;
    background: var(--bg-0); border: var(--hairline) solid var(--border); border-radius: var(--radius-3); overflow: hidden;
  }
  .plot.hidden { display: none; }
  .handle {
    position: absolute; top: 0; bottom: 0; z-index: 4;
    /* Offset by the pane's own leading padding, so the handle lands on the boundary between
       two columns rather than a step to the left of it. */
    margin-left: var(--space-3); display: flex;
  }
  /* Invisible until it is wanted, which the splitter already is at rest. A rule between the
     branch pills and the nodes they point at would cut the one thing that ties them together,
     and one through the lanes would be worse than none — so the boundary shows on hover and
     is otherwise not there. */

  .spacer { position: relative; }
  /* The canvas tracks the scroll position rather than being as tall as the graph: a canvas
     millions of pixels high exhausts GPU texture memory. */
  /* Absolutely positioned at the same rounded offset the rows use, rather than sticky: one
     fewer composited layer in the scroller, and the lanes cannot drift half a pixel from the
     text they belong to. */
  /*
   * Above the rows, which is the whole reason the band can reach the nodes. The band is painted
   * by the row it belongs to, and rows are drawn after this canvas, so without the raise it
   * covered the right half of every node it ran up to. The canvas is only as wide as its own
   * column and takes no pointer events, so nothing else is behind it.
   */
  .lanes {
    position: absolute; left: calc(var(--refs-col) + var(--space-3));
    height: 0; pointer-events: none; z-index: 1;
  }
  /* The list is positioned once and the rows stack inside it in normal flow. Positioning each
     row individually put every one of them at its own computed offset; laying them out
     normally means only one element can be off, and it is snapped. */
  .rows { list-style: none; margin: 0; padding: 0; position: absolute; left: 0; right: 0; }

  .row, .wip {
    position: relative; height: var(--row-h);
    padding: 0 var(--space-3);
    /* A point above the rest of the interface. This list is what the window is for, and it is
       read at a glance down a column rather than word by word. */
    font-size: var(--text-md); color: var(--fg-1);
    border: 0; background: none; font-family: inherit; text-align: left;
  }
  /*
   * The working copy, tinted so that uncommitted work is visible without reading the row.
   *
   * Amber rather than the accent: the accent means "this is the row you picked", and a row
   * that looks selected before anyone has clicked it is worse than no tint at all. The bar
   * down the leading edge survives a hover passing over the row below.
   */
  .wip {
    /* Stuck at the very top, not below it: an offset here does not push the rows down with it,
       so a WIP row held 22px clear of the scrollport sat on top of the first commit. The find
       bar is sticky at zero as well and paints over this one, which is what its z-index is
       for. */
    position: sticky; top: 0; z-index: 1; cursor: pointer;
    background: var(--warn-soft); box-shadow: var(--row-hairline), inset 2px 0 0 var(--warn);
    /* It is a button, and a button is shrink-to-fit even as a grid container. Every other row
       is a list item and stretches on its own, which is why the difference only showed once
       this row had a colour of its own to stop halfway across. */
    width: 100%; box-sizing: border-box;
  }
  /*
   * The working copy's own row: a bar in the brand colour, on the panel's own ground.
   *
   * It was a wash of amber, and so is a row the search has matched — two different meanings in
   * one colour, on the one screen where they appear together. A wash of coral was no better in
   * the dark theme, where the two tints are both dark browns. So they are told apart by shape
   * instead: the search tints a row, and this one is ruled.
   *
   * The cells paint their own opaque background for antialiasing, so the ground has to be
   * named on them too or the row stops halfway across.
   */
  .wip .cell.refs, .wip .cell.message { background: var(--bg-1); }
  .wip .cell.message { box-shadow: var(--row-hairline), inset 2px 0 0 var(--brand); }
  .wip .summary { color: var(--fg-0); font-weight: var(--weight-semibold); }
  .wip .wip-node { border-color: var(--brand); }

  /*
   * The lane's colour runs from the commit's node across its message, one band per row, as
   * the reference client draws it. A band that stopped at a white message cell read as cut off,
   * all the more so beside the next row's, which began somewhere else.
   *
   * Each band is parted from the next by a gap of page, so a run of commits on one lane reads
   * as a stack of rows rather than one block of colour. The lane canvas is drawn over the
   * rows, so the lines themselves run on through the gap unbroken.
   *
   * The selected row is told apart by strength rather than by being the one plain row: its own
   * lane colour, a good deal deeper, across both the band and the text.
   */
  .row .cell.message {
    background: var(--row-tint, var(--bg-0));
    /* The leading bar hands the eye from the lane to the text. State replaces the colour,
       never the bar. The gap is listed first so it is painted over the bar too. */
    box-shadow: var(--row-hairline), inset 2px 0 0 var(--row-line, transparent);
  }
  .row:hover .cell.message, .row:hover .lane-strip { background: var(--row-hover); }
  /*
   * The band in the lane column, from the commit's node to the message. It takes no room in
   * the row: it is drawn entirely leftwards into the lane column and stops exactly where the
   * message cell begins, which carries the same colour on.
   *
   * Square, so it meets the message cell without a seam, and two pixels short of the row's
   * head and foot, where the message cell leaves its gap.
   */
  .lane-strip {
    /* Positioned rather than laid out, so it takes no part in the row's flow and no negative
       margin has to cancel it. `right: 100%` puts its right edge exactly on the message cell's
       leading edge, which leaves that cell's own inset bar — the one that marks the selected
       row — visible instead of painted over. */
    position: absolute; right: 100%; top: 2px; bottom: 2px;
    width: var(--lane-gap, 0px);
    background: var(--row-tint, transparent);
  }
  /* Every match tinted, the one being stood on ruled as well: a screen of identical tints
     says how many matched and nothing about which one the buttons are pointing at. */
  .row.found .cell.message { background: var(--warn-soft); }
  .row.here .cell.message { box-shadow: var(--row-hairline), inset 2px 0 0 var(--warn); }
  /*
   * The selected commit, tinted and given a bar down its leading edge. On a screen of rows
   * that all look alike a tint alone is easy to lose, and the bar survives a hover passing
   * over a neighbour.
   */
  .row.selected .cell.message, .row.selected .lane-strip { background: var(--row-strong); }
  /* The fallback is not decoration. The WIP row carries `.row` and sets no lane colour, and a
     `var()` with nothing to resolve to voids the whole declaration, hairline included. */
  .row.selected .cell.message {
    box-shadow: var(--row-hairline), inset 3px 0 0 var(--row-line, transparent);
  }
  .wip.selected {
    background: var(--accent-soft);
    box-shadow: var(--row-hairline), inset 2px 0 0 var(--accent-line);
  }
  /* Selected beats dirty: whichever row the panel on the right is showing has to be the one
     that looks picked, and the working copy is still the only amber-noded row on the list. */
  .wip.selected .cell.refs, .wip.selected .cell.message { background: var(--accent-soft); }

  .row.selected .cell.message .summary { color: var(--fg-0); font-weight: var(--weight-semibold); }
  /*
   * While a list beside the graph has the arrow keys, the selected commit gives up its depth, so
   * only one row on the screen claims to be where the keys are. The bar stays: it still says
   * which commit the list belongs to.
   */
  :global(body:has([data-row]:focus)) .row.selected .cell.message,
  :global(body:has([data-row]:focus)) .row.selected .lane-strip {
    background: var(--row-tint, var(--bg-1));
  }
  :global(body:has([data-row]:focus)) .wip.selected,
  :global(body:has([data-row]:focus)) .wip.selected .cell.refs,
  :global(body:has([data-row]:focus)) .wip.selected .cell.message { background: var(--bg-1); }
  /*
   * Every text surface paints an opaque background of its own, and this is not optional.
   *
   * WebKit antialiases text on a composited layer with subpixel precision only where it knows
   * what is behind it; `background: none` leaves it guessing and it falls back to grayscale,
   * which reads as soft. The giveaway was that hovering a row sharpened it — the hover colour
   * was the only thing telling WebKit what the backdrop was.
   *
   * The whole page is composited, because that is what makes the wheel scroll at all.
   *
   * It has to be the cells and not the row. The lane canvas is a sibling painted before the
   * row list, so an opaque background on the row itself covers the graph completely — every
   * edge and node gone, with nothing in the console to say why.
   */
  .cell.message, .cell.refs { background: var(--bg-0); }
  .cell.message {
    /* The containing block for the lane band, which is drawn outside it to the left. */
    position: relative;
    /* Square where the band from the lanes runs into it, so the leading bar is a straight edge
       and the join has no notch; a row rounded on that side read as a bracket once the rows
       were parted by a gap. */
    border-radius: 0 var(--radius-1) var(--radius-1) 0; padding: 0 var(--space-2);
    /* The row's own height, so the highlight is a band rather than a floating pill. */
    height: 100%;
  }
  /* The whole row is the target; a button laid over it keeps that keyboard-reachable without
     nesting interactive elements inside one another. */
  /* See the note on the element: it takes clicks and never keyboard focus. */
  .hit:focus-visible { outline: none; }
  .hit {
    position: absolute; inset: 0; width: 100%; height: 100%;
    background: none; border: 0; padding: 0; margin: 0; cursor: pointer;
    /*
     * Raised, because the message cell is positioned too and comes after this in the row.
     * Without it the cell sat over the overlay and a click anywhere on a commit's message did
     * nothing at all — only the avatar, which is drawn on the canvas, still selected the row.
     * The ref pills are raised above this in turn, so they keep their own clicks and titles.
     */
    z-index: 1;
  }
  /*
   * The ref column sits above the row's click overlay.
   *
   * That overlay covers the whole row, so the pointer was never over a pill and its `title`
   * never fired — a truncated branch name had no way at all to be read in full. The pills
   * select the row themselves, so raising them costs nothing.
   */
  .cell.refs { position: relative; z-index: 1; }
  .cell { min-width: 0; display: flex; align-items: center; gap: var(--space-2); }
  /*
   * Pills are pushed to the trailing edge, so each one touches the lane of the commit it
   * names. Left-aligned they floated at the far side of a column that is mostly empty, and
   * the name and its node read as two unrelated things on the same line. The cost is that the
   * left edge of the names no longer lines up; the gain is that the column stops being a gap.
   */
  .cell.refs {
    justify-content: flex-end; gap: var(--space-1);
    padding-left: var(--space-1); padding-right: 0;
    overflow: hidden;
  }
  .cell.message { gap: var(--space-3); }

  /*
   * One pill per row, tinted with the lane its commit sits in and capped with a mark saying
   * what kind of ref it is.
   *
   * The tint is the lane's own colour at low saturation rather than a colour per ref kind: on
   * a busy graph what the eye needs from this column is which line the name belongs to, and
   * the cap already says branch, tag or stash. Text stays near-black on the tint — a whole
   * pill in a saturated lane colour is unreadable at eleven pixels.
   */
  /*
   * A label in its lane's tint, edged and marked in the lane's colour: it names the line
   * beside it rather than being a second, louder line. The pills used to carry a solid cap in
   * the lane colour, and a column of eight saturated blocks outshouted the lanes themselves.
   */
  .pill {
    display: inline-flex; align-items: center; gap: var(--space-1);
    flex: 0 1 auto; min-width: 0; font: inherit; font-size: var(--text-sm); line-height: 18px;
    padding: 0 var(--space-2) 0 var(--space-1); cursor: pointer;
    border-radius: var(--radius-1); border: var(--hairline) solid var(--tint-line, var(--border));
    background: var(--tint, var(--bg-1)); color: var(--fg-0);
    max-width: 100%; overflow: hidden; white-space: nowrap;
  }
  .cap {
    flex: 0 0 auto; display: flex; align-items: center; justify-content: center;
    color: var(--tint-line, var(--fg-2));
  }
  .pill-text { min-width: 0; overflow: hidden; text-overflow: ellipsis; }
  .pill:hover { background: var(--bg-1); border-color: var(--tint-line, var(--border-strong)); }
  /* Dragged and dropped-on, marked the way the branch panel marks them. */
  .pill.dragging { opacity: 0.5; }
  .pill.over { border-color: var(--accent); box-shadow: 0 0 0 1px var(--accent); }
  /*
   * The branch you are on, which is the one fact this column exists to show. Filled in the
   * accent rather than in its lane: it has to be findable in one look down a screen of rows
   * that are all tinted something.
   */
  .pill.head {
    background: var(--accent); border-color: var(--accent);
    color: var(--accent-fg); font-weight: var(--weight-semibold);
  }
  .pill.head .cap { color: var(--accent-fg); }
  .pill.head:hover { background: var(--accent); }
  /* A statement rather than a control: everything it could do, the row already does. */
  .pill.detached { cursor: default; }
  /* A bisect verdict, at the head of the message it judges. */
  /* No margin of its own: the message cell's gap already spaces it from the summary. */
  .verdict {
    flex: 0 0 auto; padding: 0 var(--space-2);
    border-radius: var(--radius-1); font-size: var(--text-sm); line-height: 16px;
    background: var(--bg-2); color: var(--fg-1);
  }
  .verdict.bad { background: var(--danger-soft); color: var(--danger); }
  .verdict.good { background: var(--ok-soft); color: var(--ok); }
  /* A control, not a label: the count opens the refs it stands for. */
  .more {
    display: inline-flex; align-items: center; gap: 3px;
    color: var(--fg-2); background: none; padding: 1px 4px;
    border: 1px dashed var(--border); border-radius: var(--radius-1);
    flex: 0 0 auto; font: inherit; font-size: var(--text-xs); line-height: 14px; cursor: pointer;
    position: relative; z-index: 1;
  }
  .more:hover { color: var(--fg-0); border-color: var(--border-strong); }

  /*
   * The summary alone, and none of the body after it. The body ran on as a dimmed line of
   * `a | b | c` to the edge of every row, and a screen of commits read as a wall of text in
   * which the one line per commit worth reading had to be found. It is in the details panel.
   *
   * No percentage cap on the width: a percentage resolves against a containing block whose
   * width is not obvious inside a grid cell inside a button, and it cost the WIP row most of
   * its text.
   */
  .summary {
    flex: 0 1 auto; min-width: 0; color: var(--fg-0);
    overflow: hidden; text-overflow: ellipsis; white-space: nowrap;
  }
  /* The `ui:` or `smb/client:` a subject leads with, set back so the sentence leads instead.
     Dimmed only, in the face the rest of the line is in: a second typeface on every row was
     one more thing the list asked to be read. */
  .prefix { color: var(--fg-2); }
  /* Pushed to the trailing edge, so the two columns line up down the list whatever the
     summary before them happens to be. */
  .age {
    flex: 0 0 auto; margin-left: auto; color: var(--fg-2); text-align: right;
    font-size: var(--text-sm);
  }
  /*
   * The object id, set apart rather than just dimmed: it is the one field on the row nobody
   * reads as prose, and a tinted plate says so faster than a lighter grey does.
   */
  .sha {
    flex: 0 0 auto; color: var(--fg-2); font-size: var(--text-sm); letter-spacing: -0.01em;
    background: var(--bg-2); border-radius: var(--radius-1); padding: 0 5px; line-height: 16px;
  }

  /* The counts on the WIP row, in the same two colours the staging panel uses for them. */
  /* The glyph and its count are one thing, so they wrap together or not at all: as two
     inline boxes the count dropped onto a second line and made the row two high. */
  .tally {
    flex: 0 0 auto; display: inline-flex; align-items: center; gap: 3px;
    font-size: var(--text-sm); font-variant-numeric: tabular-nums;
  }
  .tally.edit { color: var(--lane-1); }
  .tally.add { color: var(--ok); }

  .wip-node {
    width: 10px; height: 10px; border-radius: 50%;
    border: 2px dashed var(--fg-2); margin-left: var(--space-1);
  }

  .wip-panel {
    width: var(--details-w, 360px); flex: 0 0 auto; min-height: 0;
    border: var(--hairline) solid var(--border); border-radius: var(--radius-3); background: var(--bg-0);
    padding: var(--space-3);
    /* The panel itself does not scroll: the two file lists inside it do, each with half the
       height, so the commit box stays where it is and both lists are always visible. */
    display: flex; flex-direction: column; overflow: hidden;
  }
</style>

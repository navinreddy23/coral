// @vitest-environment happy-dom
import { cleanup, render } from '@testing-library/svelte';
import { fireEvent } from '@testing-library/dom';
import { afterEach, describe, expect, it, vi } from 'vitest';

// Each test mounts its own sidebar. Without this the previous one is still in the document and
// a query for a name that both rendered finds two of it.
afterEach(cleanup);

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('../../src/ipc/invoke', () => ({ invoke: vi.fn(), isPreview: () => false }));
// The window subscribes to terminal output and to repository changes. Neither channel
// exists without the Tauri shell, and the real `listen` throws rather than returning.
vi.mock('@tauri-apps/api/event', () => ({ listen: async () => () => undefined }));
vi.mock('@tauri-apps/plugin-dialog', () => ({ open: vi.fn() }));

import Sidebar from '../../src/app/Sidebar.svelte';
import FileTree from '../../src/app/FileTree.svelte';
import { buildTree } from '../../src/diff/tree';
import type { PlacedRef } from '../../src/ipc/commands';
import type { PullRequest } from '../../src/ipc/commands';
import type { ChangedFile, Submodule, Worktree } from '../../src/ipc/types';

function ref(short: string, row: number | null = 0): PlacedRef {
  return {
    name: `refs/heads/${short}`,
    short,
    kind: { kind: 'local_branch' },
    target: 'a'.repeat(40),
    peeled: null,
    upstream: null,
    ahead: 0,
    behind: 0,
    gone: false,
    row,
  };
}

function tag(short: string): PlacedRef {
  return { ...ref(short), name: `refs/tags/${short}`, kind: { kind: 'tag', annotated: false } };
}

function stash(
  name: string,
  oid: string,
  row: number | null = 0,
  message = '1a2b3c4 a commit',
  automatic = true,
) {
  return {
    index: 0,
    oid,
    branch: 'master',
    message,
    time: 1_756_000_000,
    automatic,
    name,
    row,
  };
}

function mount(over: Record<string, unknown> = {}) {
  return render(Sidebar, {
    props: {
      groups: { local: [ref('master')], remote: [], tags: [], stashes: [] },
      head: 'master',
      stashes: [],
      submodules: [],
      worktrees: [],
      pullRequests: [],
      pullRequestLabel: 'Pull requests',
      remotes: [],
      openSubmodule: null,
      onSelect: () => {},
      onOpenSubmodule: () => {},
      onDropRef: () => {},
      onOpenPullRequest: () => {},
      onRemoteMenu: () => {},
      collapsed: {},
      onCollapse: () => {},
      onInitAllSubmodules: () => {},
      onSubmodulesMenu: () => {},
      onAddSubmodule: () => {},
      onSubmoduleMenu: () => {},
      onWorktreeMenu: () => {},
      onStashMenu: () => {},
      onRefMenu: () => {},
      detachedHead: null,
      scope: { solo: null, hidden: [] },
      onToggleHidden: () => {},
      onLeaveSolo: () => {},
      onShowEverything: () => {},
      onSelectRef: () => {},
      focusFilter: false,
      onFilterFocused: () => {},
      reveal: null,
      onRevealed: () => {},
      ...over,
    },
  });
}

describe('the sidebar', () => {
  it('says where HEAD is when it is on no branch, and goes there when asked', async () => {
    // Checking a commit out detaches HEAD at it, and the branch list is then a list of
    // branches HEAD is not on: without this there is nothing saying where it went.
    const went: number[] = [];
    const { container } = mount({
      head: null,
      detachedHead: { oid: 'c0ffee1234567890', row: 42 },
      onSelect: (row: number) => went.push(row),
    });

    const local = [...container.querySelectorAll('section')].find((sec) =>
      sec.textContent?.includes('Local'),
    );
    const head = [...(local?.querySelectorAll('button.ref') ?? [])].find((b) =>
      b.textContent?.includes('HEAD'),
    ) as HTMLButtonElement;
    expect(head).toBeTruthy();
    expect(head.textContent).toContain('c0ffee12');

    await fireEvent.click(head);
    expect(went).toEqual([42]);
  });

  it('walks its branches with the arrows, showing each, and folds a section from the keys', async () => {
    // The arrows went to the graph from here too: a branch clicked and then ↓ moved the commit
    // selection, and nothing in the list could be reached without the pointer.
    const picked: string[] = [];
    const folded: [string, boolean][] = [];
    const { container } = mount({
      groups: { local: [ref('alpha'), ref('beta')], remote: [], tags: [], stashes: [] },
      head: 'alpha',
      onSelectRef: (r: PlacedRef) => picked.push(r.short),
      onCollapse: (key: string, closed: boolean) => folded.push([key, closed]),
    });
    const refs = [...container.querySelectorAll<HTMLButtonElement>('[data-section="local"] button.ref')];
    await fireEvent.click(refs[0] as HTMLButtonElement);
    expect(document.activeElement).toBe(refs[0]);

    const down = new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true, cancelable: true });
    refs[0]?.dispatchEvent(down);
    expect(down.defaultPrevented).toBe(true);
    expect(document.activeElement).toBe(refs[1]);
    expect(picked).toEqual(['alpha', 'beta']);

    // Left from a branch goes up to its section, and left again folds it.
    await fireEvent.keyDown(refs[1] as HTMLElement, { key: 'ArrowLeft' });
    const head = container.querySelector('[data-section="local"] button.head');
    expect(document.activeElement).toBe(head);
    await fireEvent.keyDown(head as HTMLElement, { key: 'ArrowLeft' });
    expect(folded).toEqual([['local', true]]);
  });

  it('offers no way to HEAD when its commit is outside the loaded graph', () => {
    const { container } = mount({ detachedHead: { oid: 'c0ffee1234567890', row: null } });
    const head = [...container.querySelectorAll('button.ref')].find((b) =>
      b.textContent?.includes('HEAD'),
    ) as HTMLButtonElement;
    expect(head.disabled).toBe(true);
  });

  it('says nothing about HEAD while it is on a branch', () => {
    expect(mount().container.textContent).not.toContain('HEAD');
  });

  it('caps a long list but lets the cap be lifted', async () => {
    // The kernel carries 944 tags; the ones past the cap were unreachable.
    const tags = Array.from({ length: 944 }, (_, i) => tag(`v${i}`));
    const { container } = mount({ groups: { local: [], remote: [], tags, stashes: [] } });

    const section = [...container.querySelectorAll('section')].find((s) =>
      s.textContent?.includes('Tags'),
    );
    await fireEvent.click(section?.querySelector('button.head') as HTMLButtonElement);
    expect(section?.querySelectorAll('button.ref')).toHaveLength(200);

    const more = section?.querySelector('button.more') as HTMLButtonElement;
    expect(more.textContent).toContain('944');
    await fireEvent.click(more);
    expect(section?.querySelectorAll('button.ref')).toHaveLength(944);
  });

  it('offers to add a submodule in a repository that has none, but not in a bare one', async () => {
    // The section is where one is added, so hiding it until there was one left nowhere to
    // start. A bare repository has no working tree to put one in.
    expect(mount({ bare: true }).container.textContent).not.toContain('Submodules');
    cleanup();

    const asked: string[] = [];
    const { container } = mount({
      onSubmodulesMenu: () => asked.push('menu'),
      onAddSubmodule: () => asked.push('add'),
    });
    const section = container.querySelector('[data-section="submodules"]') as HTMLElement;
    expect(section.textContent).toContain('No submodules.');

    // "Add one" goes straight to the form: everything else the menu offers needs a submodule.
    await fireEvent.click(section.querySelector('button.link') as HTMLElement);
    await fireEvent.click(section.querySelector('.head-row .dots') as HTMLElement);
    await fireEvent.contextMenu(section.querySelector('.head-row') as HTMLElement);
    expect(asked).toEqual(['add', 'menu', 'menu']);
  });

  it('lists submodules, marks one not cloned, and opens none on a click', async () => {
    const opened: string[] = [];
    const submodules: Submodule[] = [
      { name: 'dev-scripts', path: 'external/dev-scripts', url: 'g://x', pinned: 'abc', initialised: true },
      { name: 'other', path: 'vendor/other', url: 'g://y', pinned: null, initialised: false },
    ];
    const { container } = mount({ submodules, onOpenSubmodule: (p: string) => opened.push(p) });

    const section = [...container.querySelectorAll('section')].find((s) =>
      s.textContent?.includes('Submodules'),
    );
    const rows = [...(section?.querySelectorAll('li .row') ?? [])] as HTMLElement[];
    expect(rows).toHaveLength(2);
    // One that has never been cloned is marked, but the mark is all it is.
    expect(rows[1]?.querySelector('.ref')?.className).toContain('absent');
    expect(section?.querySelector('button.more')?.textContent).toContain(
      'Initialise the one not cloned yet',
    );

    // The row is not a control. Opening is one of four things that can be done with a
    // submodule, and making it the one a click performs hides the other three.
    await fireEvent.click(rows[0]?.querySelector('.ref') as HTMLElement);
    expect(opened).toEqual([]);
  });

  it('offers the submodule menu from the dots and from a right-click', async () => {
    const asked: string[] = [];
    const submodules: Submodule[] = [
      { name: 'dev', path: 'external/dev-scripts', url: 'g://x', pinned: 'abc', initialised: true },
    ];
    const { container } = mount({
      submodules,
      onSubmoduleMenu: (_e: MouseEvent, s: Submodule) => asked.push(s.path),
    });

    // Scoped to the submodules' own rows. The remote section and this one's header are rows
    // too, and an unscoped `section .row` finds one of them first.
    const section = [...container.querySelectorAll('section')].find((el) =>
      el.textContent?.includes('Submodules'),
    );
    const row = section?.querySelector('li .row') as HTMLElement;
    await fireEvent.click(row.querySelector('.dots') as HTMLElement);
    expect(asked).toEqual(['external/dev-scripts']);

    await fireEvent.contextMenu(row.closest('li') as HTMLElement);
    expect(asked).toEqual(['external/dev-scripts', 'external/dev-scripts']);
  });

  it('shows proposals only when the host gave some, and opens one', async () => {
    expect(mount().container.textContent).not.toContain('Pull requests');

    const opened: PullRequest[] = [];
    const pullRequests: PullRequest[] = [
      {
        number: 42,
        title: 'Add a thing',
        state: 'draft',
        author: 'alice',
        sourceBranch: 'feature/x',
        targetBranch: 'main',
        webUrl: 'https://gitlab.com/g/p/-/merge_requests/42',
        updatedAt: '2026-01-01T00:00:00Z',
        headSha: 'a'.repeat(40),
      },
    ];
    const { container } = mount({
      pullRequests,
      pullRequestLabel: 'Merge requests',
      quote: (n: number) => `!${n}`,
      onOpenPullRequest: (pr: PullRequest) => opened.push(pr),
    });

    const section = [...container.querySelectorAll('section')].find((s) =>
      s.textContent?.includes('Merge requests'),
    );
    expect(section).toBeDefined();
    const row = section?.querySelector('button.pr') as HTMLButtonElement;
    // GitLab's own notation: `#42` there is an issue.
    expect(row.textContent).toContain('!42');
    expect(row.textContent).not.toContain('#42');
    expect(row.querySelector('.state')?.className).toContain('draft');
    await fireEvent.click(row);
    expect(opened[0]?.number).toBe(42);
  });

  it('marks a proposal with its checks, and opens them without opening the proposal', async () => {
    const proposal = (number: number): PullRequest => ({
      number,
      title: `Proposal ${number}`,
      state: 'open',
      author: 'alice',
      sourceBranch: `topic-${number}`,
      targetBranch: 'main',
      webUrl: `https://github.com/o/r/pull/${number}`,
      updatedAt: '2026-01-01T00:00:00Z',
      headSha: String(number).repeat(40).slice(0, 40),
    });
    const opened: string[] = [];
    const { container } = mount({
      pullRequests: [proposal(1), proposal(2), proposal(3), proposal(4)],
      pullRequestLabel: 'Pull requests',
      checks: {
        1: { state: 'passing', summary: 'all 3 checks passed', url: null },
        2: { state: 'failing', summary: '1 of 3 checks failed', url: 'https://ci/2' },
        3: { state: 'none', summary: 'no checks', url: null },
      },
      onOpenPullRequest: (pr: PullRequest) => opened.push(`pr ${pr.number}`),
      onOpenChecks: (pr: PullRequest) => opened.push(`checks ${pr.number}`),
    });
    const row = (n: number) =>
      [...container.querySelectorAll('button.pr')].find((b) => b.textContent?.includes(`#${n}`));
    expect(row(1)?.querySelector('.checks.passing')?.getAttribute('title')).toBe('all 3 checks passed');
    expect(row(2)?.querySelector('.checks.failing')).not.toBeNull();
    // Nothing ran, or not asked yet: no mark at all rather than an empty one.
    expect(row(3)?.querySelector('.checks')).toBeNull();
    expect(row(4)?.querySelector('.checks')).toBeNull();

    await fireEvent.click(row(2)?.querySelector('.checks') as HTMLElement);
    expect(opened).toEqual(['checks 2']);
  });

  it('reports a branch dropped onto another', async () => {
    const drops: [string, string][] = [];
    const { container } = mount({
      groups: { local: [ref('master'), ref('feature')], remote: [], tags: [], stashes: [] },
      onDropRef: (a: PlacedRef, b: PlacedRef) => drops.push([a.name, b.name]),
    });
    const rows = [...container.querySelectorAll('button.ref')] as HTMLButtonElement[];
    const transfer = { setData: () => {}, effectAllowed: '', dropEffect: '' };
    await fireEvent.dragStart(rows[1] as HTMLElement, { dataTransfer: transfer });
    await fireEvent.dragOver(rows[0] as HTMLElement, { dataTransfer: transfer });
    await fireEvent.drop(rows[0] as HTMLElement, { dataTransfer: transfer });
    // The refs themselves: a local branch called `origin/foo` and the remote's share a short
    // name, and the window could not tell which was dropped.
    expect(drops).toEqual([['refs/heads/feature', 'refs/heads/master']]);
  });

  it('marks the branch checked out, not a tag called like it', async () => {
    const tag: PlacedRef = { ...ref('master'), name: 'refs/tags/master', kind: { kind: 'tag', annotated: false } };
    const { container } = mount({
      groups: { local: [ref('master')], remote: [], tags: [tag], stashes: [] },
    });
    const current = [...container.querySelectorAll('button.ref.current')];
    expect(current).toHaveLength(1);
    expect(current[0]?.closest('li')?.parentElement?.textContent).not.toContain('Tags');
    expect(container.querySelectorAll('.tick:not(.kind)')).toHaveLength(1);
  });

  it('drops nothing onto a tag', async () => {
    // Dropped on a tag, the tag's name was checked out to land the branch on: the branch of
    // that name, where there was one.
    const drops: [string, string][] = [];
    const tag: PlacedRef = { ...ref('v1'), name: 'refs/tags/v1', kind: { kind: 'tag', annotated: false } };
    const { container } = mount({
      groups: { local: [ref('master'), ref('feature')], remote: [], tags: [tag], stashes: [] },
      onDropRef: (a: PlacedRef, b: PlacedRef) => drops.push([a.name, b.name]),
    });
    const rows = [...container.querySelectorAll('button.ref')] as HTMLButtonElement[];
    const onTag = rows.find((r) => r.textContent?.includes('v1')) as HTMLElement;
    const transfer = { setData: () => {}, effectAllowed: '', dropEffect: '' };
    await fireEvent.dragStart(rows[1] as HTMLElement, { dataTransfer: transfer });
    await fireEvent.dragOver(onTag, { dataTransfer: transfer });
    expect(onTag.classList.contains('over')).toBe(false);
    await fireEvent.drop(onTag, { dataTransfer: transfer });
    expect(drops).toEqual([]);
  });

  it('ignores a branch dropped on itself', async () => {
    const drops: [string, string][] = [];
    const { container } = mount({ onDropRef: (a: PlacedRef, b: PlacedRef) => drops.push([a.name, b.name]) });
    const row = container.querySelector('button.ref') as HTMLElement;
    const transfer = { setData: () => {}, effectAllowed: '', dropEffect: '' };
    await fireEvent.dragStart(row, { dataTransfer: transfer });
    await fireEvent.drop(row, { dataTransfer: transfer });
    expect(drops).toEqual([]);
  });
});

describe('the file tree', () => {
  const files: ChangedFile[] = [
    { path: 'drivers/net/ethernet/intel/ice/ice_main.c', oldPath: null, change: 'modified' },
    { path: 'README', oldPath: null, change: 'added' },
  ];

  it('collapses a deep chain into one row and opens the file under it', async () => {
    const opened: string[] = [];
    const { container } = render(FileTree, {
      props: { nodes: buildTree(files), openPath: null, onOpenFile: (p: string) => opened.push(p) },
    });
    expect(container.querySelector('button.dir')?.textContent).toContain(
      'drivers/net/ethernet/intel/ice',
    );
    const file = [...container.querySelectorAll('button.file')].find((b) =>
      b.textContent?.includes('ice_main.c'),
    );
    await fireEvent.click(file as HTMLButtonElement);
    expect(opened).toEqual(['drivers/net/ethernet/intel/ice/ice_main.c']);
  });

  it('keeps its rows inside the panel, indent and all', async () => {
    // The indent is padding on a row that is already the full width. Counted outside the row,
    // as it was, every row was wider than the panel by its own indent: the panel got a sideways
    // scrollbar whatever was in the tree, and one stray scroll carried the commit message and
    // the object ids off the left edge with it.
    const { container } = render(FileTree, {
      props: { nodes: buildTree(files), openPath: null, onOpenFile: () => {} },
    });
    const row = container.querySelector('button.dir') as HTMLElement;
    expect(getComputedStyle(row).boxSizing).toBe('border-box');
    // And the name is its own element, so it is what gives when the row runs out of room:
    // ellipsis on the row itself does nothing to a flex item that will not shrink.
    expect(row.querySelector('.name')?.textContent).toContain('drivers/net');
  });

  it('hides the contents of a directory when it is collapsed', async () => {
    const { container } = render(FileTree, {
      props: { nodes: buildTree(files), openPath: null, onOpenFile: () => {} },
    });
    expect(container.textContent).toContain('ice_main.c');
    await fireEvent.click(container.querySelector('button.dir') as HTMLButtonElement);
    expect(container.textContent).not.toContain('ice_main.c');
    // The file at the root is not inside it and must stay.
    expect(container.textContent).toContain('README');
  });
});

function tree(path: string, over: Partial<Worktree> = {}): Worktree {
  return {
    path,
    head: 'a'.repeat(40),
    branch: null,
    locked: false,
    bare: false,
    main: false,
    ...over,
  };
}

describe('the working trees', () => {
  it('is not there at all for a repository that has only its own', () => {
    // Every repository has one working tree and it is the one being looked at, so a section
    // listing nothing but that is a heading with no purpose.
    expect(mount().container.querySelector('[data-section="worktrees"]')).toBeNull();
  });


  it('lists a linked one by its directory and what is checked out there', () => {
    // The window can make a working tree from any commit, and until now that was the end of
    // it: the tree appeared nowhere, so finding it again or taking it away meant a terminal.
    const view = mount({ worktrees: [tree('/tmp/kernel-wt', { branch: 'topic' })] });
    expect(view.getByText('kernel-wt — topic')).toBeTruthy();
  });

  it('names the commit when the head there is detached', () => {
    const view = mount({ worktrees: [tree('/tmp/kernel-wt', { head: 'c0ffee1234567890' })] });
    expect(view.getByText('kernel-wt — c0ffee1')).toBeTruthy();
  });

  it('offers what can be done with one from the dots and from a right-click', () => {
    const asked: string[] = [];
    const view = mount({
      worktrees: [tree('/tmp/kernel-wt', { branch: 'topic' })],
      onWorktreeMenu: (_e: MouseEvent, w: Worktree) => asked.push(w.path),
    });

    void fireEvent.click(view.getByTitle('What can be done with this working tree'));
    void fireEvent.contextMenu(view.getByText('kernel-wt — topic'));

    expect(asked).toEqual(['/tmp/kernel-wt', '/tmp/kernel-wt']);
  });

  it('narrows with the filter box, like everything else in the panel', async () => {
    const { container } = mount({
      worktrees: [tree('/tmp/kernel-wt', { branch: 'topic' }), tree('/tmp/other-wt')],
    });
    const field = container.querySelector('input') as HTMLInputElement;
    field.value = 'kernel';
    await fireEvent.input(field);

    const section = container.querySelector('[data-section="worktrees"]');
    expect(section?.textContent).toContain('kernel-wt');
    expect(section?.textContent).not.toContain('other-wt');
  });
});

describe('the stash list', () => {
  it('lists the whole stack, not the one ref git keeps for it', () => {
    // `refs/stash` is the top of the stack and the only stash with a ref, so listing refs found
    // one stash however many there were — and called it "stash", which is also what it called
    // the next one.
    const view = mount({
      stashes: [
        stash('master@78d0a2d', '78d0a2dd1a00b8e06286b02bac7ca3811a7041fc', 0, 'a half-finished thought', false),
        stash('master@21b55eb', '21b55ebccffb3a1b09c67b16ef4b009cce430e5e', 0, 'the other thing entirely', false),
      ],
    });
    expect(view.getByText('a half-finished thought')).toBeTruthy();
    expect(view.getByText('the other thing entirely')).toBeTruthy();
  });

  it('calls a stash what was written on it, not the name it was given to be unique', () => {
    // The name is `master@78d0a2d`, which no other entry can have and which says nothing about
    // what is in it. Two of those side by side cannot be chosen between, which is the only job
    // this list has.
    const view = mount({
      stashes: [stash('master@78d0a2d', 'a'.repeat(40), 0, 'a half-finished thought', false)],
    });
    expect(view.getByText('a half-finished thought')).toBeTruthy();
    expect(view.queryByText('master@78d0a2d')).toBeNull();
  });

  it('says which branch a stash git named came off, not the commit it was sitting on', () => {
    // git's own subject for a stash made with no message is "WIP on master: 1a2b3c4 <subject>",
    // and the engine hands that over with the branch split off — leaving "1a2b3c4 Revert …",
    // which in this column reads as though that commit is what was stashed. It is not: it is
    // what the branch was on at the time.
    const view = mount({
      stashes: [stash('master@78d0a2d', 'a'.repeat(40), 0, '1a2b3c4 Revert something', true)],
    });
    expect(view.getByText('On master')).toBeTruthy();
    expect(view.queryByText('1a2b3c4 Revert something')).toBeNull();
  });

  it('puts the id back when two stashes were written the same', () => {
    // Which is why the name existed: stashing twice from one commit with no message gives both
    // the same subject, and a column of identical rows is no better than a column of ids.
    const view = mount({
      stashes: [
        stash('master@78d0a2d', '78d0a2dd1a00b8e06286b02bac7ca3811a7041fc'),
        stash('master@21b55eb', '21b55ebccffb3a1b09c67b16ef4b009cce430e5e'),
      ],
    });
    expect(view.getByText('On master 78d0a2d')).toBeTruthy();
    expect(view.getByText('On master 21b55eb')).toBeTruthy();
  });

  it('offers what can be done with one from the dots and from a right-click', () => {
    const asked: string[] = [];
    const view = mount({
      stashes: [stash('master@78d0a2d', 'a'.repeat(40))],
      onStashMenu: (_e: MouseEvent, s: { name: string }) => asked.push(s.name),
    });

    const dots = view.getByTitle('What can be done with master@78d0a2d');
    void fireEvent.click(dots);
    void fireEvent.contextMenu(view.getByText('On master'));

    expect(asked).toEqual(['master@78d0a2d', 'master@78d0a2d']);
  });

  it('will not send you to a stash it cannot show you', () => {
    // A stash whose commit is outside the loaded walk has no row to reveal. Clicking one used
    // to do nothing at all, with nothing to say why.
    const picked: number[] = [];
    const view = mount({
      stashes: [stash('master@78d0a2d', 'a'.repeat(40), null)],
      onSelect: (row: number) => picked.push(row),
    });

    const row = view.getByText('On master').closest('button');
    expect(row?.hasAttribute('disabled')).toBe(true);
    void fireEvent.click(row as HTMLElement);
    expect(picked).toEqual([]);
  });

  it('says so when there is nothing stashed, with the count rather than a sentence', () => {
    const section = mount().container.querySelector('[data-section="stashes"]');
    expect(section?.querySelector('.head .count')?.textContent?.trim()).toBe('0');
    expect(section?.querySelectorAll('button.ref')).toHaveLength(0);
    expect(section?.textContent).not.toContain('Nothing stashed');
  });

  it('marks each branch and tag with its kind, and the branch checked out with the tick', () => {
    const view = mount({
      head: 'master',
      groups: {
        local: [ref('master'), ref('spike')],
        remote: [],
        tags: [tag('v1.0')],
        stashes: [],
      },
    });
    const tick = (name: string) => view.getByText(name).closest('button')?.querySelector('.tick');
    expect(tick('master')?.classList.contains('kind')).toBe(false);
    expect(tick('master')?.querySelector('.ref-mark')).toBeNull();
    expect(tick('spike')?.classList.contains('kind')).toBe(true);
    expect(tick('spike')?.querySelector('.ref-mark')).not.toBeNull();
    expect(tick('v1.0')?.querySelector('.ref-mark')).not.toBeNull();
  });

  it('offers to hide a branch, and keeps saying so once it is hidden', async () => {
    // The eye is revealed by hovering, like the dots beside it — except when the branch is
    // already hidden. Left to the hover, the only thing on screen saying a branch is missing
    // from the graph would be behind the pointer.
    const asked: string[] = [];
    const view = mount({
      groups: { local: [ref('master'), ref('spike')], remote: [], tags: [], stashes: [] },
      scope: { solo: null, hidden: ['refs/heads/spike'] },
      onToggleHidden: (r: PlacedRef) => asked.push(r.name),
    });

    const rows = view.container.querySelectorAll('li .row');
    const shown = rows[0]?.querySelector('.eye');
    const hidden = rows[1]?.querySelector('.eye');

    expect(shown?.classList.contains('off')).toBe(false);
    expect(hidden?.classList.contains('off')).toBe(true);
    expect(rows[1]?.classList.contains('outside')).toBe(true);

    await fireEvent.click(hidden as HTMLElement);
    expect(asked).toEqual(['refs/heads/spike']);
  });

  it('says solo is on, names the branch, and offers the way out', async () => {
    // Soloing takes every other branch off the graph at once. Without this the window is
    // simply missing most of its commits, with nothing saying why or how to get them back.
    let left = 0;
    let unhidden = 0;
    const view = mount({
      groups: { local: [ref('master'), ref('spike')], remote: [], tags: [], stashes: [] },
      scope: { solo: 'refs/heads/spike', hidden: ['refs/heads/old'] },
      onLeaveSolo: () => (left += 1),
      onShowEverything: () => (unhidden += 1),
    });

    expect(view.getByText('SOLO')).toBeTruthy();
    // In the banner, not merely somewhere in the list: naming it is the whole point.
    expect(view.container.querySelector('.solo-banner .who')?.textContent).toBe('spike');

    const rows = view.container.querySelectorAll('li .row');
    expect(rows[0]?.classList.contains('outside')).toBe(true);
    expect(rows[1]?.classList.contains('soloed')).toBe(true);

    // Leaving solo leaves solo and nothing else. Handing back the branches somebody hid
    // deliberately puts them in the graph with nothing on screen saying what did it.
    await fireEvent.click(view.getByText('Leave'));
    expect(left).toBe(1);
    expect(unhidden).toBe(0);
  });

  it('sends you to a branch the walk left out rather than doing nothing', async () => {
    // Under solo almost every row has no row number, and a disabled list of branches reads as
    // a panel that has broken rather than one that was narrowed on purpose.
    const asked: string[] = [];
    const view = mount({
      groups: { local: [ref('master', null)], remote: [], tags: [], stashes: [] },
      scope: { solo: 'refs/heads/spike', hidden: [] },
      onSelectRef: (r: PlacedRef) => asked.push(r.name),
    });

    const row = view.getByText('master').closest('button');
    expect(row?.hasAttribute('disabled')).toBe(false);
    await fireEvent.click(row as HTMLElement);
    expect(asked).toEqual(['refs/heads/master']);
  });

  it('counts what is hidden when nothing is soloed', () => {
    const view = mount({
      groups: { local: [ref('master'), ref('spike')], remote: [], tags: [], stashes: [] },
      scope: { solo: null, hidden: ['refs/heads/spike'] },
    });
    expect(view.getByText('1 hidden')).toBeTruthy();
    // The count is of the refs the graph is drawn from, which a hidden one no longer is: it
    // read "Viewing 2 refs" under "1 hidden".
    expect(view.container.querySelector('.viewing')?.textContent?.replace(/\s+/gu, ' ').trim()).toBe(
      'Viewing 1 ref',
    );
  });

  it('stops counting the repository refs while one branch is soloed', () => {
    // The banner and the count were answering the same question differently: the banner says
    // the walk is one branch, and the count counts every ref there is. On the kernel that read
    // "Viewing 946 refs" under a banner saying the graph was drawn from one of them.
    const open = mount({
      groups: { local: [ref('master'), ref('spike')], remote: [], tags: [], stashes: [] },
      scope: { solo: null, hidden: [] },
    });
    expect(open.container.textContent).toContain('Viewing');
    cleanup();

    const soloed = mount({
      groups: { local: [ref('master'), ref('spike')], remote: [], tags: [], stashes: [] },
      scope: { solo: 'refs/heads/spike', hidden: [] },
    });
    expect(soloed.container.querySelector('.solo-banner')).not.toBeNull();
    expect(soloed.container.textContent).not.toContain('Viewing');
  });
});

describe('the caret the filter is asked for', () => {
  /**
   * The sidebar is mounted again each time a tab is chosen. Once `/` had been pressed, every
   * tab chosen afterwards put the caret in the filter, and the arrows or S typed at the graph
   * went into the text field instead.
   */
  it('is answered once, and not again by a sidebar that appears later', async () => {
    const answered = vi.fn();
    const first = mount({ focusFilter: true, onFilterFocused: answered });
    expect(document.activeElement).toBe(first.container.querySelector('.filter'));
    expect(answered).toHaveBeenCalledOnce();
    first.unmount();

    const later = mount({ focusFilter: false });
    await new Promise((r) => setTimeout(r, 20));
    expect(document.activeElement).not.toBe(later.container.querySelector('.filter'));
  });

  it('is taken when asked for after the sidebar is there', async () => {
    const { container, rerender } = mount({ focusFilter: false });
    await rerender({ focusFilter: true });
    expect(document.activeElement).toBe(container.querySelector('.filter'));
  });
});

describe('the filter and the counts beside each section', () => {
  /**
   * Every heading carries a count of what is under it. Two of them used to report the whole
   * repository while the filter was narrowing the rows: "Stashes 2" stood over "Nothing
   * stashed.", and the remote heading disagreed with the remote listed under it.
   */
  function counts(container: HTMLElement): Record<string, string> {
    const out: Record<string, string> = {};
    for (const head of container.querySelectorAll('section > .head, section .head-row .head')) {
      const label = head.textContent?.replace(/\s+/gu, ' ').trim() ?? '';
      const parts = /^(.*?)\s*(\d+)$/u.exec(label);
      if (parts?.[1] && parts[2]) out[parts[1]] = parts[2];
    }
    return out;
  }

  it('narrows the remote and stash counts with everything else', async () => {
    const { container } = mount({
      groups: {
        local: [ref('master'), ref('lanes')],
        remote: [
          { ...ref('origin/lanes'), name: 'refs/remotes/origin/lanes', kind: { kind: 'remote_branch', remote: 'origin' } },
          { ...ref('origin/other'), name: 'refs/remotes/origin/other', kind: { kind: 'remote_branch', remote: 'origin' } },
        ],
        tags: [],
        stashes: [],
      },
      remotes: [{ name: 'origin', fetchUrl: 'https://example.invalid/x.git', pushUrls: [], pushesWhereItFetches: false }],
      stashes: [stash('stash@{0}', 'a'.repeat(40)), stash('stash@{1}', 'b'.repeat(40))],
      collapsed: {},
    });

    expect(counts(container)['Remote'], 'everything, before the filter').toBe('2');
    expect(counts(container)['Stashes']).toBe('2');

    const field = container.querySelector('input') as HTMLInputElement;
    field.value = 'lanes';
    await fireEvent.input(field);

    expect(counts(container)['Remote'], 'one remote branch matches').toBe('1');
    expect(counts(container)['Stashes'], 'and no stash does').toBe('0');
  });
});

// @vitest-environment happy-dom
import { render } from '@testing-library/svelte';
import { fireEvent } from '@testing-library/dom';
import { describe, expect, it, vi } from 'vitest';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('../../src/ipc/invoke', () => ({ invoke: vi.fn(), isPreview: () => false }));
// The window subscribes to terminal output and to repository changes. Neither channel
// exists without the Tauri shell, and the real `listen` throws rather than returning.
vi.mock('@tauri-apps/api/event', () => ({ listen: async () => () => undefined }));
vi.mock('@tauri-apps/plugin-dialog', () => ({ open: vi.fn() }));

import DiffView from '../../src/app/DiffView.svelte';
import { DiffState } from '../../src/state/diff.svelte';
import type { FileDiff, Line, LineKind } from '../../src/ipc/types';
import { ViewsState } from '../../src/state/views.svelte';

function line(kind: LineKind, text: string, oldNo: number | null, newNo: number | null): Line {
  return { kind, text, oldNo, newNo, noNewline: false };
}

function fileDiff(): FileDiff {
  return {
    path: 'kernel/sched/core.c',
    oldPath: null,
    change: 'modified',
    binary: false,
    added: 1,
    removed: 1,
    tooLarge: false,
  mode: null,
    hunks: [
      {
        header: '@@ -1,3 +1,3 @@',
        oldStart: 1,
        oldLines: 3,
        newStart: 1,
        newLines: 3,
        lines: [
          line('context', 'one', 1, 1),
          line('remove', 'two', 2, null),
          line('add', 'TWO', null, 2),
          line('context', 'three', 3, 3),
        ],
      },
    ],
  };
}

function mounted(mode: 'inline' | 'split') {
  const diff = new DiffState(new ViewsState());
  diff.path = 'kernel/sched/core.c';
  diff.file = fileDiff();
  diff.setMode(mode);
  return render(DiffView, { props: { diff, onClose: () => {}, onPart: () => {} } });
}

describe('the diff viewer', () => {
  it('keeps the reading keys in the diff once it has the focus', async () => {
    // The window walks the commits on the same keys, and a diff opened from a commit closes
    // when the selection leaves it: ↓ pressed to read further down closed the file instead.
    const { container } = mounted('inline');
    const scroll = container.querySelector('.scroll') as HTMLElement;
    expect(scroll.tabIndex).toBe(0);
    const heard = vi.fn();
    window.addEventListener('keydown', heard);
    for (const key of ['ArrowDown', 'ArrowUp', 'PageDown', 'Home', 'End', 'j', 'k']) {
      await fireEvent.keyDown(scroll, { key });
    }
    // Escape still reaches the window, which is what closes the file.
    await fireEvent.keyDown(scroll, { key: 'Escape' });
    window.removeEventListener('keydown', heard);
    expect(heard.mock.calls.map((c) => (c[0] as KeyboardEvent).key)).toEqual(['Escape']);
  });

  it('shows one row per line inline, with both numberings', () => {
    const { container } = mounted('inline');
    const rows = [...container.querySelectorAll('tbody tr')].filter(
      (r) => !r.classList.contains('hunk'),
    );
    expect(rows).toHaveLength(4);
    const added = rows.find((r) => r.classList.contains('add'));
    expect(added?.textContent).toContain('TWO');
    // The removed line keeps its old number and has no new one.
    const removed = rows.find((r) => r.classList.contains('remove'));
    const cells = [...(removed?.querySelectorAll('td.no') ?? [])].map((c) => c.textContent);
    expect(cells).toEqual(['2', '']);
  });

  it('puts the two sides opposite each other when split', () => {
    const { container } = mounted('split');
    const rows = [...container.querySelectorAll('.line')];
    // Context, the replaced pair, context: three rows, not four.
    expect(rows).toHaveLength(3);
    const middle = rows[1];
    const texts = [...(middle?.querySelectorAll('.cell') ?? [])].map((c) => c.textContent);
    expect(texts).toEqual(['two', 'TWO']);
  });

  it('builds only the rows the viewport can hold', () => {
    // A whole file is thousands of rows; a table that size is what made scrolling crawl.
    const lines = Array.from({ length: 4000 }, (_, i) => ({
      kind: 'context' as const,
      text: `line ${i}`,
      oldNo: i + 1,
      newNo: i + 1,
      noNewline: false,
    }));
    const diff = new DiffState(new ViewsState());
    diff.setMode('split');
    diff.path = 'big.txt';
    diff.file = {
      ...fileDiff(),
      path: 'big.txt',
      hunks: [{ header: '@@', oldStart: 1, oldLines: 4000, newStart: 1, newLines: 4000, lines }],
    };
    const { container } = render(DiffView, { props: { diff, onClose: () => {}, onPart: () => {} } });

    const drawn = container.querySelectorAll('.line').length;
    expect(drawn).toBeGreaterThan(0);
    expect(drawn).toBeLessThan(200);
    // The sheet still stands for the whole file, so the scrollbar means what it says.
    const sheet = container.querySelector('.sheet');
    expect(sheet?.getAttribute('style')).toContain(`${4000 * 17}px`);
  });

  it('keeps Diff, Blame and History in one place as the view changes', () => {
    // Everything that comes and goes with the view — the layout toggle, whole file, the step
    // arrows — has to sit after the free space, or choosing Blame slides the three tabs a
    // quarter of the header to the right, out from under the pointer that just chose one.
    const where = (view: 'diff' | 'blame') => {
      const diff = new DiffState(new ViewsState());
      diff.path = 'kernel/sched/core.c';
      diff.file = fileDiff();
      diff.setView(view);
      const { container } = render(DiffView, {
        props: { diff, onClose: () => {}, onPart: () => {} },
      });
      const bar = container.querySelector('header .bar');
      const kids = [...(bar?.children ?? [])];
      const tabs = kids.findIndex((e) => e.getAttribute('aria-label') === 'What to show about this file');
      return { tabs, spread: kids.findIndex((e) => e.classList.contains('spread')) };
    };

    const asDiff = where('diff');
    const asBlame = where('blame');
    expect(asDiff.tabs).toBeGreaterThanOrEqual(0);
    expect(asBlame.tabs).toBe(asDiff.tabs);
    // And the free space is what everything after them is pushed against.
    expect(asDiff.spread).toBe(asDiff.tabs + 1);
    expect(asBlame.spread).toBe(asBlame.tabs + 1);
  });

  it('says a file this commit did not touch in its ordinary voice', () => {
    // The "all files" tree is mostly files the commit did not touch, and opening one is a
    // reasonable thing to do. It answered in the same alarm red as a git failure.
    const diff = new DiffState(new ViewsState());
    diff.path = 'README';
    diff.empty = 'This commit did not change that file.';
    const { container } = render(DiffView, {
      props: { diff, onClose: () => {}, onPart: () => {} },
    });

    expect(container.querySelector('.error')).toBeNull();
    expect(container.querySelector('.muted')?.textContent).toContain('did not change that file');
  });

  it('will not offer to blame a binary file', async () => {
    // git answers for one all the same, treating its bytes as lines, and the pane painted four
    // kilobytes of replacement characters. The diff beside it already says "Binary file".
    const diff = new DiffState(new ViewsState());
    diff.path = 'logo.bin';
    diff.file = { ...fileDiff(), path: 'logo.bin', binary: true, hunks: [] };
    const view = render(DiffView, { props: { diff, onClose: () => {}, onPart: () => {} } });

    const blame = [...view.container.querySelectorAll('button')].find(
      (b) => b.textContent?.trim() === 'Blame',
    ) as HTMLButtonElement;
    expect(blame.disabled).toBe(true);
    expect(blame.title).toContain('no lines to blame');
  });

  it('offers to stage an unstaged hunk as edited, handing over its new side as text', async () => {
    const diff = new DiffState(new ViewsState());
    diff.path = 'kernel/sched/core.c';
    diff.source = 'unstaged';
    diff.file = fileDiff();
    diff.setMode('inline');
    const edits: [number, string][] = [];
    const view = render(DiffView, {
      props: { diff, onClose: () => {}, onPart: () => {}, onEdit: (h: number, t: string) => edits.push([h, t]) },
    });
    const edit = [...view.container.querySelectorAll('.hunk-acts button')].find(
      (b) => b.textContent?.trim() === 'Edit…',
    ) as HTMLButtonElement;
    await fireEvent.click(edit);
    // Context and the added line, not the removed one: what the index will hold.
    expect(edits).toEqual([[0, 'one\nTWO\nthree\n']]);
  });

  it('offers no edit for a hunk that is already staged', () => {
    const diff = new DiffState(new ViewsState());
    diff.path = 'kernel/sched/core.c';
    diff.source = 'staged';
    diff.file = fileDiff();
    diff.setMode('inline');
    const view = render(DiffView, { props: { diff, onClose: () => {}, onPart: () => {} } });
    const labels = [...view.container.querySelectorAll('.hunk-acts button')].map((b) => b.textContent?.trim());
    expect(labels).not.toContain('Edit…');
  });

  it('picks a run of blame lines and offers their history', async () => {
    const diff = new DiffState(new ViewsState());
    diff.path = 'a.c';
    diff.file = fileDiff();
    diff.setView('blame');
    diff.blame = {
      chunks: [{ oid: 'a'.repeat(40), finalLine: 1, origLine: 1, lines: 3 }],
      commits: {
        ['a'.repeat(40)]: {
          oid: 'a'.repeat(40),
          author: { name: 'Ada', email: 'ada@example.com', time: 1_700_000_000, offset: 0 },
          summary: 'first',
          filename: 'a.c',
        },
      },
    } as unknown as NonNullable<typeof diff.blame>;
    diff.text = 'one\ntwo\nthree\n';
    const asked: [number, number][] = [];
    diff.historyOfLines = async (a: number, b: number) => {
      asked.push([a, b]);
    };
    const view = render(DiffView, { props: { diff, onClose: () => {}, onPart: () => {} } });

    const numbers = view.container.querySelectorAll('.file-sheet.blame .no');
    // Not `.pick`: that is the line-staging button's class, and its full width pushed the
    // code column a quarter of the pane to the right in the real window.
    expect(numbers[0]?.classList.contains('pick')).toBe(false);
    await fireEvent.click(numbers[2] as HTMLElement);
    await fireEvent.click(numbers[0] as HTMLElement, { shiftKey: true });
    expect(view.container.querySelectorAll('.file-line.ranged')).toHaveLength(3);
    expect(view.container.querySelector('.line-range')?.textContent).toContain('lines 1–3 picked');

    const go = view.container.querySelector('.line-range .go') as HTMLButtonElement;
    expect(go.textContent).toContain('History of these lines');
    await fireEvent.click(go);
    expect(asked).toEqual([[1, 3]]);

    // A second click on a single picked line lets it go.
    await fireEvent.click(view.container.querySelector('.line-range button[aria-label]') as HTMLElement);
    await fireEvent.click(numbers[1] as HTMLElement);
    expect(view.container.querySelector('.line-range .go')?.textContent).toContain('this line');
    await fireEvent.click(numbers[1] as HTMLElement);
    // The bar stays, saying how to pick, so nothing below it moves.
    expect(view.container.querySelector('.line-range .go')).toBeNull();
    expect(view.container.querySelector('.line-range')?.textContent).toContain('Pick a line number');
  });

  it('builds only the lines on screen of a long blame', () => {
    // Every line was a table row, and on the kernel's MAINTAINERS that was a hundred thousand
    // cells before the first paint.
    const diff = new DiffState(new ViewsState());
    diff.path = 'MAINTAINERS';
    diff.file = fileDiff();
    diff.setView('blame');
    diff.blame = {
      chunks: [{ oid: 'a'.repeat(40), finalLine: 1, origLine: 1, lines: 5000 }],
      commits: {
        ['a'.repeat(40)]: {
          oid: 'a'.repeat(40),
          author: { name: 'Ada', email: 'ada@example.com', time: 1_700_000_000, offset: 0 },
          summary: 'first',
          filename: 'MAINTAINERS',
        },
      },
    } as unknown as NonNullable<typeof diff.blame>;
    diff.text = Array.from({ length: 5000 }, (_, i) => `line ${i + 1}`).join('\n') + '\n';
    const view = render(DiffView, { props: { diff, onClose: () => {}, onPart: () => {} } });

    const sheet = view.container.querySelector('.file-sheet.blame') as HTMLElement;
    expect(sheet.style.height).toBe(`${5000 * 17}px`);
    const built = view.container.querySelectorAll('.file-line');
    expect(built.length).toBeGreaterThan(0);
    expect(built.length).toBeLessThan(100);
    // The chip is on the first line of its run and nowhere else.
    expect(view.container.querySelectorAll('.chip')).toHaveLength(1);
  });

  it('shows the file a line at a time, with nobody beside it', () => {
    const diff = new DiffState(new ViewsState());
    diff.path = 'a.c';
    diff.file = fileDiff();
    diff.setView('file');
    diff.contents = { kind: 'text', text: 'one\n\ttwo\nthree\n', before: false };
    const view = render(DiffView, { props: { diff, onClose: () => {}, onPart: () => {} } });

    const sheet = view.container.querySelector('.file-sheet') as HTMLElement;
    expect(sheet.classList.contains('blame')).toBe(false);
    expect([...sheet.querySelectorAll('.no')].map((n) => n.textContent)).toEqual(['1', '2', '3']);
    expect([...sheet.querySelectorAll('.text')].map((n) => n.textContent)).toEqual(['one', '\ttwo', 'three']);
    expect(sheet.querySelector('.author')).toBeNull();
    // Wide enough for its widest line, with a tab counted at the eight columns it is drawn at.
    expect(sheet.style.minWidth).toContain(' 11ch');
    expect(view.container.querySelector('header .note')).toBeNull();
  });

  it('says when the file shown is how it was before the change deleted it', () => {
    const diff = new DiffState(new ViewsState());
    diff.path = 'gone.c';
    diff.file = { ...fileDiff(), change: 'deleted' };
    diff.setView('file');
    diff.contents = { kind: 'text', text: 'gone\n', before: true };
    const view = render(DiffView, { props: { diff, onClose: () => {}, onPart: () => {} } });
    expect(view.container.querySelector('header .note')?.textContent).toContain('this change deleted it');
  });

  it('offers the file itself where the change has nothing to show for it', async () => {
    // "View all files" is mostly files the commit did not touch, and the pane said so and
    // stopped there.
    const diff = new DiffState(new ViewsState());
    diff.path = 'README';
    diff.empty = 'This commit did not change that file.';
    const view = render(DiffView, { props: { diff, onClose: () => {}, onPart: () => {} } });
    const show = [...view.container.querySelectorAll('button')].find(
      (b) => b.textContent?.trim() === 'Show the file',
    ) as HTMLButtonElement;
    await fireEvent.click(show);
    expect(diff.view).toBe('file');
  });

  it('opens side by side on the first change only once the whole file is on screen', async () => {
    // Switching layout keeps the inline answer up while the whole file is read. Placed on that,
    // the view stayed where its few rows put it once the real answer came.
    const diff = new DiffState(new ViewsState());
    diff.path = 'a.c';
    diff.file = fileDiff();
    diff.setMode('split');
    const view = render(DiffView, { props: { diff, onClose: () => {}, onPart: () => {} } });
    const scroller = view.container.querySelector('.scroll') as HTMLElement;
    await Promise.resolve();
    expect(scroller.scrollTop).toBe(0);

    const long = Array.from({ length: 400 }, (_, i) => line('context', `l${i + 1}`, i + 1, i + 1));
    long.splice(300, 0, line('add', 'new', null, 301));
    diff.file = { ...fileDiff(), hunks: [{ header: '@@', oldStart: 1, oldLines: 400, newStart: 1, newLines: 401, lines: long }] };
    diff.readWhole = true;
    await vi.waitFor(() => expect(scroller.scrollTop).toBeGreaterThan(200 * 17));
  });

  it('opens the unchanged lines between hunks a step at a time, numbered on both sides', async () => {
    // Fifty lines; three changed at 10 and two lines added at 40.
    const text = Array.from({ length: 52 }, (_, i) => `line ${i + 1}`).join('\n') + '\n';
    const file: FileDiff = {
      ...fileDiff(),
      hunks: [
        {
          header: '@@ -10,1 +10,1 @@', oldStart: 10, oldLines: 1, newStart: 10, newLines: 1,
          lines: [line('remove', 'old 10', 10, null), line('add', 'line 10', null, 10)],
        },
        {
          header: '@@ -39,0 +40,2 @@', oldStart: 39, oldLines: 0, newStart: 40, newLines: 2,
          lines: [line('add', 'line 40', null, 40), line('add', 'line 41', null, 41)],
        },
      ],
    };
    const parts: [string, number, number[]][] = [];
    const diff = new DiffState(new ViewsState());
    diff.path = 'a.c';
    diff.source = 'unstaged';
    diff.file = file;
    diff.setMode('inline');
    diff.readSides = async () => {};
    const view = render(DiffView, {
      props: { diff, onClose: () => {}, onPart: (p: string, h: number, l: number[]) => parts.push([p, h, l]) },
    });
    // Nothing to open until the new side is read, and only the new side of this answer.
    expect(view.container.querySelector('tr.gap')).toBeNull();
    diff.sideTexts = { file: { ...file }, before: null, after: text };
    await Promise.resolve();
    expect(view.container.querySelector('tr.gap')).toBeNull();
    diff.sideTexts = { file: diff.file as FileDiff, before: null, after: text };
    await vi.waitFor(() => expect(view.container.querySelectorAll('tr.gap')).toHaveLength(3));

    const bars = () => [...view.container.querySelectorAll('tr.gap')];
    const named = (bar: Element | undefined, words: string) =>
      [...(bar?.querySelectorAll('button') ?? [])].find((b) => b.textContent?.includes(words)) as HTMLElement;
    // Before the first hunk, nine lines: one button for all of them.
    expect(bars()[0]?.textContent).toContain('All 9 unchanged lines');
    // Between the two, 11 to 39: twenty under the first change, then the other nine.
    await fireEvent.click(named(bars()[1], '20 more'));
    const opened = () => [...view.container.querySelectorAll('tr.opened')];
    expect(opened()).toHaveLength(20);
    expect([...(opened()[0]?.querySelectorAll('td.no') ?? [])].map((n) => n.textContent)).toEqual(['11', '11']);
    expect(bars()[1]?.textContent).toContain('All 9 unchanged lines');
    await fireEvent.click(named(bars()[1], 'All 9'));
    expect(opened()).toHaveLength(29);
    // After the last: 42 to 52 on the new side are 40 to 50 on the old, two lines having been added.
    await fireEvent.click(named(bars().at(-1), 'All 11'));
    const last = opened().at(-1);
    expect([...(last?.querySelectorAll('td.no') ?? [])].map((n) => n.textContent)).toEqual(['50', '52']);
    expect(last?.textContent).toContain('line 52');

    // Opened lines are not part of any hunk, so staging still names the hunk's own lines.
    const added = [...view.container.querySelectorAll('tr.add button.pick')];
    await fireEvent.click(added[1] as HTMLElement);
    const stage = [...view.container.querySelectorAll('.hunk-acts button')].find((b) =>
      b.textContent?.includes('Stage 1 line'),
    ) as HTMLElement;
    await fireEvent.click(stage);
    expect(parts).toEqual([['stage', 1, [0]]]);
    // A later test finds its "Stage 1 line" anywhere on the page.
    view.unmount();
  });

  it('steps inline from one change to the next, a change that only removes lines included', async () => {
    // It looked for `tr.delete`, which no row is, and centred each row it found below the line
    // it measured from, so the next press found the same row again.
    const lines = [
      line('context', 'a', 1, 1), line('context', 'b', 2, 2),
      line('add', 'new 1', null, 3), line('add', 'new 2', null, 4),
      ...['c', 'd', 'e', 'f', 'g', 'h'].map((t, i) => line('context', t, 3 + i, 5 + i)),
      line('remove', 'gone 1', 9, null), line('remove', 'gone 2', 10, null),
      line('context', 'i', 11, 11),
    ];
    const diff = new DiffState(new ViewsState());
    diff.path = 'a.c';
    diff.file = { ...fileDiff(), hunks: [{ header: '@@', oldStart: 1, oldLines: 11, newStart: 1, newLines: 11, lines }] };
    diff.setMode('inline');
    const view = render(DiffView, { props: { diff, onClose: () => {}, onPart: () => {} } });

    // A pane 90 pixels tall at 100, and every row 17 pixels below the one before it.
    const scroller = view.container.querySelector('.scroll') as HTMLElement;
    Object.defineProperty(scroller, 'clientHeight', { value: 90 });
    scroller.getBoundingClientRect = () => ({ top: 100 }) as DOMRect;
    [...view.container.querySelectorAll('tr')].forEach((row, i) => {
      row.getBoundingClientRect = () => ({ top: 100 + i * 17 - scroller.scrollTop }) as DOMRect;
    });

    const next = view.container.querySelector('button[title="Next change"]') as HTMLElement;
    const previous = view.container.querySelector('button[title="Previous change"]') as HTMLElement;
    const went: number[] = [];
    for (const button of [next, next, next, previous]) {
      await fireEvent.click(button);
      went.push(scroller.scrollTop);
    }
    // Each run's first line a third of the way down: the additions, the removals, nothing
    // further, and back to the additions.
    expect(went).toEqual([21, 157, 157, 21]);
  });

  it('offers to go to a blamed commit, blame before it, or copy it, from its chip', async () => {
    const diff = new DiffState(new ViewsState());
    diff.path = 'a.c';
    diff.file = fileDiff();
    diff.setView('blame');
    const commit = (oid: string, summary: string, previous: { oid: string; filename: string } | null, boundary: boolean) => ({
      oid,
      author: { name: 'Ada', email: 'ada@example.com', time: 1_700_000_000, offset: 0 },
      summary,
      filename: 'a.c',
      previous,
      boundary,
    });
    diff.blame = {
      chunks: [
        { oid: 'a'.repeat(40), finalLine: 1, origLine: 1, lines: 2 },
        { oid: 'b'.repeat(40), finalLine: 3, origLine: 5, lines: 1 },
      ],
      commits: {
        ['a'.repeat(40)]: commit('a'.repeat(40), 'root', null, true),
        ['b'.repeat(40)]: commit('b'.repeat(40), 'rename', { oid: 'c'.repeat(40), filename: 'old.c' }, false),
      },
      skipping: { kind: 'listed', count: 2 },
    } as unknown as NonNullable<typeof diff.blame>;
    diff.text = 'one\ntwo\nthree\n';
    const steps: unknown[] = [];
    diff.blameBefore = async (step) => {
      steps.push(step);
    };
    let skip: boolean | null = null;
    diff.setSkipListed = async (on) => {
      skip = on;
    };
    const shown: string[] = [];
    const view = render(DiffView, {
      props: { diff, onClose: () => {}, onPart: () => {}, onShowCommit: (oid: string) => shown.push(oid) },
    });
    const item = (label: string) =>
      [...document.querySelectorAll('[role="menuitem"], .menu button')].find((b) =>
        b.textContent?.includes(label),
      ) as HTMLButtonElement | undefined;

    // A root commit is a boundary: there is nothing before it to blame.
    const chips = view.container.querySelectorAll('.chip');
    await fireEvent.click(chips[0] as HTMLElement);
    expect(item('Blame before this commit')?.disabled).toBe(true);
    await fireEvent.click(item('Show commit in graph') as HTMLElement);
    expect(shown).toEqual(['a'.repeat(40)]);

    // The other came from another name, and the reader's line goes with them.
    await fireEvent.click(chips[1] as HTMLElement);
    await fireEvent.click(item('Blame before this commit') as HTMLElement);
    expect(steps).toEqual([{ rev: 'c'.repeat(40), path: 'old.c', past: 'rename', line: 5, back: 3 }]);

    // What is skipped says so, and a click names those commits instead.
    const toggle = [...view.container.querySelectorAll('header button')].find((b) =>
      b.textContent?.includes('Skipping 2 listed'),
    ) as HTMLElement;
    await fireEvent.click(toggle);
    expect(skip).toBe(false);
    view.unmount();
  });

  it('keeps the picked-lines bar one height, hint or pick', () => {
    // happy-dom lays nothing out, so the rule is what is checked: a height set, not a minimum
    // its contents can grow past, and a hint that cannot wrap onto a second line.
    const rules = [...document.styleSheets]
      .flatMap((sheet) => [...(sheet.cssRules ?? [])])
      .map((r) => r.cssText);
    expect(rules.find((t) => /\.line-range[^{ ]*\s*\{[^}]*\bheight:\s*30px/u.test(t))).toBeDefined();
    expect(rules.find((t) => /\.line-range[^{]*>\s*span[^{]*\{[^}]*white-space:\s*nowrap/u.test(t))).toBeDefined();
  });

  it('keeps the words on a header button on one line', () => {
    // Beside a long "Before …" note, "Skipping 1 listed" wrapped onto a second line and out of
    // its button. The notes are what give way, with an ellipsis; the buttons keep their words.
    const rules = [...document.styleSheets]
      .flatMap((sheet) => [...(sheet.cssRules ?? [])])
      .map((r) => r.cssText);
    expect(
      rules.find((t) => /^\.wider[^{,]*\{[^}]*white-space:\s*nowrap[^}]*flex-shrink:\s*0/u.test(t)),
    ).toBeDefined();
  });

  it('styles a line picked for staging as a row, not as the line-range bar', () => {
    // 1.4.0 gave the bar the class the picked rows already had, so its flex, sticky, 30px
    // rule turned a picked line into a short box drawn over the line numbers.
    const selectors = [...document.styleSheets]
      .flatMap((sheet) => [...(sheet.cssRules ?? [])])
      .map((r) => (r as CSSStyleRule).selectorText ?? '')
      .flatMap((s) => s.split(','))
      .filter((s) => /\.picked\b/u.test(s));
    expect(selectors.length).toBeGreaterThan(0);
    for (const s of selectors) expect(s.trim()).toMatch(/^tr\.picked/u);
  });

  it('shows a blame that failed rather than waiting on it for ever', () => {
    const diff = new DiffState(new ViewsState());
    diff.path = 'vendor/sub';
    diff.file = fileDiff();
    diff.setView('blame');
    diff.sideError = 'fatal: no such path vendor/sub in HEAD';
    const view = render(DiffView, { props: { diff, onClose: () => {}, onPart: () => {} } });

    expect(view.container.textContent).toContain('no such path vendor/sub');
    expect(view.container.textContent).not.toContain('Working out who wrote each line');
  });

  it('forgets which lines were picked when the diff is read again', async () => {
    // Staging part of a hunk reloads the same file in the same mode, and the hunks that come
    // back hold different lines under the same indices. Kept, the bar went on offering "Stage
    // 1 line" for a line nobody had picked, and git answered the patch built from it with
    // "corrupt patch at line 12".
    const diff = new DiffState(new ViewsState());
    diff.path = 'kernel/sched/core.c';
    diff.source = 'unstaged';
    diff.file = fileDiff();
    diff.setMode('inline');
    const view = render(DiffView, { props: { diff, onClose: () => {}, onPart: () => {} } });

    await fireEvent.click(view.container.querySelector('button.pick') as HTMLElement);
    expect(view.getByText('Stage 1 line')).toBeTruthy();

    // The same path, the same mode, a fresh read: the picks belong to the rows that are gone.
    diff.file = fileDiff();
    await Promise.resolve();
    expect(view.queryByText('Stage 1 line')).toBeNull();
  });

  it('offers no staging or discarding on a commit picked from the file\'s history', () => {
    // The buttons send a hunk's index, which is read against the working copy. Shown over an
    // old commit's change, "Discard hunk" threw away whichever uncommitted hunk had that index:
    // work in no commit, gone, while the screen showed a line from a year ago.
    const diff = new DiffState(new ViewsState());
    diff.path = 'kernel/sched/core.c';
    diff.source = 'unstaged';
    diff.file = fileDiff();
    diff.setMode('inline');
    diff.setView('history');
    diff.history = [];
    diff.atCommit = 'a'.repeat(40);
    const view = render(DiffView, { props: { diff, onClose: () => {}, onPart: () => {} } });

    // Within this view: the page still holds the views earlier tests rendered.
    const said = view.container.textContent ?? '';
    expect(said).toContain('TWO');
    expect(said).not.toContain('Stage hunk');
    expect(said).not.toContain('Discard hunk');
    expect(view.container.querySelector('button.pick')).toBeNull();
  });

  it('stages nothing by part while whitespace is ignored, and says how to', () => {
    // The hunks read past whitespace are not the file's: staging "this hunk" staged all of it.
    const diff = new DiffState(new ViewsState());
    diff.path = 'kernel/sched/core.c';
    diff.source = 'unstaged';
    diff.file = fileDiff();
    diff.setMode('inline');
    diff.setIgnoreWhitespace(true);
    const view = render(DiffView, { props: { diff, onClose: () => {}, onPart: () => {} } });

    const said = view.container.textContent ?? '';
    expect(said).not.toContain('Stage hunk');
    expect(said).toContain('Show whitespace to stage or discard part of this');
    expect(view.container.querySelector('button.pick')).toBeNull();
    diff.setIgnoreWhitespace(false);
  });

  it('picks a run of lines with Shift, leaving out the unchanged ones between', async () => {
    const diff = new DiffState(new ViewsState());
    diff.path = 'kernel/sched/core.c';
    diff.source = 'unstaged';
    diff.file = fileDiff();
    diff.file.hunks[0]?.lines.push(line('add', 'four', null, 4), line('add', 'five', null, 5));
    diff.setMode('inline');
    const onPart = vi.fn();
    const view = render(DiffView, { props: { diff, onClose: () => {}, onPart } });

    // The remove on row 1 and the last add on row 5, with a context line and two adds between.
    const picks = [...view.container.querySelectorAll('button.pick')] as HTMLElement[];
    await fireEvent.click(picks[0] as HTMLElement);
    await fireEvent.click(picks[picks.length - 1] as HTMLElement, { shiftKey: true });

    await fireEvent.click(view.getByText('Stage 4 lines'));
    expect(onPart).toHaveBeenCalledWith('stage', 0, [1, 2, 4, 5]);
  });

  it('shows the hunk header inline, and none side by side', () => {
    const inline = mounted('inline').container;
    const headers = [...inline.querySelectorAll('tr.hunk')];
    expect(headers).toHaveLength(1);
    expect(headers[0]?.textContent).toContain('@@ -1,3 +1,3 @@');

    // Side by side asks for the file end to end, so there is one hunk covering all of it and
    // a header saying which lines it spans is noise.
    const split = mounted('split').container;
    expect(split.querySelectorAll('tr.hunk')).toHaveLength(0);
  });

  it('says so for a binary file rather than showing an empty table', () => {
    const diff = new DiffState(new ViewsState());
    diff.path = 'logo.png';
    diff.file = { ...fileDiff(), path: 'logo.png', binary: true, hunks: [], added: null, removed: null };
    const { container } = render(DiffView, { props: { diff, onClose: () => {}, onPart: () => {} } });
    expect(container.textContent).toContain('Binary file');
    expect(container.querySelector('table')).toBeNull();
  });

  /**
   * git collapses an untracked directory to one entry — `? notes/` — rather than listing what
   * is inside it, which is what keeps `status` fast on a repository with a build tree in it.
   * Opening that entry answered "No line changes.", which is the opposite of what is true of a
   * directory full of new files.
   */
  it('says what an untracked directory is, rather than that nothing changed', () => {
    const diff = new DiffState(new ViewsState());
    diff.path = 'notes/';
    diff.file = { ...fileDiff(), path: 'notes/', change: 'added', hunks: [], added: 0, removed: 0 };
    const { container } = render(DiffView, { props: { diff, onClose: () => {}, onPart: () => {} } });
    expect(container.textContent).toContain('A directory of new files');
    expect(container.textContent).not.toContain('No line changes');
  });

  it('still says nothing changed for a file that really did not', () => {
    const diff = new DiffState(new ViewsState());
    diff.path = 'notes/deep.md';
    diff.file = { ...fileDiff(), path: 'notes/deep.md', hunks: [], added: 0, removed: 0 };
    const { container } = render(DiffView, { props: { diff, onClose: () => {}, onPart: () => {} } });
    expect(container.textContent).toContain('No line changes');
  });

  it('reports the error instead of a blank pane', () => {
    const diff = new DiffState(new ViewsState());
    diff.path = 'gone.c';
    diff.error = 'This commit did not change that file.';
    const { container } = render(DiffView, { props: { diff, onClose: () => {}, onPart: () => {} } });
    expect(container.querySelector('.error')?.textContent).toContain('did not change');
  });
});

describe('a comparison of two commits', () => {
  /** The panel as a compare opens it, with the remembered view left on history. */
  function compared() {
    const views = new ViewsState();
    const diff = new DiffState(views);
    diff.setView('history');
    diff.setMode('inline');
    diff.path = 'kernel/sched/core.c';
    diff.file = fileDiff();
    diff.source = 'compare';
    return diff;
  }

  it('shows the change itself, whatever view the last file was left on', () => {
    // Blame and history are about one file's past. A range has no single revision to have
    // one, and the panel used to show a file's history beside the range's diff.
    const diff = compared();
    expect(diff.view).toBe('diff');
    const { container } = render(DiffView, { props: { diff, onClose: () => {}, onPart: () => {} } });
    expect(container.querySelector('table.lines')).not.toBeNull();
    expect(container.querySelector('.file-sheet.blame')).toBeNull();
  });

  it('offers no blame or history tab for it', () => {
    const { container } = render(DiffView, {
      props: { diff: compared(), onClose: () => {}, onPart: () => {} },
    });
    const labels = [...container.querySelectorAll('header button')].map((b) => b.textContent?.trim());
    expect(labels).not.toContain('Blame');
    expect(labels).not.toContain('History');
  });

  it('leaves the remembered view alone, so the next file comes back to it', () => {
    const views = new ViewsState();
    const diff = new DiffState(views);
    diff.setView('blame');
    diff.source = 'compare';
    expect(diff.view).toBe('diff');
    diff.source = 'commit';
    expect(diff.view).toBe('blame');
  });
});

describe('the side-by-side layout', () => {
  it('gives each side half the width, whatever the lines hold', () => {
    // `1fr` is `minmax(auto, 1fr)`, so a column whose content cannot wrap — a long line under
    // `white-space: pre` — grows past its share and pushes everything after it along. That is
    // what put the right pane's gutter in the middle of the left pane's text and its code off
    // the side of the window.
    const diff = new DiffState(new ViewsState());
    diff.setMode('split');
    diff.path = 'kernel/sched/core.c';
    diff.file = fileDiff();
    const { container } = render(DiffView, { props: { diff, onClose: () => {}, onPart: () => {} } });

    const line = container.querySelector('.line') as HTMLElement;
    const columns = getComputedStyle(line).gridTemplateColumns;
    // Both code columns, not one: the gutters are fixed and the two halves share the rest.
    expect(columns.match(/minmax\(0/gu) ?? []).toHaveLength(2);
  });
});

describe('reading a change in its surroundings', () => {
  it('offers to widen the unified view to the whole file, and to narrow it again', async () => {
    const { container } = mounted('inline');
    const wider = container.querySelector('button.wider') as HTMLButtonElement;
    expect(wider, 'the unified view offers it').not.toBeNull();
    expect(wider.textContent?.trim()).toBe('Whole file');

    await fireEvent.click(wider);
    expect(
      (container.querySelector('button.wider') as HTMLButtonElement).textContent?.trim(),
    ).toBe('Changes only');
  });

  it('does not offer it side by side, which already shows the whole file', () => {
    const { container } = mounted('split');
    expect(container.querySelector('button.wider')).toBeNull();
  });

  it('carries next and previous change in the unified view too', () => {
    const { container } = mounted('inline');
    const steps = [...container.querySelectorAll('.steps button')] as HTMLButtonElement[];
    expect(steps.length, 'two buttons').toBe(2);
    expect(steps.map((b) => b.title)).toEqual(['Previous change', 'Next change']);
    expect(steps.every((b) => !b.disabled), 'the fixture has changes to step to').toBe(true);
  });

  it('disables them for a file with nothing changed in it', () => {
    const diff = new DiffState(new ViewsState());
    diff.setMode('inline');
    diff.path = 'unchanged.txt';
    diff.file = {
      ...fileDiff(),
      hunks: [{ header: '@@', oldStart: 1, oldLines: 1, newStart: 1, newLines: 1, lines: [line('context', 'same', 1, 1)] }],
    };
    const { container } = render(DiffView, { props: { diff, onClose: () => {}, onPart: () => {} } });
    const steps = [...container.querySelectorAll('.steps button')] as HTMLButtonElement[];
    expect(steps.every((b) => b.disabled)).toBe(true);
  });
});

describe('the words that changed inside a line', () => {
  /** A replaced line: one word differs, and the rest of it is the same on both sides. */
  function replaced(): FileDiff {
    return {
      ...fileDiff(),
      hunks: [
        {
          header: '@@ -1,3 +1,3 @@',
          oldStart: 1,
          oldLines: 3,
          newStart: 1,
          newLines: 3,
          lines: [
            line('context', 'fn main() {', 1, 1),
            line('remove', '    let total = count + 1;', 2, null),
            line('add', '    let total = amount + 1;', null, 2),
            line('context', '}', 3, 3),
          ],
        },
      ],
    };
  }

  function view(mode: 'inline' | 'split') {
    const diff = new DiffState(new ViewsState());
    diff.setMode(mode);
    diff.path = 'kernel/sched/core.c';
    diff.file = replaced();
    return render(DiffView, { props: { diff, onClose: () => {}, onPart: () => {} } });
  }

  it('marks it in the unified table, and leaves the rest of the line alone', () => {
    const { container } = view('inline');
    const marks = [...container.querySelectorAll('tr.remove mark, tr.add mark')];
    expect(marks.map((m) => m.textContent)).toEqual(['count', 'amount']);

    // The whole line is still there: the marks are inside it, not instead of it.
    const removed = container.querySelector('tr.remove td.text') as HTMLElement;
    expect(removed.textContent).toContain('    let total = count + 1;');
  });

  it('marks it side by side too', () => {
    const { container } = view('split');
    const marks = [...container.querySelectorAll('.cell mark')];
    expect(marks.map((m) => m.textContent)).toEqual(['count', 'amount']);
  });

  it('takes the change map away in blame, where it would point at the wrong rows', () => {
    // The strip's marks, its "you are here" band and its jump all measure against the diff's
    // rows, and blame puts the whole file in the same scroller instead. On a file long enough
    // for the diff to be windowed those are different row sets, so the strip says the reader is
    // somewhere they are not and clicking it goes to the wrong line. History keeps it: the
    // diff is what it shows beside the commit list.
    expect(mounted('split').container.querySelector('.overview')).not.toBeNull();

    const diff = new DiffState(new ViewsState());
    diff.path = 'kernel/sched/core.c';
    diff.file = fileDiff();
    diff.setMode('split');
    diff.setView('blame');
    const { container } = render(DiffView, { props: { diff, onClose: () => {}, onPart: () => {} } });
    expect(container.querySelector('.overview')).toBeNull();
  });

  it('takes the mark colour from the line it is on, which a scoped rule could not', () => {
    // The component that draws the mark is its own, so a rule written against `tr.add mark`
    // in this panel would never match it. The tint is handed down as a property instead.
    const { container } = view('inline');
    expect(container.querySelector('tr.add mark')).not.toBeNull();

    const rules = [...document.styleSheets]
      .flatMap((sheet) => [...(sheet.cssRules ?? [])])
      .map((r) => r.cssText);
    expect(rules.some((text) => /mark[^{]*\{[^}]*var\(--word-mark/u.test(text))).toBe(true);
    expect(rules.some((text) => /--word-mark:\s*var\(--add-word\)/u.test(text))).toBe(true);
    expect(rules.some((text) => /--word-mark:\s*var\(--remove-word\)/u.test(text))).toBe(true);
  });

  it('marks nothing on a line that was rewritten rather than edited', () => {
    const diff = new DiffState(new ViewsState());
    diff.setMode('inline');
    diff.path = 'a.rs';
    diff.file = {
      ...fileDiff(),
      hunks: [
        {
          header: '@@',
          oldStart: 1,
          oldLines: 1,
          newStart: 1,
          newLines: 1,
          lines: [
            line('remove', 'let total = count + 1;', 1, null),
            line('add', 'emit(&mut out, "done")?;', null, 1),
          ],
        },
      ],
    };
    const { container } = render(DiffView, { props: { diff, onClose: () => {}, onPart: () => {} } });
    expect(container.querySelectorAll('mark')).toHaveLength(0);
  });

  it('offers a way past the size guard, and asks again without it', async () => {
    // The comment on the guard in core promises "the UI offers an explicit load", and for a
    // while it did not: the panel said the contents were not read and stopped there.
    const diff = new DiffState(new ViewsState());
    diff.path = 'huge.txt';
    diff.file = { ...fileDiff(), hunks: [], tooLarge: true };
    const { container, getByText } = render(DiffView, {
      props: { diff, onClose: () => {}, onPart: () => {} },
    });
    expect(container.textContent).toContain('past the size guard');

    const asked = vi.spyOn(diff, 'readAnyway').mockResolvedValue(undefined);
    await fireEvent.click(getByText('Read it anyway'));
    expect(asked).toHaveBeenCalledOnce();
  });
  it('says which side has no newline at the end of the file', async () => {
    // git marks it and the panel dropped the flag, so a change that only added a trailing
    // newline drew "gamma" removed and "gamma" added with nothing saying what differs.
    const diff = new DiffState(new ViewsState());
    diff.setMode('inline');
    diff.path = 'nonewline.txt';
    diff.file = {
      ...fileDiff(),
      hunks: [
        {
          header: '@@ -1,3 +1,3 @@',
          oldStart: 1,
          oldLines: 3,
          newStart: 1,
          newLines: 3,
          lines: [
            line('context', 'alpha', 1, 1),
            line('context', 'beta', 2, 2),
            { ...line('remove', 'gamma', 3, null), noNewline: true },
            line('add', 'gamma', null, 3),
          ],
        },
      ],
    };
    const { container } = render(DiffView, { props: { diff, onClose: () => {}, onPart: () => {} } });

    const marked = [...container.querySelectorAll('tbody tr')].filter((r) =>
      r.querySelector('.nonl'),
    );
    expect(marked, 'only the side that lacks it').toHaveLength(1);
    expect(marked[0]?.classList.contains('remove')).toBe(true);
    expect(marked[0]?.querySelector('.nonl')?.getAttribute('title')).toContain('No newline');
  });
  it('says what a mode-only change did, since it has no lines to show', async () => {
    // "No line changes." was the whole of what a file listed as modified had to say.
    const diff = new DiffState(new ViewsState());
    diff.path = 'f.sh';
    diff.file = {
      ...fileDiff(),
      hunks: [],
      added: 0,
      removed: 0,
      mode: { old: '100644', new: '100755' },
    };
    const { container } = render(DiffView, { props: { diff, onClose: () => {}, onPart: () => {} } });
    const said = container.textContent ?? '';
    expect(said).toContain('No line changes.');
    expect(said).toContain('100644');
    expect(said).toContain('100755');
  });
  it('says so when the whitespace being ignored is all that changed', async () => {
    // With ¶ on, a commit that only re-indented a file answered "No line changes." about a
    // file it had changed, and nothing on the page pointed at ¶ as the reason.
    const views = new ViewsState();
    views.set('ignoreWhitespace', true);
    const diff = new DiffState(views);
    diff.path = 'src/main.rs';
    diff.file = { ...fileDiff(), hunks: [], added: 0, removed: 0 };
    const { container } = render(DiffView, { props: { diff, onClose: () => {}, onPart: () => {} } });
    const said = container.textContent ?? '';
    expect(said).not.toContain('No line changes');
    expect(said).toContain('Only whitespace changed');
  });
  it('calls an empty file that was deleted deleted, whether or not ¶ is on', async () => {
    // A `.gitkeep` going has no lines either; with ¶ on it read "Only whitespace changed".
    for (const ignoring of [false, true]) {
      const views = new ViewsState();
      views.set('ignoreWhitespace', ignoring);
      const diff = new DiffState(views);
      diff.path = 'logs/.gitkeep';
      diff.file = { ...fileDiff(), change: 'deleted', hunks: [], added: 0, removed: 0 };
      const { container, unmount } = render(DiffView, {
        props: { diff, onClose: () => {}, onPart: () => {} },
      });
      expect(container.textContent).toContain('An empty file, deleted.');
      unmount();
    }
  });
  it('tells an empty new file apart from a file nothing happened to', async () => {
    const diff = new DiffState(new ViewsState());
    diff.path = 'empty.txt';
    diff.file = { ...fileDiff(), change: 'added', hunks: [], added: 0, removed: 0 };
    const { container } = render(DiffView, { props: { diff, onClose: () => {}, onPart: () => {} } });
    expect(container.textContent).toContain('A new file with nothing in it.');
  });
  it('shows that a line too long for the column was cut', () => {
    // The rows are a fixed height so the sheet can hold a file of any length, which rules out
    // wrapping, and the columns are capped so one long line cannot push the other pane off the
    // window. Without the ellipsis a five-thousand-character line looked like a short one.
    view('split');
    const rules = [...document.styleSheets]
      .flatMap((sheet) => [...(sheet.cssRules ?? [])])
      .map((r) => r.cssText);
    const cell = rules.find((text) => text.includes('white-space: pre') && text.includes('.cell'));
    expect(cell, 'the side-by-side cell').toBeDefined();
    expect(cell).toMatch(/text-overflow:\s*ellipsis/u);
  });
});

// @vitest-environment happy-dom
import { render } from '@testing-library/svelte';
import { fireEvent } from '@testing-library/dom';
import { describe, expect, it, vi } from 'vitest';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
const invoke = vi.hoisted(() => vi.fn());
vi.mock('../../src/ipc/invoke', () => ({ invoke, isPreview: () => false }));
// The window subscribes to terminal output and to repository changes. Neither channel
// exists without the Tauri shell, and the real `listen` throws rather than returning.
vi.mock('@tauri-apps/api/event', () => ({ listen: async () => () => undefined }));
vi.mock('@tauri-apps/plugin-dialog', () => ({ open: vi.fn() }));
vi.mock('@tauri-apps/plugin-opener', () => ({ openUrl: vi.fn() }));

import RebasePicker from '../../src/app/RebasePicker.svelte';
import { RebaseState } from '../../src/state/rebase.svelte';
import type { TodoItem } from '../../src/ipc/types';

function item(oid: string, summary: string): TodoItem {
  return { step: 'pick', oid: oid.padEnd(40, '0'), summary, message: null };
}

function picker(items: TodoItem[]) {
  const rebase = new RebaseState();
  rebase.onto = 'main';
  rebase.items = items;
  return {
    rebase,
    ...render(RebasePicker, { props: { rebase, onDone: () => {}, onStopped: () => {}, onRefused: () => {} } }),
  };
}

const three = () => [item('aaa', 'commit a'), item('bbb', 'commit b'), item('ccc', 'commit c')];

describe('the interactive rebase picker', () => {
  it('closes on Escape, with nothing started', async () => {
    const { rebase } = picker(three());
    const close = vi.spyOn(rebase, 'close');
    const start = vi.spyOn(rebase, 'start');

    await fireEvent.keyDown(document.activeElement ?? document.body, { key: 'Escape' });

    expect(close).toHaveBeenCalledOnce();
    expect(start).not.toHaveBeenCalled();
  });

  it('lists the range oldest first, one row per commit', () => {
    const { container } = picker(three());
    const rows = [...container.querySelectorAll('li')];
    expect(rows).toHaveLength(3);
    expect(rows[0]?.textContent).toContain('commit a');
    expect(rows[2]?.textContent).toContain('commit c');
  });

  it('counts what will survive as commits are dropped', () => {
    const { rebase, container } = picker(three());
    expect(container.textContent).toContain('3 of 3 commits kept');
    rebase.setStep(1, 'drop');
    expect(rebase.remaining).toBe(2);
  });

  it('leaves a dropped commit in place rather than removing the row', () => {
    // Its position still matters: it says where the ones around it sit.
    const { rebase, container } = picker(three());
    rebase.setStep(1, 'drop');
    expect(container.querySelectorAll('li')).toHaveLength(3);
  });

  it('refuses a list whose first commit has nothing to fold into', async () => {
    const { rebase, container } = picker(three());
    rebase.setStep(0, 'squash');
    expect(rebase.invalid).toBe(true);
    await Promise.resolve();
    const start = [...container.querySelectorAll('footer button')].find(
      (b) => b.textContent?.includes('Start'),
    ) as HTMLButtonElement;
    expect(start.disabled).toBe(true);
    expect(container.querySelector('.warn')?.textContent).toContain('nothing above it');
  });

  it('refuses a squash that is first because everything above it was dropped', async () => {
    // git looks at the list it is given, not at the one that was typed: with the row above it
    // dropped, the squash is the first commit and there is nothing to fold into. Only the top
    // row was ever checked, so this started and stopped halfway, detached, with a todo file to
    // repair by hand.
    const { rebase, container } = picker(three());
    rebase.setStep(0, 'drop');
    rebase.setStep(1, 'squash');
    expect(rebase.invalid).toBe(true);
    await Promise.resolve();
    const start = [...container.querySelectorAll('footer button')].find((b) =>
      b.textContent?.includes('Start'),
    ) as HTMLButtonElement;
    expect(start.disabled).toBe(true);
  });

  it('says which of the two reasons it is', async () => {
    const { rebase, container } = picker(three());
    rebase.setStep(1, 'reword');
    rebase.setMessage(1, '  ');
    await Promise.resolve();
    // One sentence stood for both, so an empty message was explained as a squash with nothing
    // above it.
    expect(container.querySelector('.warn')?.textContent).toContain('needs a message');
  });

  it('offers a message field for a reword, seeded with the message it has', async () => {
    const { rebase, container } = picker(three());
    rebase.setStep(1, 'reword');
    await Promise.resolve();
    const field = container.querySelector('input.message') as HTMLInputElement;
    expect(field).not.toBeNull();
    // Usually an edit of the message rather than a replacement, so it starts from it.
    expect(field.value).toBe('commit b');
  });

  it('will not start a reword with nothing to say', async () => {
    const { rebase, container } = picker(three());
    rebase.setStep(1, 'reword');
    rebase.setMessage(1, '   ');
    expect(rebase.invalid).toBe(true);
    await Promise.resolve();
    const start = [...container.querySelectorAll('footer button')].find((b) =>
      b.textContent?.includes('Start'),
    ) as HTMLButtonElement;
    expect(start.disabled).toBe(true);
  });

  it('forgets the message when the step stops being a reword', () => {
    const rebase = new RebaseState();
    rebase.items = three();
    rebase.setStep(0, 'reword');
    rebase.setMessage(0, 'a new message');
    rebase.setStep(0, 'pick');
    // A message left on a picked commit would be sent and quietly ignored.
    expect(rebase.items[0]?.message).toBeNull();
  });
});

describe('reordering', () => {
  it('moves one commit and keeps the rest in order', () => {
    const rebase = new RebaseState();
    rebase.items = three();
    rebase.move(2, 0);
    expect(rebase.items.map((i) => i.summary)).toEqual(['commit c', 'commit a', 'commit b']);
  });

  it('ignores a move that goes nowhere or off the end', () => {
    const rebase = new RebaseState();
    rebase.items = three();
    for (const [from, to] of [[1, 1], [-1, 0], [0, 9], [9, 0]] as const) {
      rebase.move(from, to);
      expect(rebase.items.map((i) => i.summary)).toEqual(['commit a', 'commit b', 'commit c']);
    }
  });

  it('reorders by dragging one row onto another', async () => {
    const { rebase, container } = picker(three());
    const rows = [...container.querySelectorAll('li')];
    await fireEvent.dragStart(rows[2] as HTMLElement);
    await fireEvent.drop(rows[0] as HTMLElement);
    expect(rebase.items.map((i) => i.summary)).toEqual(['commit c', 'commit a', 'commit b']);
  });
});

describe('what the picker calls the target', () => {
  it('hands a stop to the window rather than calling the rebase done', async () => {
    // A stop at an `edit` was dropped on the floor: nothing reloaded, and the merge tool said
    // "Every file is resolved" over a rebase that had never had a conflict in it.
    const said = 'Stopped at bbb0000...  commit b\nYou can amend the commit now, with\n';
    invoke.mockResolvedValueOnce({ what: 'rebase', conflicted: false, stopped: true, message: said });
    const rebase = new RebaseState();
    rebase.onto = 'main';
    rebase.items = three();
    const done = vi.fn();
    const stopped = vi.fn();
    const { container } = render(RebasePicker, {
      props: { rebase, onDone: done, onStopped: stopped, onRefused: () => {} },
    });
    const start = [...container.querySelectorAll('footer button')].find(
      (b) => b.textContent?.trim() === 'Start rebase',
    ) as HTMLButtonElement;
    await fireEvent.click(start);
    // With the repository it ran in, none here, the list having been set rather than read.
    await vi.waitFor(() => expect(stopped).toHaveBeenCalledWith(said, false, ''));
    expect(done).not.toHaveBeenCalled();
  });

  it('calls a rebase that ran to the end done', async () => {
    invoke.mockResolvedValueOnce({ what: 'rebase', conflicted: false, stopped: false, message: '' });
    const rebase = new RebaseState();
    rebase.onto = 'main';
    rebase.items = three();
    const done = vi.fn();
    const stopped = vi.fn();
    const { container } = render(RebasePicker, {
      props: { rebase, onDone: done, onStopped: stopped, onRefused: () => {} },
    });
    const start = [...container.querySelectorAll('footer button')].find(
      (b) => b.textContent?.trim() === 'Start rebase',
    ) as HTMLButtonElement;
    await fireEvent.click(start);
    await vi.waitFor(() => expect(done).toHaveBeenCalled());
    expect(stopped).not.toHaveBeenCalled();
  });

  it('cuts an object id down, and leaves a name alone', () => {
    const long = 'd38081e90dcfd1183977998a03aed3fe8e324949';
    const { container } = picker([item('aaa', 'one')]);
    expect(container.querySelector('header')?.textContent).toContain('main');

    const second = new RebaseState();
    second.onto = `${long}~1`;
    second.items = [item('aaa', 'one')];
    const { container: box } = render(RebasePicker, {
      props: { rebase: second, onDone: () => {}, onStopped: () => {}, onRefused: () => {} },
    });
    const said = box.querySelector('header')?.textContent ?? '';
    expect(said).toContain('d38081e9~1');
    expect(said).not.toContain(long);
  });

  it('folds fixups in by default, says so, and lays them out again when asked', async () => {
    const asked: boolean[] = [];
    invoke.mockImplementation(async (cmd: string, args: { autosquash: boolean }) => {
      if (cmd !== 'rebase_todo') return null;
      asked.push(args.autosquash);
      const a = item('aaa', 'commit a');
      const fix = item('fff', 'fixup! commit a');
      const b = item('bbb', 'commit b');
      return {
        items: args.autosquash ? [a, { ...fix, step: 'fixup' }, b] : [a, b, fix],
      };
    });
    const rebase = new RebaseState();
    const view = render(RebasePicker, { props: { rebase, onDone: () => {}, onStopped: () => {}, onRefused: () => {} } });
    await rebase.load('/repo', 'main~3');

    expect(asked).toEqual([true]);
    expect(rebase.foldable).toBe(true);
    expect(rebase.items[1]?.step).toBe('fixup');
    const box = await vi.waitFor(() => {
      const found = view.container.querySelector('.fold input') as HTMLInputElement | null;
      if (!found) throw new Error('no fold switch yet');
      return found;
    });
    expect(box.checked).toBe(true);

    await fireEvent.click(box);
    await vi.waitFor(() => expect(asked).toEqual([true, false]));
    expect(rebase.items.map((i) => i.step)).toEqual(['pick', 'pick', 'pick']);

    // A new picker starts folded again.
    rebase.close();
    expect(rebase.folded).toBe(true);
  });

  it('offers no fold switch for a range without fixups', () => {
    const { container } = picker(three());
    expect(container.querySelector('.fold')).toBeNull();
  });
});

describe('reading the range', () => {
  /** An answer to `rebase_todo` that arrives when it is told to. */
  function slow() {
    const waiting: { onto: string; release: (items: TodoItem[]) => void }[] = [];
    invoke.mockImplementation(
      (_cmd: string, args: { onto: string }) =>
        new Promise((resolve) => {
          waiting.push({ onto: args.onto, release: (items) => resolve({ items }) });
        }),
    );
    return waiting;
  }

  it('keeps the list of the range asked for last, whichever answer arrives last', async () => {
    const waiting = slow();
    const rebase = new RebaseState();
    const first = rebase.load('/repo', 'old~1');
    rebase.close();
    const second = rebase.load('/repo', 'new~1');

    waiting[1]?.release([item('nnn', 'new commit')]);
    await second;
    waiting[0]?.release([item('ooo', 'old commit'), item('ppp', 'older still')]);
    await first;

    // Started, this would have rebased onto new~1 with the commits of another range.
    expect(rebase.onto).toBe('new~1');
    expect(rebase.items.map((i) => i.summary)).toEqual(['new commit']);
    expect(rebase.loading).toBe(false);
  });

  it('fills nothing in once the picker is closed', async () => {
    const waiting = slow();
    const rebase = new RebaseState();
    const read = rebase.load('/repo', 'old~1');
    rebase.close();

    waiting[0]?.release([item('ooo', 'old commit')]);
    await read;

    expect(rebase.onto).toBeNull();
    expect(rebase.items).toEqual([]);
  });
});

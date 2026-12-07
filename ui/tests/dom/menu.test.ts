// @vitest-environment happy-dom
import { cleanup, render, waitFor } from '@testing-library/svelte';
import { fireEvent } from '@testing-library/dom';
import { afterEach, describe, expect, it, vi } from 'vitest';

import Menu, { type MenuItem } from '../../src/app/Menu.svelte';
import { flushSync } from 'svelte';
import { closesOnEscape, modal } from '../../src/app/modal';

// A menu left open by one test heard the next one's keys.
afterEach(cleanup);

/**
 * A sheet open beneath, as Preferences is: on the stack, and closing on Escape.
 *
 * A key the user presses runs Svelte's update between one listener and the next, which a
 * dispatched one does not: so a popup closed by an earlier listener had left the stack by the
 * time the sheet's heard the key. The flush just before the sheet's listener does the same.
 */
function sheetBeneath() {
  const sheet = document.createElement('div');
  document.body.append(sheet);
  const close = vi.fn();
  const flush = () => flushSync();
  window.addEventListener('keydown', flush);
  const detach = [modal(sheet), closesOnEscape(close)(sheet)];
  return {
    close,
    done: () => {
      for (const d of detach.reverse()) d();
      window.removeEventListener('keydown', flush);
      sheet.remove();
    },
  };
}


function items(run = vi.fn()): MenuItem[] {
  return [
    { kind: 'item', label: 'Checkout this commit', hint: 'a1b2c3d4', run },
    { kind: 'separator' },
    {
      kind: 'submenu',
      label: 'Reset main to this commit',
      items: [
        { kind: 'item', label: 'Soft', run: vi.fn() },
        { kind: 'item', label: 'Hard', danger: true, run: vi.fn() },
      ],
    },
    { kind: 'item', label: 'Drop commit', danger: true, run: vi.fn() },
    { kind: 'item', label: 'Nothing to do here', disabled: true, run: vi.fn() },
  ];
}

/** The row for a label. Both the button and its span carry the text, so the span is named. */
function row(view: { container: HTMLElement }, label: string): HTMLElement {
  const found = [...view.container.querySelectorAll('.label')].find(
    (e) => e.textContent?.trim() === label,
  );
  if (!found) throw new Error(`no menu row labelled ${label}`);
  return found as HTMLElement;
}

describe('the context menu', () => {
  it('gives focus back to what had it when it closes', async () => {
    const opener = document.createElement('button');
    document.body.append(opener);
    opener.focus();
    const view = render(Menu, { x: 10, y: 10, items: items(), onClose: vi.fn() });
    await waitFor(() => expect(document.activeElement).not.toBe(opener));
    view.unmount();
    expect(document.activeElement).toBe(opener);
    opener.remove();
  });

  it('can be worked from the keyboard alone', async () => {
    const run = vi.fn();
    const view = render(Menu, { x: 10, y: 10, items: items(run), onClose: vi.fn() });
    const button = (label: string) => row(view, label).closest('button') as HTMLElement;
    await waitFor(() => expect(document.activeElement).toBe(button('Checkout this commit')));

    await fireEvent.keyDown(window, { key: 'ArrowDown' });
    expect(document.activeElement).toBe(button('Reset main to this commit'));
    await fireEvent.keyDown(window, { key: 'ArrowRight' });
    await waitFor(() => expect(document.activeElement).toBe(button('Soft')));
    await fireEvent.keyDown(window, { key: 'ArrowLeft' });
    expect(document.activeElement).toBe(button('Reset main to this commit'));

    // The disabled row is passed over, and the ends wrap round.
    await fireEvent.keyDown(window, { key: 'ArrowDown' });
    await fireEvent.keyDown(window, { key: 'ArrowDown' });
    expect(document.activeElement).toBe(button('Checkout this commit'));
    await fireEvent.keyDown(window, { key: 'ArrowUp' });
    expect(document.activeElement).toBe(button('Drop commit'));
  });

  // WebKitGTK lets a scripted focus() show :focus-visible only when the element it came from
  // showed it, so a row stepped to with the arrows had focus and no mark: a keyboard user could
  // not see which item Enter would run.
  it('marks the row the keyboard is on without leaning on focus-visible', async () => {
    const view = render(Menu, { x: 10, y: 10, items: items(), onClose: vi.fn() });
    const panel = view.container.querySelector('.menu') as HTMLElement;
    expect(panel.classList.contains('keyboard'), 'opened with the pointer').toBe(false);

    await fireEvent.keyDown(window, { key: 'ArrowDown' });
    expect(panel.classList.contains('keyboard')).toBe(true);

    await fireEvent.pointerMove(panel);
    expect(panel.classList.contains('keyboard'), 'the pointer has it again').toBe(false);

    const rules = [...document.styleSheets]
      .flatMap((sheet) => [...(sheet.cssRules ?? [])])
      .map((r) => r.cssText);
    expect(
      rules.find((t) => /\.menu\.keyboard[^{]*\.row[^{]*:focus[^-][^{]*\{[^}]*background/u.test(t)),
    ).toBeDefined();
    view.unmount();
  });

  it('starts marked when the keyboard opened it', async () => {
    const view = render(Menu, { x: 10, y: 10, items: items(), keyed: true, onClose: vi.fn() });
    expect(view.container.querySelector('.menu')?.classList.contains('keyboard')).toBe(true);
    view.unmount();
  });

  it('keeps the whole of a row on the row, since its width is capped', async () => {
    // "Push feature/good-name to origin" beside "the upstream stays where it is" came out as
    // "Push feature/good-name to ori… the upstream stays wher…", and a menu row carried no
    // title, so both halves were simply gone.
    //
    // Only when the text is cut, though: on every row it was a box repeating the item's own
    // words over the row beneath it. The widths are what a browser reports for cut text, set by
    // hand because this DOM does no layout.
    const view = render(Menu, { x: 10, y: 10, items: items(), onClose: vi.fn() });
    const first = row(view, 'Checkout this commit').closest('button') as HTMLElement;
    const label = first.querySelector('.label') as HTMLElement;
    Object.defineProperty(label, 'scrollWidth', { value: 300 });
    Object.defineProperty(label, 'clientWidth', { value: 120 });
    await fireEvent.pointerEnter(first);
    expect(first.getAttribute('title')).toBe('Checkout this commit\na1b2c3d4');

    const plain = row(view, 'Drop commit').closest('button') as HTMLElement;
    await fireEvent.pointerEnter(plain);
    expect(plain.getAttribute('title')).toBeNull();
  });

  it('runs the item that was chosen and closes first', async () => {
    const run = vi.fn();
    const onClose = vi.fn();
    const view = render(Menu, { x: 10, y: 10, items: items(run), onClose });

    await fireEvent.click(row(view, 'Checkout this commit'));
    expect(run).toHaveBeenCalledOnce();
    // Closing before running matters: an item that opens a dialog would otherwise leave the
    // menu sitting under it.
    expect(onClose).toHaveBeenCalledOnce();
  });

  it('does nothing at all for a disabled item', async () => {
    const onClose = vi.fn();
    const list = items();
    const view = render(Menu, { x: 0, y: 0, items: list, onClose });

    await fireEvent.click(row(view, 'Nothing to do here'));
    expect(onClose).not.toHaveBeenCalled();
  });

  it('opens a submenu on hover and keeps only one open', async () => {
    const view = render(Menu, { x: 0, y: 0, items: items(), onClose: vi.fn() });
    expect(view.container.querySelector('.sub')).toBeNull();

    const wrap = row(view, 'Reset main to this commit').closest('.wrap');
    expect(wrap).not.toBeNull();
    if (wrap) await fireEvent.mouseEnter(wrap);
    expect(row(view, 'Soft')).toBeTruthy();
    expect(row(view, 'Hard')).toBeTruthy();

    if (wrap) await fireEvent.mouseLeave(wrap);
    expect(view.container.querySelector('.sub')).toBeNull();
  });

  it('closes on Escape, which is the only way out for a keyboard', async () => {
    const onClose = vi.fn();
    render(Menu, { x: 0, y: 0, items: items(), onClose });

    await fireEvent.keyDown(window, { key: 'Escape' });
    expect(onClose).toHaveBeenCalledOnce();
  });

  it('takes Escape from a sheet it was opened over', async () => {
    // Menus are not on the stack, and the sheet's listener came first: Escape in a menu over
    // Preferences closed both, with whatever was being edited there.
    const beneath = sheetBeneath();
    try {
      const onClose = vi.fn();
      render(Menu, { x: 0, y: 0, items: items(), onClose });
      await fireEvent.keyDown(document.activeElement ?? document.body, { key: 'Escape' });

      expect(onClose).toHaveBeenCalledOnce();
      expect(beneath.close).not.toHaveBeenCalled();
    } finally {
      beneath.done();
    }
  });

  it('closes when the page behind it is clicked', async () => {
    const onClose = vi.fn();
    const view = render(Menu, { x: 0, y: 0, items: items(), onClose });

    const scrim = view.container.querySelector('.scrim');
    expect(scrim).not.toBeNull();
    if (scrim) await fireEvent.click(scrim);
    expect(onClose).toHaveBeenCalledOnce();
  });

  it('marks the destructive choices so they do not read like the rest', () => {
    const view = render(Menu, { x: 0, y: 0, items: items(), onClose: vi.fn() });
    const drop = row(view, 'Drop commit').closest('button');
    expect(drop?.className).toContain('danger');
  });
});

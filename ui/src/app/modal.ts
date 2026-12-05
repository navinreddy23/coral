/**
 * A dialog that holds the keys while it is open: it takes the focus when it opens and keeps
 * Tab and Shift+Tab going round its own controls, as a desktop's modal dialog does.
 *
 * Without it the focus stayed on whatever had opened the dialog. Tab walked the toolbar behind
 * the scrim, and a question with no default answer — on purpose, for one that destroys
 * something — left Enter to press the button behind it.
 *
 * The focus goes to the control marked `data-autofocus`, or the dialog itself where it is the
 * one marked, else the first control; a dialog that has
 * already put it somewhere of its own, a field to type in, is left alone. Only the dialog
 * opened last holds the keys, and a menu opened over it keeps its own.
 */

import { keyEventOf } from '../state/shortcuts';

const FOCUSABLE =
  'button:not(:disabled), [href], input:not(:disabled), select:not(:disabled), ' +
  'textarea:not(:disabled), [tabindex]:not([tabindex="-1"])';

/** The dialogs open, the one holding the keys last. */
const open: HTMLElement[] = [];

function controls(dialog: HTMLElement): HTMLElement[] {
  return [...dialog.querySelectorAll<HTMLElement>(FOCUSABLE)].filter(
    (element) => element.closest('[hidden]') === null,
  );
}

function onKey(event: KeyboardEvent) {
  // Read as the shortcuts read it: WebKitGTK reports Shift+Tab with no Tab key, and the trap
  // let it out of every dialog on Linux.
  const { key, ctrl, alt, meta } = keyEventOf(event);
  if (key !== 'Tab' || ctrl || alt || meta) return;
  const dialog = open.at(-1);
  if (dialog === undefined) return;
  const target = event.target instanceof Element ? event.target : null;
  if (target?.closest('[role="menu"]')) return;
  const all = controls(dialog);
  const first = all[0];
  const last = all[all.length - 1];
  if (first === undefined || last === undefined) {
    event.preventDefault();
    return;
  }
  const inside = target !== null && dialog.contains(target);
  if (!inside) {
    event.preventDefault();
    first.focus();
  } else if (target === dialog) {
    // A dialog that starts on itself, a question that arrived while keys were being pressed,
    // is ahead of its first control: Shift+Tab from there left it for what was behind the
    // scrim, and a Space after the pause pressed that.
    event.preventDefault();
    (event.shiftKey ? last : first).focus();
  } else if (event.shiftKey && target === first) {
    event.preventDefault();
    last.focus();
  } else if (!event.shiftKey && target === last) {
    event.preventDefault();
    first.focus();
  }
}

/**
 * The dialog holding the keys, or undefined when none is open.
 *
 * Asked of the stack rather than of where a key was pressed: a control removed under the
 * focus, a button that becomes its confirmation, drops the focus to the page.
 */
export function topModal(): HTMLElement | undefined {
  return open.at(-1);
}

/** The dialogs open now, for [`openedSince`] to compare against once a wait is over. */
export function openDialogs(): readonly HTMLElement[] {
  return [...open];
}

/**
 * Whether a dialog opened since `before` was taken is still open: something waited for, which
 * opens a dialog of its own when it is done, opened beneath it and took its keys.
 */
export function openedSince(before: readonly HTMLElement[]): boolean {
  return open.some((dialog) => !before.includes(dialog));
}

/** An attachment: `<div role="dialog" {@attach modal}>`. */
export function modal(dialog: HTMLElement): () => void {
  if (open.length === 0) document.addEventListener('keydown', onKey, true);
  open.push(dialog);
  if (!dialog.contains(document.activeElement)) {
    // One with nothing to press, a sheet to read, takes the focus itself.
    if (!dialog.hasAttribute('tabindex')) dialog.tabIndex = -1;
    const marked = dialog.hasAttribute('data-autofocus') ? dialog : dialog.querySelector<HTMLElement>('[data-autofocus]');
    (marked ?? controls(dialog)[0] ?? dialog).focus();
  }
  return () => {
    open.splice(open.indexOf(dialog), 1);
    if (open.length === 0) document.removeEventListener('keydown', onKey, true);
  };
}

/**
 * An attachment that closes the dialog on Escape, while it is the dialog holding the keys.
 *
 * Each dialog listened on the window for itself, so Escape in the palette or in a question
 * open over Preferences closed Preferences beneath it too.
 */
export function closesOnEscape(onClose: () => void): (dialog: HTMLElement) => () => void {
  return (dialog) => {
    const key = (event: KeyboardEvent) => {
      if (event.key !== 'Escape' || event.defaultPrevented || topModal() !== dialog) return;
      onClose();
      event.preventDefault();
    };
    window.addEventListener('keydown', key);
    return () => window.removeEventListener('keydown', key);
  };
}

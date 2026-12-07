/**
 * Hands the focus back, when something opened over the window closes, to whatever had it when
 * it opened, as a desktop does with a menu or a dialog.
 *
 * Called while the overlay is being created, before it moves the focus into itself. Left to
 * the web view, the focus fell on the page when the overlay went: the file the keys had been
 * walking lost them, and the next arrow moved the graph hidden under it.
 */
export function handBackFocus(): void {
  const overlay: Overlay = { before: document.activeElement, passed: null };
  overlays.push(overlay);
  $effect(() => () => {
    const at = overlays.indexOf(overlay);
    overlays.splice(at, 1);
    const target = [overlay.before, overlay.passed].find(usable) ?? null;
    // One opened after it is still up, a question that replaced it or one that put its menu
    // away, and holds the keys: taken from it now, they went behind that one's scrim. That one
    // was opened from in here, which is going, and the place this was opened from is where its
    // keys belong when it closes. A question asked over another, built before the first was
    // taken down, handed them to the page, and the keys meant for the shell undid the last
    // operation.
    const newer = overlays[at];
    if (newer !== undefined) {
      if (!usable(newer.passed)) newer.passed = target;
      return;
    }
    if (target !== null) target.focus({ preventScroll: true });
    else if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
  });
}

interface Overlay {
  /** What had the focus as it opened. */
  before: Element | null;
  /** Where an overlay that closed beneath it would have handed the focus. */
  passed: HTMLElement | null;
}

/** Every overlay up, in the order they opened. */
const overlays: Overlay[] = [];

function usable(element: Element | null): element is HTMLElement {
  return element instanceof HTMLElement && element !== document.body && element.isConnected;
}

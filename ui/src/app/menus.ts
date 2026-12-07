/**
 * The menus open now, each by how it closes, and the popups that hang like one: the tab
 * search and the icon picker.
 *
 * A menu belongs to whatever opened it, the tab bar or a diff as well as the window, and a
 * question asked while one is up puts it away: left open, the tab bar's was drawn over the
 * question with the focus moved off its row, and an Enter meant for the row answered it.
 */
const open = new Set<() => void>();

/** Counts a menu as open until the function returned is called. */
export function menuOpen(close: () => void): () => void {
  open.add(close);
  return () => {
    open.delete(close);
  };
}

/** Closes every menu open, whoever opened it. */
export function closeMenus(): void {
  for (const close of [...open]) close();
}

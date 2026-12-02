import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

import { describe, expect, it } from 'vitest';

import { componentStyles, tokens } from './stylesheet';

/**
 * The rules the whole interface is drawn by, as assertions rather than as good intentions.
 *
 * Three of these are about consistency and one is about rendering. The rendering one is the
 * important one: WebKit antialiases text on a composited layer with subpixel precision only
 * where it knows what is behind it, so a surface carrying text and no background of its own
 * silently drops to grayscale and reads soft. That is invisible in a screenshot taken in a
 * browser and obvious in the real window, which is exactly the kind of fault a test should
 * be holding rather than a person.
 */
const STYLES = componentStyles();

/** Components that float free of the page, and may therefore cast a shadow. */
const OVERLAYS = new Set([
  'Menu.svelte', 'Ask.svelte', 'FolderPicker.svelte', 'Palette.svelte', 'Toasts.svelte', 'HostAccount.svelte',
  'RebasePicker.svelte', 'Shortcuts.svelte', 'TabBar.svelte', 'DiffView.svelte', 'Cleanup.svelte',
]);

/** Literal colours that are correct and say so where they are written. */
const ALLOWED_LITERALS = new Set([
  // The letters inside a commit node's disc. White in both themes, which is the whole reason
  // the node palette is dark in both.
  '#ffffff',
]);

describe('the component stylesheets', () => {
  it('lets a disabled menu row cut its label before the reason it is disabled', () => {
    // The hint gives way first everywhere else, which is right when it holds a keystroke. On a
    // disabled row it holds the only thing the reader does not already know.
    const css = STYLES.find((s) => s.name === 'Menu.svelte')?.css ?? '';
    expect(css).toMatch(/\.row:disabled[^{]*\.label[^{]*\{[^}]*flex-shrink:\s*8/u);
    // Not merely less than the label's: a reason that loses its last four characters is a
    // reason nobody can read, and these are short by construction.
    expect(css).toMatch(/\.row:disabled[^{]*\.hint[^{]*\{[^}]*flex-shrink:\s*0/u);
  });

  it('clamps a toast to whole lines, so none of them is sliced across the middle', () => {
    // 4.5em against a 1.4 line height is three lines and a fifth of a fourth, which draws the
    // tops of the next line's letters along the bottom edge and looks like a rendering fault.
    // git reports a paragraph on a conflict, so this clamp is reached often.
    const css = STYLES.find((s) => s.name === 'Toasts.svelte')?.css ?? '';
    const rule = /\.detail[^{]*\{([^}]*)\}/u.exec(css);
    expect(rule).not.toBeNull();
    const body = rule?.[1] ?? '';
    expect(body).toMatch(/line-clamp:\s*\d+/u);
    expect(body).not.toMatch(/max-height/u);
  });

  it('paints a commit file\'s name on its row\'s ground, not on the page\'s', () => {
    // The author's `.name` is given the page's ground; the file name shared the class and sat
    // in a white box on a hovered or open row.
    const details = STYLES.find((s) => s.name === 'Details.svelte');
    const path = /<span class="path">([\s\S]*?)<\/span>\s*<LockMark/u.exec(details?.source ?? '')?.[1] ?? '';
    expect(path).not.toBe('');
    expect(path).not.toMatch(/class="name"/u);
  });

  it('makes every dialog hold the keys while it is open', () => {
    // Without it the focus stayed behind the scrim, Tab walked the toolbar under a question,
    // and Enter pressed whatever had opened it.
    const offenders = STYLES.flatMap(({ name, source }) =>
      // The attribute, not the selector App.svelte looks dialogs up with.
      [...source.matchAll(/(?<!\[)role="dialog"[^>]*>/gu)]
        .filter((found) => !found[0].includes('{@attach modal}'))
        .map(() => name),
    );
    expect(offenders).toEqual([]);
  });

  it('draws every close control with Close, so they look and read alike', () => {
    // Twenty-one of them had been drawn by hand at five sizes, three as a typed ×, most in the
    // grey of the buttons beside them. The title bar's is the window's own control, drawn to
    // the desktop's convention; Preferences' carries a word as well.
    const own = new Set(['Close.svelte', 'TitleStrip.svelte', 'Preferences.svelte']);
    const offenders = STYLES.filter(
      ({ name, source }) =>
        !own.has(name) && (/<Icon name="close"/u.test(source) || />\s*×\s*<\/button>/u.test(source)),
    ).map(({ name }) => name);
    expect(offenders).toEqual([]);
  });

  it('write no colour that is not a token', () => {
    const offenders: string[] = [];
    for (const { name, css } of STYLES) {
      for (const found of css.matchAll(/#[0-9a-f]{3,8}\b/gi)) {
        if (!ALLOWED_LITERALS.has(found[0].toLowerCase())) offenders.push(`${name}: ${found[0]}`);
      }
    }
    expect(offenders).toEqual([]);
  });

  it('write no type size that is not on the scale', () => {
    // Eighty-three components wrote `12px`, sixty-one wrote `11px`, and five different sizes
    // were used for what was the same heading in five panels.
    const offenders: string[] = [];
    for (const { name, css } of STYLES) {
      for (const found of css.matchAll(/font-size:\s*(\d+)px/g)) {
        offenders.push(`${name}: ${found[1]}px`);
      }
    }
    expect(offenders).toEqual([]);
  });

  it('paints the file trees in the right panel on the panel\'s own ground', () => {
    // The panel is the page's white. A tree whose rows still painted the frame's grey drew a
    // grey bar across the panel for every folder and file, stopping short of its edge.
    for (const [file, rule] of [
      ['FileTree.svelte', /\n {2}button \{([^}]*)\}/u],
      ['Changes.svelte', /\.dir, \.file \{([^}]*)\}/u],
    ] as const) {
      const css = STYLES.find((s) => s.name === file)?.css ?? '';
      expect(rule.exec(css)?.[1], file).toMatch(/background:\s*var\(--bg-0\)/u);
    }
  });

  it('marks the conflict being resolved where the gutter cannot paint over it', () => {
    // The gutter paints its own ground over the line's left edge, so a bar drawn on the line
    // was never seen, and with the outline gone it was the only mark the current conflict had.
    const css = STYLES.find((s) => s.name === 'CodeSheet.svelte')?.css ?? '';
    expect(css).toMatch(/\.line\.in-conflict\.here \.no \{[^}]*box-shadow:\s*inset -\d+px/u);
    expect(css).not.toMatch(/\.line\.in-conflict(\.here)? \{[^}]*box-shadow/u);
  });

  it('cuts a long proposal title before the checks mark beside it', () => {
    // A title the width of the sidebar pushed the mark past its edge, so the one proposal
    // whose checks had passed showed nothing at all.
    const css = STYLES.find((s) => s.name === 'Sidebar.svelte')?.css ?? '';
    expect(css).toMatch(/\.pr \.title \{[^}]*min-width:\s*0[^}]*text-overflow:\s*ellipsis/u);
    expect(css).toMatch(/\.checks \{[^}]*flex:\s*0 0 auto/u);
    expect(css).toMatch(/\.pr \{[^}]*width:\s*100%/u);
  });

  it('shows a commit-list column handle once the pointer is on it', () => {
    // The spec says the two handles are invisible until the pointer is on them. They were
    // invisible after it too: the list switched the splitter's line off outright, hover and
    // all, so nothing showed that the branch and graph columns could be dragged.
    const app = STYLES.find((s) => s.name === 'App.svelte')?.css ?? '';
    expect(app).not.toMatch(/\.handle :global\(\.splitter\)\s*\{[^}]*background-image:\s*none/u);
    const splitter = STYLES.find((s) => s.name === 'Splitter.svelte')?.css ?? '';
    expect(splitter).toMatch(/\.splitter:hover[^{]*\{[^}]*background-image:\s*linear-gradient/u);
  });

  it('round every corner from the radius scale', () => {
    // Ten different radii were in use before this held: 1, 2, 3, 4, 5, 6, 7 and 10 pixels,
    // and 999 written out where the pill token said the same thing.
    const offenders: string[] = [];
    for (const { name, css } of STYLES) {
      for (const found of css.matchAll(/border(?:-[a-z]+)*-radius:\s*([^;]+);/g)) {
        const parts = (found[1] ?? '').trim().split(/\s+(?![^(]*\))/u);
        const literal = parts.filter((p) => !/^var\(--radius-[0-9a-z]+\)$/u.test(p) && p !== '0' && p !== '50%');
        if (literal.length > 0) offenders.push(`${name}: ${found[1]?.trim()}`);
      }
    }
    expect(offenders).toEqual([]);
  });

  it('set every weight from the four weight tokens', () => {
    const offenders: string[] = [];
    for (const { name, css } of STYLES) {
      for (const found of css.matchAll(/font-weight:\s*([^;]+);/g)) {
        const value = (found[1] ?? '').trim();
        if (!/^var\(--weight-(regular|medium|semibold|bold)\)$/u.test(value) && value !== 'inherit') {
          offenders.push(`${name}: ${value}`);
        }
      }
    }
    expect(offenders).toEqual([]);
  });

  it('cast a shadow only where something floats above the page', () => {
    // A shadow is a large soft fill. On a row it would be repainted on every scroll frame, and
    // this window scrolls a million rows.
    const offenders: string[] = [];
    for (const { name, css } of STYLES) {
      if (OVERLAYS.has(name)) continue;
      for (const found of css.matchAll(/box-shadow:\s*([^;]+);/g)) {
        const value = found[1] ?? '';
        // An inset shadow is a border drawn on one edge, and a shadow with no blur is a ring
        // round a drop target. Neither is an elevation, and neither costs anything to repaint.
        // `none` takes one away, which is the opposite of what this is looking for.
        if (value.trim() === 'none') continue;
        if (/\binset\b/.test(value)) continue;
        if (/^0 0 0 /.test(value.trim())) continue;
        offenders.push(`${name}: ${value.trim()}`);
      }
    }
    expect(offenders).toEqual([]);
  });

  it('time every transition from the two duration tokens', () => {
    /*
     * So that motion has one switch. `base.css` sets both to nothing under
     * `prefers-reduced-motion`, which turns off every animation in the window at once; a
     * component that writes its own `160ms` opts itself out of that silently.
     *
     * The rendering rule that cannot be checked here is the other half of this file's
     * subject: every surface carrying text has to paint an opaque background of its own or
     * WebKit drops it to grayscale antialiasing. It is not lintable from the CSS text —
     * a row is deliberately transparent so the lane canvas shows through it, and its cells
     * are what paint — so the commit list's version of it is asserted against real rules in
     * `tests/dom/shell.test.ts` instead.
     */
    const offenders: string[] = [];
    for (const { name, css } of STYLES) {
      for (const found of css.matchAll(/transition:[^;]*?(\d+m?s)/g)) {
        offenders.push(`${name}: ${found[1]}`);
      }
    }
    expect(offenders).toEqual([]);
  });
});

describe('a glyph in the middle of a sentence', () => {
  /**
   * `Icon.svelte` renders a block, which is right in every row and button that holds one and
   * wrong inside a paragraph: the line breaks at the glyph and again after it, and the mark is
   * left stranded on a line of its own with the rest of the sentence below it.
   */
  it('is put back in the run of words by whatever wraps it', () => {
    const offenders: string[] = [];
    for (const { name, css, source } of STYLES) {
      // A wrapper inside a paragraph, which is the only place this goes wrong.
      if (!/<p[^>]*>[\s\S]*?<span class="glyph">[\s\S]*?<\/p>/u.test(source)) continue;
      const rule = /\.glyph\s*\{([^}]*)\}/u.exec(css)?.[1] ?? '';
      if (!/display:\s*inline/u.test(rule)) offenders.push(name);
    }
    expect(offenders).toEqual([]);
  });
});

describe('a dialog opened from the top of the window', () => {
  /**
   * Each one sits a share of the window's height down, and on a 900-pixel window the rebase
   * list's 8vh put its top edge across the toolbar's captions: the glyphs showed over it and
   * the words under them were cut away. A short window does the same to the rest.
   */
  it('opens no higher than the foot of the toolbar', () => {
    const scrims = componentStyles()
      .map((c) => ({ name: c.name, rule: /\.scrim\s*\{([^}]*)\}/u.exec(c.css)?.[1] ?? '' }))
      .filter((s) => /align-items:\s*flex-start/u.test(s.rule) && /padding-top:[^;]*vh/u.test(s.rule));
    expect(scrims.length, 'the dialogs placed from the top').toBeGreaterThan(4);
    for (const { name, rule } of scrims) {
      expect(rule, name).toMatch(/padding-top:\s*max\([^;]*vh[^;]*var\(--dialog-top\)/u);
    }
    expect(tokens('light').get('dialog-top'), 'measured from the toolbar').toMatch(/var\(--toolbar-h\)/u);
  });
});

describe('scrollbars while an overlay has the window', () => {
  /**
   * WebKitGTK draws a scroller's bar above page content, so the commit list's thumb ran down
   * the middle of every open context menu and of the command palette — a three-pixel rule
   * across the words. No `z-index` on the overlay reaches it, because the bar is not in the
   * page's stacking order at all, and Chrome orders it correctly, so nothing but the real
   * window ever showed it.
   */
  const BASE = readFileSync(resolve(import.meta.dirname, '../src/styles/base.css'), 'utf8');

  it('are taken away for as long as a scrim is up', () => {
    expect(BASE).toMatch(/body:has\(\.scrim\)[^{]*\{[^}]*scrollbar-width:\s*none/u);
    expect(BASE).toMatch(/body:has\(\.scrim\)[^{]*::-webkit-scrollbar[^{]*\{[^}]*display:\s*none/u);
  });

  it('are keyed on the scrim every overlay already draws', () => {
    // So an overlay added later is covered by being built the way the others are.
    const wearing = componentStyles().filter((c) => /\.scrim\s*[,{]/u.test(c.css));
    expect(wearing.length, 'the overlays that draw one').toBeGreaterThan(4);
  });
});

describe('the token file', () => {
  it('offers a size for lettering inside a shape, outside the reading scale', () => {
    expect(tokens('light').has('text-mark')).toBe(true);
  });
});

describe('a check box that is partly ticked', () => {
  // Every box is drawn by base.css with `appearance: none`, so WebKitGTK draws nothing for
  // `indeterminate` unless a rule does: the folder picker's half-chosen folder looked unticked.
  const BASE = readFileSync(resolve(import.meta.dirname, '../src/styles/base.css'), 'utf8');

  it('is drawn, filled and with a bar where the tick would be', () => {
    expect(BASE).toMatch(/input\[type='checkbox'\]:indeterminate\s*\{[^}]*background:\s*var\(--accent\)/u);
    expect(BASE).toMatch(/input\[type='checkbox'\]:indeterminate::before\s*\{[^}]*transform:\s*scale\(1\)/u);
  });
});

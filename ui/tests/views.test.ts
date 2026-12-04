// @vitest-environment happy-dom
import { beforeEach, describe, expect, it } from 'vitest';

import { ViewsState } from '../src/state/views.svelte';

describe('remembered view choices', () => {
  beforeEach(() => {
    localStorage.clear();
  });

  it('survives a restart, which is the whole point of them', () => {
    const first = new ViewsState();
    first.set('diff', 'split');
    first.set('changes', 'path');

    // A second instance is what the next launch builds.
    const second = new ViewsState();
    expect(second.current.diff).toBe('split');
    expect(second.current.changes).toBe('path');
  });

  it('starts on the shipped choices when nothing has been stored', () => {
    const views = new ViewsState();
    expect(views.current.diff).toBe('inline');
    expect(views.current.commitFiles).toBe('path');
    expect(views.current.sidebar).toBe('open');
    // Remote and tag lists run to hundreds on a real repository.
    expect(views.current.collapsed).toEqual({ remote: true, tags: true });
  });

  it('remembers which sidebar sections were closed on purpose', () => {
    const views = new ViewsState();
    views.setCollapsed('tags', false);
    views.setCollapsed('submodules', true);

    const next = new ViewsState();
    expect(next.current.collapsed['tags']).toBe(false);
    expect(next.current.collapsed['submodules']).toBe(true);
  });

  it('ignores a stored value that names a mode no longer offered', () => {
    // Written by an older release. Taken at face value it leaves a panel rendering nothing.
    localStorage.setItem(
      'coral.views',
      JSON.stringify({ diff: 'three-way', changes: 'tree', sidebar: 'yes' }),
    );
    const views = new ViewsState();
    expect(views.current.diff).toBe('inline');
    expect(views.current.changes, 'a value that is still valid is kept').toBe('tree');
    expect(views.current.sidebar).toBe('open');
  });

  it('checks spelling in US English unless told otherwise, and remembers the choice', () => {
    expect(new ViewsState().current.spelling).toBe('en-US');
    new ViewsState().set('spelling', 'en-GB');
    expect(new ViewsState().current.spelling).toBe('en-GB');
    new ViewsState().set('spelling', 'off');
    expect(new ViewsState().current.spelling).toBe('off');
  });

  it('lists commits by date unless told otherwise, and remembers the choice', () => {
    expect(new ViewsState().current.graphOrder).toBe('date');
    new ViewsState().set('graphOrder', 'topological');
    expect(new ViewsState().current.graphOrder).toBe('topological');
    localStorage.setItem('coral.views', JSON.stringify({ graphOrder: 'commit-time' }));
    expect(new ViewsState().current.graphOrder, 'nobody chooses the stand-in').toBe('date');
  });

  it('forgets a spelling dialect it has no dictionary for', () => {
    localStorage.setItem('coral.views', JSON.stringify({ spelling: 'fr-FR' }));
    expect(new ViewsState().current.spelling).toBe('en-US');
    localStorage.setItem('coral.views', JSON.stringify({ spelling: false }));
    expect(new ViewsState().current.spelling).toBe('en-US');
  });

  it('clamps a stored terminal size into the range the splitter allows', () => {
    localStorage.setItem('coral.views', JSON.stringify({ terminalSize: 9000 }));
    expect(new ViewsState().current.terminalSize).toBe(900);

    localStorage.setItem('coral.views', JSON.stringify({ terminalSize: -3 }));
    expect(new ViewsState().current.terminalSize).toBe(120);
  });

  it('opens on the defaults when the stored entry is not JSON at all', () => {
    localStorage.setItem('coral.views', 'not json');
    expect(new ViewsState().current.diff).toBe('inline');
  });

  it('reads a left panel that was stored as a boolean, before it had three states', () => {
    // A release that has been used has `true` or `false` in storage. `false` there means the
    // panel was deliberately put away, and opening the window with it back is the one thing
    // this must not do.
    localStorage.setItem('coral.views', JSON.stringify({ sidebar: false }));
    expect(new ViewsState().current.sidebar).toBe('hidden');

    localStorage.setItem('coral.views', JSON.stringify({ sidebar: true }));
    expect(new ViewsState().current.sidebar).toBe('open');
  });

  it('keeps the minimised left panel minimised across a restart', () => {
    localStorage.setItem('coral.views', JSON.stringify({ sidebar: 'rail' }));
    expect(new ViewsState().current.sidebar).toBe('rail');
  });

  it('opens the panel rather than trusting a state it does not know', () => {
    localStorage.setItem('coral.views', JSON.stringify({ sidebar: 'folded' }));
    expect(new ViewsState().current.sidebar).toBe('open');
  });

  it('resets everything, for when something has been left unusable', () => {
    const views = new ViewsState();
    views.set('sidebar', 'hidden');
    views.set('details', false);
    views.reset();

    expect(views.current.sidebar).toBe('open');
    expect(new ViewsState().current.details).toBe(true);
  });
});

describe('which shell the terminal runs', () => {
  it('leaves both to the machine until somebody chooses', () => {
    // An empty shell means "whatever this machine would use" and a null login means "whatever
    // this platform does", which is the only sensible default: macOS gets its PATH from the
    // login files and cannot skip them, and a Linux desktop has already read them.
    const views = new ViewsState();
    expect(views.current.terminalShell).toBe('');
    expect(views.current.terminalLogin).toBeNull();
  });

  it('remembers a choice, including turning the login files off', () => {
    const first = new ViewsState();
    first.set('terminalShell', '/usr/bin/fish');
    first.set('terminalLogin', false);

    const second = new ViewsState();
    expect(second.current.terminalShell).toBe('/usr/bin/fish');
    expect(second.current.terminalLogin, 'false is a choice, not an absence').toBe(false);
  });

  it('ignores a stored login setting that is neither a decision nor an absence', () => {
    localStorage.setItem('coral.views', JSON.stringify({ terminalLogin: 'yes please' }));
    expect(new ViewsState().current.terminalLogin).toBeNull();
  });

  it('keeps a zoom only when it is one of the steps, and a terminal size within bounds', () => {
    localStorage.setItem('coral.views', JSON.stringify({ zoom: 1.25, terminalFontSize: 40 }));
    let read = new ViewsState().current;
    expect(read.zoom).toBe(1.25);
    expect(read.terminalFontSize).toBe(24);
    localStorage.setItem('coral.views', JSON.stringify({ zoom: 1.37, terminalFontSize: 'big' }));
    read = new ViewsState().current;
    expect(read.zoom).toBe(1);
    expect(read.terminalFontSize).toBe(12);
  });
});

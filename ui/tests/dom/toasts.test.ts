// @vitest-environment happy-dom
import { render } from '@testing-library/svelte';
import { describe, expect, it } from 'vitest';

import Toasts from '../../src/app/Toasts.svelte';
import { ToastsState } from '../../src/state/toasts.svelte';

describe('a toast about another repository', () => {
  it('names the repository once the window shows a different one', () => {
    const toasts = new ToastsState();
    toasts.push('error', 'push failed', 'rejected', '/work/site');
    toasts.push('ok', 'fetch complete', '', '/work/coral');

    const { container } = render(Toasts, { toasts, here: '/work/coral' });
    const shown = [...container.querySelectorAll('.toast')];

    expect(shown[0]?.querySelector('.where')?.textContent).toBe('site');
    // The one about the repository in front of you says nothing it does not need to.
    expect(shown[1]?.querySelector('.where')).toBeNull();
  });

  it('says nothing more for a toast that belongs to no repository', () => {
    const toasts = new ToastsState();
    toasts.push('ok', 'Copied', 'abc123');

    const { container } = render(Toasts, { toasts, here: '/work/coral' });

    expect(container.querySelector('.where')).toBeNull();
  });

  it('names it on the Start page, where no repository is in front', () => {
    const toasts = new ToastsState();
    toasts.push('error', 'clone failed', 'refused', '/work/new');

    const { container } = render(Toasts, { toasts, here: null });

    expect(container.querySelector('.where')?.textContent).toBe('new');
  });
});

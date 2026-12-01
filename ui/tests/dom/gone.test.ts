// @vitest-environment happy-dom
import { cleanup, render } from '@testing-library/svelte';
import { fireEvent } from '@testing-library/dom';
import { afterEach, describe, expect, it, vi } from 'vitest';
import Gone from '../../src/app/Gone.svelte';

/**
 * A tab whose folder was moved, renamed or deleted while it was open. The window showed git's
 * "not a git repository: <path>" across the top of an empty page, with nothing saying what had
 * happened or what could be done about it.
 */
describe('a tab whose repository has gone', () => {
  afterEach(cleanup);

  it('says plainly what happened and how it comes back', () => {
    const { container } = render(Gone, {
      props: { name: 'doomed', path: '/work/doomed', onRetry: () => {}, onClose: () => {} },
    });
    const said = (container.textContent ?? '').replace(/\s+/gu, ' ');
    expect(said).toContain('doomed is not where it was');
    expect(said).toContain('/work/doomed');
    expect(said).toContain('moved, renamed or deleted');
    expect(said).toContain('There is no repository at');
    expect(said).not.toContain('not a git repository');
  });

  it('closes the tab when asked', async () => {
    const onClose = vi.fn();
    const { getByRole } = render(Gone, {
      props: { name: 'doomed', path: '/work/doomed', onRetry: () => {}, onClose },
    });
    await fireEvent.click(getByRole('button', { name: 'Close this tab' }));
    expect(onClose).toHaveBeenCalledOnce();
  });

  it('looks again when asked', async () => {
    const onRetry = vi.fn();
    const { getByRole } = render(Gone, {
      props: { name: 'doomed', path: '/work/doomed', onRetry, onClose: () => {} },
    });
    await fireEvent.click(getByRole('button', { name: 'Try again' }));
    expect(onRetry).toHaveBeenCalledOnce();
  });
});

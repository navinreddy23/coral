import { describe, expect, it, vi } from 'vitest';

import { describe as phrase, outcomeToast, ToastsState } from '../src/state/toasts.svelte';

describe('toasts', () => {
  it('stacks rather than replacing, because a fetch of three remotes has three answers', () => {
    const toasts = new ToastsState();
    toasts.push('ok', 'origin fetched');
    toasts.push('error', 'upstream refused');

    expect(toasts.items.map((t) => t.title)).toEqual(['origin fetched', 'upstream refused']);
  });

  it('closes one without touching the rest', () => {
    const toasts = new ToastsState();
    const first = toasts.push('ok', 'one');
    toasts.push('ok', 'two');

    toasts.dismiss(first);
    expect(toasts.items.map((t) => t.title)).toEqual(['two']);
  });

  it('keeps only the newest few, so a burst cannot fill the window', () => {
    const toasts = new ToastsState();
    for (let i = 0; i < 9; i++) toasts.push('info', `toast ${i}`);

    expect(toasts.items).toHaveLength(ToastsState.MAX);
    expect(toasts.items[0]?.title).toBe('toast 4');
    expect(toasts.items.at(-1)?.title).toBe('toast 8');
  });

  it('keeps a failure that waits to be dismissed when a burst comes after it', () => {
    // A push turned away, then five more answers: the refusal fell off the top unread.
    const toasts = new ToastsState();
    toasts.push('error', 'refused');
    for (let i = 0; i < 6; i++) toasts.push('info', `toast ${i}`);

    expect(toasts.items).toHaveLength(ToastsState.MAX);
    expect(toasts.items[0]?.title).toBe('refused');
    expect(toasts.items.at(-1)?.title).toBe('toast 5');
  });

  it('lets the oldest failure go when every one waits', () => {
    const toasts = new ToastsState();
    for (let i = 0; i < 7; i++) toasts.push('error', `error ${i}`);

    expect(toasts.items.map((t) => t.title)).toEqual(['error 2', 'error 3', 'error 4', 'error 5', 'error 6']);
  });

  it('lets a success go rather than a failure when every older one waits', () => {
    // A refused push, four failed fetches, then one that worked: the refusal fell off for a
    // notice that would have gone by itself in seconds.
    const toasts = new ToastsState();
    toasts.push('warn', 'push was rejected');
    for (let i = 0; i < 4; i++) toasts.push('error', `fetch failed ${i}`);
    toasts.push('ok', 'fetch complete');

    expect(toasts.items.map((t) => t.title)).toEqual([
      'push was rejected',
      'fetch failed 0',
      'fetch failed 1',
      'fetch failed 2',
      'fetch failed 3',
    ]);
  });

  it('dismisses a success by itself but leaves a failure up', () => {
    vi.useFakeTimers();
    try {
      const toasts = new ToastsState();
      toasts.push('ok', 'pushed');
      toasts.push('error', 'rejected');

      vi.advanceTimersByTime(10_000);
      // A failure has to survive looking away from the window.
      expect(toasts.items.map((t) => t.title)).toEqual(['rejected']);
    } finally {
      vi.useRealTimers();
    }
  });

  it('clears every timer when the stack is emptied', () => {
    vi.useFakeTimers();
    try {
      const toasts = new ToastsState();
      toasts.push('ok', 'one');
      toasts.clear();
      toasts.push('error', 'two');

      // If the first toast's timer had survived, it would fire and clear this one too.
      vi.advanceTimersByTime(10_000);
      expect(toasts.items.map((t) => t.title)).toEqual(['two']);
    } finally {
      vi.useRealTimers();
    }
  });
});

describe('phrasing an outcome', () => {
  it('tells "already up to date" apart from a pull that brought commits', () => {
    // Both are successes, and reporting them the same way leaves the user unsure whether
    // anything happened at all.
    const quiet = phrase('pull', 'Already up to date.', false);
    expect(quiet.kind).toBe('info');
    expect(quiet.title).toContain('already up to date');

    const busy = phrase('pull', 'Updating a1b2c3..d4e5f6\nFast-forward', false);
    expect(busy.kind).toBe('ok');
    expect(busy.detail).toContain('Fast-forward');
  });

  it('says a patch that was already there changed nothing', () => {
    const said = phrase('apply a patch', 'Already applied: nothing changed.', false);
    expect(said.kind).toBe('info');
    expect(said.title).toBe('apply a patch: already applied');
  });

  it('marks a stop on conflicts as needing attention rather than as a success', () => {
    const said = phrase('merge', 'CONFLICT (content): Merge conflict in a.txt', true);
    expect(said.kind).toBe('warn');
    expect(said.title).toContain('stopped on conflicts');
  });

  it('accepts the hyphenated spelling git also uses', () => {
    expect(phrase('push', 'Everything up-to-date', false).kind).toBe('info');
  });
});

describe('what to call an outcome that did not complete', () => {
  it('calls a rejected push rejected, because nothing conflicted', () => {
    // The branch moved on the remote while this one was being written. The answer is to
    // fetch, not to resolve anything.
    const said = phrase(
      'push',
      'refs/heads/topic -> refs/heads/topic [rejected] (fetch first)',
      true,
    );
    expect(said.title).toBe('push was rejected');
    expect(said.kind).toBe('warn');
  });

  it('says a force refused for a stale lease replaced nothing, because the remote moved', () => {
    // The lease doing its job: something reached the remote after the question was asked.
    const said = phrase(
      'force push topic',
      'b1c2d3e4 -> refs/heads/topic [rejected] (stale info)',
      true,
    );
    expect(said.title).toBe('force push topic was refused');
    expect(said.detail).toContain('moved after Coral read it');
    expect(said.detail).toContain('nothing there was replaced');
    expect(said.kind).toBe('warn');
  });

  it('calls a stop with nothing conflicted stopped, and keeps git\'s reason', () => {
    // A patch for a file this repository never had cannot be merged at all. It stopped with
    // no file conflicted, and the toast said "apply a patch complete" in green over the error.
    const said = phrase(
      'apply a patch',
      "error: invalid object 100644 0247d8f6 for 'img.png'\n" +
        'error: Repository lacks necessary blobs to fall back on 3-way merge.\n' +
        'hint: When you have resolved this problem, run "git am --continue".\n' +
        'Patch failed at 0001 art: make the square blue',
      false,
      true,
    );
    expect(said.kind).toBe('warn');
    expect(said.title).toBe('apply a patch stopped');
    expect(said.detail).toContain('lacks necessary blobs');
    expect(said.detail).toContain('Patch failed at 0001');
    expect(said.detail).not.toContain('hint:');
  });

  it('still calls a stopped rebase a conflict', () => {
    const said = phrase('rebase onto main', 'error: could not apply 1a2b3c4', true);
    expect(said.title).toBe('rebase onto main stopped on conflicts');
  });

  /**
   * The window answers a stop by opening the merge tool on the files that stopped it, so the
   * toast beside it saying `error: could not revert 02c9e47…` reports a failure where there
   * was none, in git's words, restating the title underneath it.
   */
  it('does not repeat git\'s own complaint under a title that already says it', () => {
    const said = phrase(
      'revert 02c9e476',
      'error: could not revert 02c9e47... Add a page about coffee\n' +
        'hint: After resolving the conflicts, mark them with git add',
      true,
    );
    expect(said.title).toBe('revert 02c9e476 stopped on conflicts');
    expect(said.detail).toBe('');
  });

  it('keeps the part that names the files, which the title does not', () => {
    const said = phrase(
      'stash pop',
      'error: could not apply 1a2b3c4\nCONFLICT (content): Merge conflict in log.txt',
      true,
    );
    expect(said.detail).toBe('CONFLICT (content): Merge conflict in log.txt');
  });

  it('leaves a rejected push its reason, since nothing opens to explain that one', () => {
    const said = phrase('push', 'error: failed to push some refs\n! [rejected] main -> main', true);
    expect(said.title).toBe('push was rejected');
    expect(said.detail).toContain('[rejected]');
  });

  it('lets undo and redo say what they did, without completing the sentence', () => {
    // They answer with the whole thing — "undid commit" — where a fetch answers with "fetch"
    // and this adds the verb. Put through the same wording it read "undid commit complete".
    expect(outcomeToast('undo', 'undid commit', '', false)).toEqual({
      kind: 'ok',
      title: 'undid commit',
      detail: '',
    });
    expect(outcomeToast('redo', 'redid merge feature', '', false).title).toBe(
      'redid merge feature',
    );
  });

  it('leads a bisect verdict with where the search has got to', () => {
    expect(
      outcomeToast('bisectMark', 'mark this commit bad', 'fd90b123 is the first bad commit', false),
    ).toEqual({ kind: 'ok', title: 'fd90b123 is the first bad commit', detail: '' });
  });

  it('completes the sentence for every other action', () => {
    expect(outcomeToast('fetch', 'fetch', 'From origin', false)).toEqual({
      kind: 'ok',
      title: 'fetch complete',
      detail: 'From origin',
    });
  });

  it('still warns about a conflict, and still notices nothing to do', () => {
    expect(outcomeToast('merge', 'merge feature', 'CONFLICT (content)', true).kind).toBe('warn');
    expect(outcomeToast('pull', 'pull', 'Already up to date.', false).kind).toBe('info');
  });
});

describe('a stop git explains with commands to type', () => {
  it('is said the way the merge tool beside it says it', () => {
    const empty = outcomeToast(
      'cherryPick',
      'cherry-pick db25fa9d',
      'The previous cherry-pick is now empty, possibly due to conflict resolution.\n' +
        'If you wish to commit it anyway, use:\n\n    git commit --allow-empty\n\n' +
        "Otherwise, please use 'git cherry-pick --skip'",
      false,
      true,
    );
    expect(empty.title).toBe('cherry-pick db25fa9d stopped');
    expect(empty.detail).toContain('nothing left to record');
    expect(empty.detail).not.toContain('allow-empty');

    const edit = outcomeToast(
      'rebase',
      'rebase',
      'Stopped at 2e18675...  third\nYou can amend the commit now, with\n\n  git commit --amend\n',
      false,
      true,
    );
    expect(edit.detail).toContain('Stopped at 2e18675 third, as asked');
    expect(edit.detail).not.toContain('git commit --amend');

    // With git's own output first: the commit a change made at the last stop became.
    const after = outcomeToast(
      'rebase',
      'rebase',
      '[detached HEAD cff7b32] commit b\n 1 file changed, 1 insertion(+)\n' +
        'Stopped at 2e18675...  third\nYou can amend the commit now, with\n',
      false,
      true,
    );
    expect(after.detail).toContain('Stopped at 2e18675 third, as asked');
  });
});

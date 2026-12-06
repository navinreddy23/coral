import { describe, expect, it } from 'vitest';
import { CommitState } from '../src/state/commit.svelte';

/** Enough of a worktree for `ready`: one staged file and nothing running. */
const staged = { staged: [{ path: 'a.txt' }], busy: false } as never;

describe('the message being written', () => {
  it('joins the summary and the description the way git expects', () => {
    const draft = new CommitState();
    draft.summary = '  a summary  ';
    expect(draft.message).toBe('a summary');
    draft.description = '  and why  ';
    expect(draft.message).toBe('a summary\n\nand why');
  });

  it('needs something staged to commit, but not to amend', () => {
    const draft = new CommitState();
    draft.summary = 'something';
    const empty = { staged: [], busy: false } as never;
    expect(draft.ready(empty)).toBe(false);
    draft.amend = true;
    expect(draft.ready(empty)).toBe(true);
    expect(draft.ready(staged)).toBe(true);
  });
});

describe('seeding an amend', () => {
  it('fills both fields from the commit being replaced', () => {
    const draft = new CommitState();
    draft.seed('fix: the summary', 'and the body\n');
    expect(draft.summary).toBe('fix: the summary');
    expect(draft.description).toBe('and the body');
    expect(draft.message).toBe('fix: the summary\n\nand the body');
  });

  /** Unticking has to leave the box as it found it, or it eats a message it did not write. */
  it('takes back what it put there, and only that', () => {
    const draft = new CommitState();
    draft.seed('fix: the summary', '');
    draft.unseed();
    expect(draft.summary).toBe('');

    draft.seed('fix: the summary', '');
    draft.summary = 'fix: what the user typed instead';
    draft.unseed();
    expect(draft.summary).toBe('fix: what the user typed instead');
  });

  it('forgets the seed once the commit is made, so the next untick takes nothing', () => {
    const draft = new CommitState();
    draft.seed('fix: the summary', '');
    draft.clear();
    draft.summary = 'a new commit';
    draft.unseed();
    expect(draft.summary).toBe('a new commit');
  });
});

describe('the message git prepared', () => {
  /**
   * A merge, cherry-pick or revert asked for without committing leaves the changes staged and
   * writes the message it would have used into the git dir. Coral opens no editor, so the
   * subject git had already chosen went nowhere and had to be typed again from the row above.
   */
  it('fills the box as a subject and a body', () => {
    const draft = new CommitState();
    draft.prepare("Merge branch 'side'\n\nwhy it was merged");
    expect(draft.summary).toBe("Merge branch 'side'");
    expect(draft.description).toBe('why it was merged');
    expect(draft.message).toBe("Merge branch 'side'\n\nwhy it was merged");
  });

  it('takes a message that is only a subject', () => {
    const draft = new CommitState();
    draft.prepare('Oops: a stray debug line');
    expect(draft.summary).toBe('Oops: a stray debug line');
    expect(draft.description).toBe('');
  });

  /**
   * Unlike the message an amend is seeded with, this one is not taken back. Amend puts a
   * message there because a tick was pressed and removes it when that tick is undone; this is
   * a starting point for a commit that is going to be made either way.
   */
  it('stays when an amend is ticked and unticked over it', () => {
    const draft = new CommitState();
    draft.prepare('Oops: a stray debug line');
    draft.amend = true;
    draft.unseed();
    expect(draft.summary).toBe('Oops: a stray debug line');
  });
});

describe('the next message git prepares', () => {
  /**
   * A cherry-pick of two commits that stops at each prepares each one's message in turn. The
   * box kept the first one's at the second stop, over git's own file saying the second's, and
   * an edit made there went in as the second commit's message.
   */
  it('replaces the last one while it is still as git wrote it', () => {
    const draft = new CommitState();
    draft.offer('ledger: round amounts to cents');
    draft.offer('tests: rounding');
    expect(draft.summary).toBe('tests: rounding');
    expect(draft.edited()).toBeNull();
  });

  it('leaves the last one alone once it has been edited', () => {
    const draft = new CommitState();
    draft.offer('ledger: round amounts to cents');
    draft.summary = 'ledger: round to whole cents';
    draft.offer('tests: rounding');
    expect(draft.summary).toBe('ledger: round to whole cents');
  });

  it('fills an empty box, and leaves alone one somebody typed in', () => {
    const empty = new CommitState();
    empty.offer('tests: rounding');
    expect(empty.summary).toBe('tests: rounding');
    const typed = new CommitState();
    typed.summary = 'my own words';
    typed.offer('tests: rounding');
    expect(typed.summary).toBe('my own words');
  });
});

describe('taking a prepared message back', () => {
  /**
   * A merge finished from the conflict tool never passes through the commit panel, so nothing
   * cleared the draft: the box was left holding "Merge branch 'side'" over a commit that had
   * already been made, ready to be suggested for whatever was staged next.
   */
  it('empties the box when the operation it belonged to is over', () => {
    const draft = new CommitState();
    draft.prepare("Merge branch 'side'");
    draft.withdraw();
    expect(draft.summary).toBe('');
    expect(draft.description).toBe('');
  });

  it('leaves alone what was typed over it', () => {
    const draft = new CommitState();
    draft.prepare("Merge branch 'side'");
    draft.summary = 'Bring the tea page in from side';
    draft.withdraw();
    expect(draft.summary).toBe('Bring the tea page in from side');
  });

  it('takes nothing back twice, nor anything it did not put there', () => {
    const draft = new CommitState();
    draft.prepare('Oops: a stray debug line');
    draft.withdraw();
    draft.summary = 'Something else entirely';
    draft.withdraw();
    expect(draft.summary).toBe('Something else entirely');
  });
});

describe('the commit template', () => {
  const TEMPLATE = '[TICKET-]\n\nWhy:';

  it('is where an empty box starts', () => {
    const draft = new CommitState();
    draft.useTemplate(TEMPLATE);
    expect(draft.summary).toBe('[TICKET-]');
    expect(draft.description).toBe('Why:');
    expect(draft.untouched).toBe(true);
  });

  it('is no message until it is edited, as at git\'s own editor', () => {
    const draft = new CommitState();
    draft.useTemplate(TEMPLATE);
    expect(draft.ready(staged)).toBe(false);
    draft.summary = '[TICKET-42] fix the parser';
    expect(draft.templated).toBe(false);
    expect(draft.ready(staged)).toBe(true);
  });

  it('never replaces something already typed', () => {
    const draft = new CommitState();
    draft.summary = 'mine';
    draft.useTemplate(TEMPLATE);
    expect(draft.summary).toBe('mine');
  });

  it('comes back after a commit, and goes when the repository has none', () => {
    const draft = new CommitState();
    draft.useTemplate(TEMPLATE);
    draft.summary = '[TICKET-42] done';
    draft.clear();
    expect(draft.summary).toBe('[TICKET-]');
    draft.useTemplate(null);
    expect(draft.message).toBe('');
  });

  it('gives way to an amend\'s message and returns when the amend is unticked', () => {
    const draft = new CommitState();
    draft.useTemplate(TEMPLATE);
    draft.seed('fix: old', '');
    draft.unseed();
    expect(draft.summary).toBe('[TICKET-]');
  });
});

describe('a prepared message edited while an operation waits', () => {
  it('is offered to continue with only once it differs from what git prepared', () => {
    const draft = new CommitState();
    draft.prepare('Parser a\n\nParser b');
    expect(draft.edited()).toBeNull();
    draft.summary = 'Parser a and b';
    draft.description = '';
    expect(draft.edited()).toBe('Parser a and b');
    draft.clear();
    expect(draft.edited()).toBeNull();
  });

  it('is never a message nobody prepared', () => {
    const draft = new CommitState();
    draft.summary = 'mine';
    expect(draft.edited()).toBeNull();
  });
});

describe('co-authors', () => {
  const people = [
    { name: 'Grace Hopper', email: 'grace@fixture.invalid', commits: 4 },
    { name: 'Alan Turing', email: 'alan@fixture.invalid', commits: 1 },
  ];

  it('takes a full name and address, or the name or address of somebody known', () => {
    const draft = new CommitState();
    draft.people = people;
    expect(draft.addCoAuthor('Ada Lovelace <ada@fixture.invalid>')).toBe(true);
    expect(draft.addCoAuthor('grace@fixture.invalid')).toBe(true);
    expect(draft.addCoAuthor('alan turing')).toBe(true);
    expect(draft.coAuthors).toEqual([
      'Ada Lovelace <ada@fixture.invalid>',
      'Grace Hopper <grace@fixture.invalid>',
      'Alan Turing <alan@fixture.invalid>',
    ]);
  });

  it('refuses what is not somebody, and nobody twice', () => {
    const draft = new CommitState();
    draft.people = people;
    expect(draft.addCoAuthor('someone')).toBe(false);
    expect(draft.addCoAuthor('<no-name@fixture.invalid>')).toBe(false);
    expect(draft.addCoAuthor('Grace Hopper')).toBe(true);
    expect(draft.addCoAuthor('grace@fixture.invalid')).toBe(false);
    expect(draft.coAuthors).toHaveLength(1);
  });

  it('goes with the message once it is committed', () => {
    const draft = new CommitState();
    draft.addCoAuthor('Ada Lovelace <ada@fixture.invalid>');
    draft.removeCoAuthor('nobody');
    expect(draft.coAuthors).toHaveLength(1);
    draft.clear();
    expect(draft.coAuthors).toEqual([]);
  });
});

describe('the message once committed', () => {
  it('goes, with the amend and the co-authors, while the box still says it', () => {
    const draft = new CommitState();
    draft.summary = 'fix the parser';
    draft.amend = true;
    draft.coAuthors = ['Bob <bob@example.invalid>'];
    draft.clearIfStill('fix the parser');
    expect([draft.message, draft.amend, draft.coAuthors]).toEqual(['', false, []]);
  });

  it('stays where the box has since been given another', () => {
    const draft = new CommitState();
    draft.summary = 'another tab\'s message';
    draft.amend = true;
    draft.clearIfStill('fix the parser');
    expect([draft.message, draft.amend]).toEqual(["another tab's message", true]);
  });
});


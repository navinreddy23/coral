// @vitest-environment happy-dom
import { render } from '@testing-library/svelte';
import { fireEvent } from '@testing-library/dom';
import { describe, expect, it, vi } from 'vitest';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('../../src/ipc/invoke', () => ({ invoke: vi.fn(), isPreview: () => false }));
// The window subscribes to terminal output and to repository changes. Neither channel
// exists without the Tauri shell, and the real `listen` throws rather than returning.
vi.mock('@tauri-apps/api/event', () => ({ listen: async () => () => undefined }));
vi.mock('@tauri-apps/plugin-dialog', () => ({ open: vi.fn() }));
vi.mock('@tauri-apps/plugin-opener', () => ({ openUrl: vi.fn() }));

import Ask from '../../src/app/Ask.svelte';
import { modal } from '../../src/app/modal';

type Answer = { choice: string | null; text: string };

function ask(over: Record<string, unknown> = {}) {
  const answers: Answer[] = [];
  const view = render(Ask, {
    props: {
      title: 'New branch',
      detail: 'Created at master and checked out.',
      // Stated, not inferred from the placeholder: a question that wants text but has no hint
      // to offer used to render no field at all.
      asksText: true,
      placeholder: 'feature/…',
      initial: '',
      choices: [{ id: 'create', label: 'Create branch', primary: true }],
      onAnswer: (choice: string | null, text: string) => answers.push({ choice, text }),
      ...over,
    },
  });
  return { answers, ...view };
}

describe('a question that arrives on its own', () => {
  // Asked when a push or a fetch ends, long after its click, it meets keys meant for what had
  // the focus, the terminal or a field: the space pressed "Pull and rebase", on which the
  // question started, and an Enter answered it unseen. However near the end of a pause it
  // came, an Enter 60 ms after it was up trusted an unknown host key.
  const pulls = [
    { id: 'pull', label: 'Pull and rebase', primary: true },
    { id: 'force', label: 'Force push', danger: true },
  ];

  function clock() {
    const at = { now: 10_000 };
    const spy = vi.spyOn(performance, 'now').mockImplementation(() => at.now);
    return { at, restore: () => spy.mockRestore() };
  }

  it('starts on none of its buttons and takes no Enter or space until it has been up a while', async () => {
    const { at, restore } = clock();
    const { answers, container } = ask({ asksText: false, choices: pulls, arrived: true });
    const panel = container.querySelector('[role="dialog"]') as HTMLElement;
    const primary = container.querySelector('button.primary') as HTMLButtonElement;
    expect(document.activeElement, 'no button of its own takes the typing').toBe(panel);

    at.now += 60;
    await fireEvent.keyDown(document.body, { key: 'Enter' });
    expect(answers).toEqual([]);
    primary.focus();
    at.now += 300;
    expect(await fireEvent.keyDown(primary, { key: ' ' }), 'the space is kept from the button').toBe(false);

    at.now += 600;
    await fireEvent.keyDown(document.body, { key: 'Enter' });
    expect(answers).toEqual([{ choice: 'pull', text: '' }]);
    restore();
  });

  it('waits for keys still coming to stop', async () => {
    const { at, restore } = clock();
    const { answers } = ask({ asksText: false, choices: pulls, arrived: true });
    for (const step of [300, 400, 400, 450]) {
      at.now += step;
      await fireEvent.keyDown(document.body, { key: step === 450 ? 'Enter' : 'a' });
    }
    expect(answers).toEqual([]);
    at.now += 600;
    await fireEvent.keyDown(document.body, { key: 'Enter' });
    expect(answers).toEqual([{ choice: 'pull', text: '' }]);
    restore();
  });

  it('still lets Escape put it away', async () => {
    const { at, restore } = clock();
    const { answers } = ask({ asksText: false, choices: pulls, arrived: true });
    at.now += 100;
    await fireEvent.keyDown(document.body, { key: 'Escape' });
    expect(answers).toEqual([{ choice: null, text: '' }]);
    restore();
  });

  it('keeps Shift+Tab inside it from where it starts', async () => {
    // It starts on itself, ahead of its first button, and the trap wrapped only from that
    // button: Shift+Tab left for the sheet behind the scrim, and a space pressed its Close.
    const { at, restore } = clock();
    const { container } = ask({ asksText: false, choices: pulls, arrived: true });
    const panel = container.querySelector('[role="dialog"]') as HTMLElement;
    const buttons = [...container.querySelectorAll('button')];
    at.now += 60;
    expect(await fireEvent.keyDown(panel, { key: 'Tab', shiftKey: true })).toBe(false);
    expect(document.activeElement).toBe(buttons.at(-1));
    panel.focus();
    expect(await fireEvent.keyDown(panel, { key: 'Tab' })).toBe(false);
    expect(document.activeElement).toBe(buttons[0]);
    restore();
  });

  it('counts a Tab it went round on as a key still coming', async () => {
    // The trap takes the Tab and moves the focus, and the hold never heard of it: Shift+Tab
    // put the focus on Force push, and a space a moment later pressed it.
    const { at, restore } = clock();
    const { answers, container } = ask({ asksText: false, choices: pulls, arrived: true });
    const panel = container.querySelector('[role="dialog"]') as HTMLElement;
    at.now += 430;
    await fireEvent.keyDown(panel, { key: 'Tab', shiftKey: true });
    const force = document.activeElement as HTMLElement;
    expect(force.textContent?.trim()).toBe('Force push');
    at.now += 100;
    expect(await fireEvent.keyDown(force, { key: ' ' }), 'the space is kept from the button').toBe(false);
    expect(await fireEvent.keyDown(force, { key: 'Enter' })).toBe(false);
    expect(answers).toEqual([]);
    restore();
  });

  it('counts a key something behind it took as a key still coming', async () => {
    // A file row behind the scrim, given the focus when a staging landed, takes the arrows and
    // keeps them from the window: the hold ran out under keys still coming, and the Enter
    // after them answered Pull and rebase.
    const { at, restore } = clock();
    const { answers } = ask({ asksText: false, choices: pulls, arrived: true });
    const row = document.createElement('button');
    row.addEventListener('keydown', (event) => event.stopPropagation());
    document.body.append(row);
    for (let step = 0; step < 4; step += 1) {
      at.now += 300;
      await fireEvent.keyDown(row, { key: 'ArrowDown' });
    }
    at.now += 100;
    await fireEvent.keyDown(document.body, { key: 'Enter' });
    expect(answers).toEqual([]);
    row.remove();
    restore();
  });

  it('takes no Enter typed on something behind it', async () => {
    // The row's own, not the question's primary from wherever the focus had gone.
    const { at, restore } = clock();
    const { answers } = ask({ asksText: false, choices: pulls, arrived: true });
    const row = document.createElement('button');
    document.body.append(row);
    at.now += 2000;
    await fireEvent.keyDown(row, { key: 'Enter' });
    expect(answers).toEqual([]);
    await fireEvent.keyDown(document.body, { key: 'Enter' });
    expect(answers).toEqual([{ choice: 'pull', text: '' }]);
    row.remove();
    restore();
  });

  it('asking for a name, starts on itself rather than in its field', () => {
    // In its field, the keys still coming for the terminal typed themselves into the name.
    const { container } = ask({ arrived: true, initial: 'fix/42-crash' });
    expect(document.activeElement).toBe(container.querySelector('[role="dialog"]'));
  });

  it('keeps a space typed into its field while it waits, but not the Enter that would answer', async () => {
    const { at, restore } = clock();
    const { answers, container } = ask({ arrived: true });
    const field = container.querySelector('input') as HTMLInputElement;
    field.focus();
    at.now += 60;
    expect(await fireEvent.keyDown(field, { key: ' ' }), 'a space is part of the name').toBe(true);
    at.now += 100;
    expect(await fireEvent.keyDown(field, { key: 'Enter' })).toBe(false);
    expect(answers).toEqual([]);
    restore();
  });

  it('keeps a newline typed into its box while it waits, but not Ctrl+Enter', async () => {
    const { at, restore } = clock();
    const { answers, container } = ask({ arrived: true, lines: 10 });
    const box = container.querySelector('textarea') as HTMLTextAreaElement;
    box.focus();
    at.now += 60;
    expect(await fireEvent.keyDown(box, { key: 'Enter' }), 'a newline is text').toBe(true);
    at.now += 100;
    expect(await fireEvent.keyDown(box, { key: 'Enter', ctrlKey: true })).toBe(false);
    expect(answers).toEqual([]);
    restore();
  });

  it('answers at once when asked by the key just pressed', async () => {
    const { answers, container } = ask({ asksText: false, choices: pulls });
    expect(document.activeElement).toBe(container.querySelector('button.primary'));
    await fireEvent.keyDown(document.body, { key: 'Enter' });
    expect(answers).toEqual([{ choice: 'pull', text: '' }]);
  });
});

describe('asking a question in the window', () => {
  it('leaves Enter on another of its buttons to that button', async () => {
    // Tab to Cancel and Enter is Cancel. The window's own Enter answered the primary wherever
    // the focus was, and a pull ran from the Cancel button of the push refusal.
    const { answers, container } = ask({
      asksText: false,
      choices: [
        { id: 'pull', label: 'Pull and rebase', primary: true },
        { id: 'force', label: 'Force push', danger: true },
      ],
    });
    const cancel = container.querySelector('button.cancel') as HTMLButtonElement;
    const force = [...container.querySelectorAll('button')].find((b) => b.textContent?.trim() === 'Force push');
    for (const button of [cancel, force as HTMLButtonElement]) {
      button.focus();
      const handed = await fireEvent.keyDown(button, { key: 'Enter' });
      expect(handed, 'the button is left to press itself').toBe(true);
    }
    expect(answers).toEqual([]);

    const primary = container.querySelector('button.primary') as HTMLButtonElement;
    primary.focus();
    await fireEvent.keyDown(document.body, { key: 'Enter' });
    expect(answers).toEqual([{ choice: 'pull', text: '' }]);
  });

  it('reports the choice and the trimmed text', async () => {
    const { answers, container } = ask();
    const input = container.querySelector('input') as HTMLInputElement;
    await fireEvent.input(input, { target: { value: '  feature/x  ' } });
    await fireEvent.click(container.querySelector('button.primary') as HTMLButtonElement);
    expect(answers).toEqual([{ choice: 'create', text: 'feature/x' }]);
  });

  it('asks for a box when more than one line is wanted, and keeps every line', async () => {
    // A commit message is a summary and a body. Asked for in a single line, the body could be
    // neither read nor kept: rewording any commit that had one threw it away.
    const { answers, container } = ask({ lines: 10, initial: 'summary\n\nbody' });
    const box = container.querySelector('textarea') as HTMLTextAreaElement;
    expect(box, 'a box, not a line').not.toBeNull();
    expect(container.querySelector('input')).toBeNull();
    expect(box.value).toBe('summary\n\nbody');

    await fireEvent.input(box, { target: { value: 'new summary\n\nnew body\nand more' } });
    await fireEvent.click(container.querySelector('button.primary') as HTMLButtonElement);
    expect(answers).toEqual([{ choice: 'create', text: 'new summary\n\nnew body\nand more' }]);
  });

  it('lets Enter be a newline in a box, and answers on Ctrl+Enter', async () => {
    const { answers } = ask({ lines: 10, initial: 'summary' });
    await fireEvent.keyDown(window, { key: 'Enter' });
    expect(answers, 'Enter types a line, it does not answer').toEqual([]);

    await fireEvent.keyDown(window, { key: 'Enter', ctrlKey: true });
    expect(answers).toEqual([{ choice: 'create', text: 'summary' }]);
  });

  it('still answers on a bare Enter when it asked for one line', async () => {
    const { answers } = ask({ initial: 'feature/x' });
    await fireEvent.keyDown(window, { key: 'Enter' });
    expect(answers).toEqual([{ choice: 'create', text: 'feature/x' }]);
  });

  it('will not answer with an empty name', async () => {
    // The button is the only way to say yes, so disabling it is the whole guard.
    const { container } = ask();
    expect((container.querySelector('button.primary') as HTMLButtonElement).disabled).toBe(true);
  });

  it('takes the primary choice on Enter and dismisses on Escape', async () => {
    const { answers, container } = ask();
    await fireEvent.input(container.querySelector('input') as HTMLInputElement, {
      target: { value: 'x' },
    });
    await fireEvent.keyDown(window, { key: 'Enter' });
    expect(answers[0]).toEqual({ choice: 'create', text: 'x' });

    const second = ask();
    await fireEvent.keyDown(window, { key: 'Escape' });
    expect(second.answers.at(-1)?.choice).toBeNull();
  });

  it('offers a choice without a text field when none is asked for', () => {
    const { container } = ask({
      title: 'Bring feature into master?',
      asksText: false,
      placeholder: '',
      choices: [
        { id: 'merge', label: 'Merge', primary: true },
        { id: 'rebase', label: 'Rebase' },
      ],
    });
    expect(container.querySelector('input')).toBeNull();
    const labels = [...container.querySelectorAll('.choices button')].map((b) =>
      b.textContent?.trim(),
    );
    expect(labels).toEqual(['Cancel', 'Merge', 'Rebase']);
    // Nothing is typed, so nothing may be disabled.
    expect([...container.querySelectorAll('.choices button')].every((b) => !(b as HTMLButtonElement).disabled)).toBe(true);
  });

  it('dismisses when the backdrop is clicked', async () => {
    const { answers, container } = ask();
    await fireEvent.click(container.querySelector('.scrim') as HTMLElement);
    expect(answers.at(-1)?.choice).toBeNull();
  });
});

describe('keys that are not the question\'s', () => {
  it('leaves a key something ahead of it took', async () => {
    // A menu takes Escape on the way down, and the palette its Enter, running a command that
    // asks at once: the same key then answered the question it put up, unseen.
    const { answers, unmount } = ask();
    const take = (event: KeyboardEvent) => event.preventDefault();
    window.addEventListener('keydown', take, { capture: true });
    try {
      await fireEvent.keyDown(window, { key: 'Escape' });
      await fireEvent.keyDown(window, { key: 'Enter' });
    } finally {
      window.removeEventListener('keydown', take, { capture: true });
    }
    expect(answers).toEqual([]);
    unmount();
  });

  it('leaves Enter on a menu row to the row', async () => {
    // A menu left open over the question: Enter on its row ran the question's primary.
    const { answers, unmount } = ask();
    const menu = document.createElement('div');
    menu.setAttribute('role', 'menu');
    const row = document.createElement('button');
    menu.append(row);
    document.body.append(menu);
    row.focus();
    await fireEvent.keyDown(row, { key: 'Enter' });
    menu.remove();
    expect(answers).toEqual([]);
    unmount();
  });

  it('leaves its keys to a dialog opened over it', async () => {
    const { answers, unmount } = ask();
    const over = document.createElement('div');
    document.body.append(over);
    const gone = modal(over);
    await fireEvent.keyDown(window, { key: 'Escape' });
    await fireEvent.keyDown(window, { key: 'Enter' });
    gone();
    over.remove();
    expect(answers).toEqual([]);

    await fireEvent.keyDown(window, { key: 'Escape' });
    expect(answers.at(-1)?.choice).toBeNull();
    unmount();
  });
});

describe('whether a question offers a field', () => {
  it('offers none unless it says it wants one', () => {
    // A confirmation is not a prompt. This was read off the placeholder, so a question that
    // wanted text but had no hint to offer silently became one that could only be cancelled.
    const { container } = ask({ asksText: false, placeholder: '' });
    expect(container.querySelector('input')).toBeNull();
  });

  it('offers one even with no placeholder to put in it', () => {
    const { container } = ask({ asksText: true, placeholder: '' });
    expect(container.querySelector('input')).not.toBeNull();
  });

  it('lets a confirmation be taken, since there is nothing to type', () => {
    // The primary button is disabled while the text is empty. For a question with no field
    // that would disable it forever.
    const { container } = ask({ asksText: false, placeholder: '' });
    const primary = container.querySelector('button.primary') as HTMLButtonElement;
    expect(primary.disabled).toBe(false);
  });
});

describe('the button that destroys something', () => {
  /**
   * This dialog already refuses to give a destructive question a key that answers it: Enter is
   * pressed to dismiss things, and nothing that cannot be undone should be reachable that way.
   * The button itself said nothing, though — "Delete v2" and "Cancel" were the same grey pair,
   * in a window whose menus mark every destructive line in red.
   */
  it('is marked, where an ordinary one is not', () => {
    const { container } = ask({
      title: 'Delete the tag v2?',
      asksText: false,
      choices: [{ id: 'delete', label: 'Delete v2', danger: true }],
    });
    const button = [...container.querySelectorAll('.choices button')].find(
      (b) => b.textContent?.trim() === 'Delete v2',
    );
    expect(button?.classList.contains('danger')).toBe(true);
    expect(container.querySelector('button.cancel')?.classList.contains('danger')).toBe(false);
  });

  it('takes its colour from the token the rest of the window uses for this', () => {
    ask({ asksText: false, choices: [{ id: 'delete', label: 'Delete', danger: true }] });
    const rule = [...document.styleSheets]
      .flatMap((sheet) => [...(sheet.cssRules ?? [])])
      .map((r) => r.cssText)
      .find((text) => /button\.danger/u.test(text));
    expect(rule).toMatch(/var\(--danger/u);
  });

  it('is still not the one Enter answers', () => {
    // Marking it must not quietly make it primary.
    const { answers } = ask({
      asksText: false,
      choices: [{ id: 'delete', label: 'Delete', danger: true }],
    });
    void fireEvent.keyDown(window, { key: 'Enter' });
    expect(answers).toEqual([]);
  });
});

describe('a question with more than one answer', () => {
  /**
   * Every answer that destroys something is marked, not only the single-answer case. Discarding
   * offers two — keep the new files, or delete them too — and going to a branch that is already
   * here offers a checkout beside a hard reset. In each pair the destructive ones were the same
   * grey as the safe one.
   */
  it('marks each of them on its own', () => {
    const { container } = ask({
      title: 'topic is already here',
      asksText: false,
      choices: [
        { id: 'checkout', label: 'Checkout topic', primary: true },
        { id: 'reset', label: 'Reset topic to origin/topic', danger: true },
      ],
    });
    const marked = [...container.querySelectorAll('.choices button')].map((b) => [
      b.textContent?.trim(),
      b.classList.contains('danger'),
    ]);
    expect(marked).toEqual([
      ['Cancel', false],
      ['Checkout topic', false],
      ['Reset topic to origin/topic', true],
    ]);
  });
});

describe('a question about code', () => {
  it('hands back the text exactly as typed, indentation and all', async () => {
    const answered = vi.fn();
    const view = render(Ask, {
      props: {
        title: 'Stage this hunk as edited',
        asksText: true,
        lines: 6,
        code: true,
        optional: true,
        initial: '\tif (x) {\n\t\treturn;\n',
        choices: [{ id: 'stage', label: 'Stage as edited', primary: true }],
        onAnswer: answered,
      },
    });
    const box = view.container.querySelector('textarea') as HTMLTextAreaElement;
    expect(box.getAttribute('wrap')).toBe('off');
    expect(view.container.querySelector('.panel.code')).not.toBeNull();
    await fireEvent.click([...view.container.querySelectorAll('button')].find(
      (b) => b.textContent?.includes('Stage as edited'),
    ) as HTMLButtonElement);
    expect(answered).toHaveBeenCalledWith('stage', '\tif (x) {\n\t\treturn;\n');
  });

  it('sets it in the same monospace face as the diff it came from', () => {
    render(Ask, {
      props: {
        title: 'Stage this hunk as edited',
        asksText: true,
        code: true,
        choices: [],
        onAnswer: () => {},
      },
    });
    const rule = [...document.styleSheets]
      .flatMap((sheet) => [...(sheet.cssRules ?? [])])
      .map((r) => r.cssText)
      .find((text) => /\.panel\.code[^{]* textarea/u.test(text));
    expect(rule).toMatch(/var\(--font-mono\)/u);
  });

  it('still trims an ordinary answer', async () => {
    const answered = vi.fn();
    const view = render(Ask, {
      props: {
        title: 'Name the branch',
        asksText: true,
        initial: '  topic  ',
        choices: [{ id: 'ok', label: 'Create', primary: true }],
        onAnswer: answered,
      },
    });
    await fireEvent.click([...view.container.querySelectorAll('button')].find(
      (b) => b.textContent?.includes('Create'),
    ) as HTMLButtonElement);
    expect(answered).toHaveBeenCalledWith('ok', 'topic');
  });
});

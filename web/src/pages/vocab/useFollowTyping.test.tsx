import { createEvent, fireEvent, render, screen } from '@testing-library/react';
import { expect, it, vi } from 'vitest';

import { useFollowTyping } from './useFollowTyping';

const WORD = 'develop';

/** The page's side of the typing, as the tests read it. */
const listening = () => ({
  wrong: vi.fn<(key: string) => void>(),
  complete: vi.fn<() => void>(),
  giveUp: vi.fn<() => void>(),
  skip: vi.fn<() => void>(),
  listen: vi.fn<() => void>(),
});

/** The field as a page mounts it, over the word. */
function mount(): ReturnType<typeof listening> {
  const on = listening();
  function Field() {
    const typing = useFollowTyping(WORD, on);
    return <input {...typing.inputProps} />;
  }
  render(<Field />);
  return on;
}

const field = () => screen.getByRole('textbox', { name: '跟着敲这个词' });

/** A keyboard that sends a letter as text put into the field, not as a key. */
const puts = (text: string) => fireEvent.input(field(), { inputType: 'insertText', data: text });

it('takes a letter a keyboard sends as text, and keeps only what was typed rightly in the field', () => {
  mount();

  puts('d');
  expect(field()).toHaveValue('d');

  // Not the next letter: shown so by the page, and not left in the field.
  puts('x');
  expect(field()).toHaveValue('d');
  puts('e');
  expect(field()).toHaveValue('de');
});

it('tells the page of a letter sent as text that was wrong, and of the word typed through', () => {
  const on = mount();

  puts('dx');
  expect(on.wrong).toHaveBeenCalledExactlyOnceWith('x');
  expect(on.complete).not.toHaveBeenCalled();

  puts('evelop');
  expect(field()).toHaveValue(WORD);
  expect(on.complete).toHaveBeenCalledTimes(1);
});

it('reads the word again on Ctrl+P, and on Cmd+P', () => {
  const on = mount();

  const control = createEvent.keyDown(field(), { key: 'p', ctrlKey: true });
  fireEvent(field(), control);
  const command = createEvent.keyDown(field(), { key: 'P', metaKey: true });
  fireEvent(field(), command);

  expect(on.listen).toHaveBeenCalledTimes(2);
  // Either would have printed the page.
  expect(control.defaultPrevented).toBe(true);
  expect(command.defaultPrevented).toBe(true);
});

it('leaves a shortcut alone, whatever key it is held with', () => {
  const on = mount();

  for (const held of [{ ctrlKey: true }, { metaKey: true }, { altKey: true }]) {
    const shortcut = createEvent.keyDown(field(), { key: 'd', ...held });
    fireEvent(field(), shortcut);
    expect(shortcut.defaultPrevented).toBe(false);
  }

  expect(field()).toHaveValue('');
  expect(on.wrong).not.toHaveBeenCalled();
});

it('keeps a word typed through whole when a keyboard says it deleted backwards', () => {
  mount();

  puts(WORD);
  // The browser has taken the last letter off the field itself.
  fireEvent.input(field(), { inputType: 'deleteContentBackward', target: { value: 'develo' } });

  expect(field()).toHaveValue(WORD);
});

it('takes the last letter off when a keyboard says it deleted backwards', () => {
  mount();

  puts('dev');
  // The browser has taken the letter off the field itself.
  fireEvent.input(field(), { inputType: 'deleteContentBackward', target: { value: 'de' } });
  expect(field()).toHaveValue('de');
});

it('leaves the field as it was when something else is done to it', () => {
  mount();

  puts('d');
  // An undo, a drop, a replacement: the browser changed the field, and none of it is a letter typed.
  fireEvent.input(field(), { inputType: 'historyUndo', target: { value: 'dx' } });
  expect(field()).toHaveValue('d');
});

it('waits for a keyboard that composes a word, and takes the word when it is done', () => {
  const on = mount();

  fireEvent.compositionStart(field());
  fireEvent.input(field(), { inputType: 'insertCompositionText', data: 'de' });
  fireEvent.input(field(), { inputType: 'insertCompositionText', data: 'deve' });
  // While the word is being composed nothing is settled: it may still change.
  expect(field()).toHaveValue('');
  expect(on.wrong).not.toHaveBeenCalled();

  fireEvent.compositionEnd(field(), { data: WORD });
  expect(field()).toHaveValue(WORD);
  expect(on.complete).toHaveBeenCalledTimes(1);
});

it('takes a composed word once, though the keyboard tells of it again as text', () => {
  const on = mount();

  fireEvent.compositionStart(field());
  fireEvent.compositionEnd(field(), { data: 'dev' });
  // Some browsers send the word once more, as an ordinary letter put in.
  fireEvent.input(field(), { inputType: 'insertText', data: 'dev', target: { value: 'devdev' } });

  expect(field()).toHaveValue('dev');
  expect(on.wrong).not.toHaveBeenCalled();
  expect(on.complete).not.toHaveBeenCalled();
});

it('leaves Shift+Tab to the browser, as the way back out of the field', () => {
  const on = mount();

  const back = createEvent.keyDown(field(), { key: 'Tab', shiftKey: true });
  fireEvent(field(), back);
  const onward = createEvent.keyDown(field(), { key: 'Tab' });
  fireEvent(field(), onward);

  expect(on.giveUp).toHaveBeenCalledTimes(1);
  expect(back.defaultPrevented).toBe(false);
  expect(onward.defaultPrevented).toBe(true);
});

it('takes Enter and space as keys like any other while the word is still being typed', () => {
  const on = mount();

  fireEvent.keyDown(field(), { key: 'Enter' });
  fireEvent.keyDown(field(), { key: ' ' });

  expect(on.skip).not.toHaveBeenCalled();
  // "develop" has no space in it: that one is a key got wrong.
  expect(on.wrong).toHaveBeenCalledExactlyOnceWith(' ');
});

it('goes on from a word typed through on Enter, and on space', () => {
  const on = mount();
  for (const letter of WORD) fireEvent.keyDown(field(), { key: letter });

  fireEvent.keyDown(field(), { key: 'Enter' });
  fireEvent.keyDown(field(), { key: ' ' });

  expect(on.skip).toHaveBeenCalledTimes(2);
});

it('shows a wrong letter of a composed word to the page', () => {
  const on = mount();

  fireEvent.compositionStart(field());
  fireEvent.compositionEnd(field(), { data: 'dxv' });

  // Up to the wrong letter it was typed rightly. What follows a wrong letter
  // is wrong too, as it would be typed one letter at a time.
  expect(field()).toHaveValue('d');
  expect(on.wrong.mock.calls).toEqual([['x'], ['v']]);
});

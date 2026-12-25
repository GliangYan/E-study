import { expect, it } from 'vitest';

import { wordsOf } from './wordList';

it('takes each line for a word, and drops the lines with nothing in them', () => {
  expect(wordsOf('cancel\n\n  \nrecord\n')).toEqual(['cancel', 'record']);
  expect(wordsOf('')).toEqual([]);
});

it('keeps a phrase on its line whole, with one space between its words', () => {
  expect(wordsOf('ice    cream\nMr.')).toEqual(['ice cream', 'Mr.']);
});

it('writes the apostrophe of a phone’s keyboard as the plain one', () => {
  expect(wordsOf('don’t\nrock ’n’ roll')).toEqual(["don't", "rock 'n' roll"]);
});

it('splits on either kind of line ending', () => {
  expect(wordsOf('a\r\nb\rc\nd')).toEqual(['a', 'b', 'c', 'd']);
});

/**
 * The words in a list pasted into the form of a new dictionary, as the
 * backend keeps them: one a line, runs of spaces made one, the apostrophe of
 * a phone's keyboard the plain one — and the lines with nothing in them left
 * out. A phrase on one line stays one word of the dictionary.
 */

/** The apostrophe keyboards put in (`’`), as the backend writes it: the plain one. */
const CURLY_APOSTROPHE = /\u2019/g;

export function wordsOf(text: string): string[] {
  const words: string[] = [];
  for (const line of text.split(/\r\n|\r|\n/)) {
    const word = line.replace(CURLY_APOSTROPHE, "'").trim().split(/\s+/).join(' ');
    if (word !== '') words.push(word);
  }
  return words;
}

import { render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';

import { Meanings } from './Meanings';

/** What the meaning of the word says, all of it, as one line. */
const said = (): string | null =>
  screen.getByText('取消').closest('.word-meaning')?.textContent ?? null;

describe('the meaning of a word, the way a dictionary writes it', () => {
  it('puts the part of speech, set apart, before the Chinese, and a semicolon between the senses', () => {
    render(
      <Meanings
        meaning={[
          { pos: 'vt.', zh: '取消' },
          { pos: 'vi.', zh: '抵消' },
        ]}
      />,
    );

    expect(said()).toBe('vt. 取消；vi. 抵消');
    // The part of speech is what is set apart: a reader sees it first, as in a dictionary.
    expect(screen.getByText('vt.')).toHaveClass('word-pos');
    expect(screen.getByText('vi.')).toHaveClass('word-pos');
    expect(screen.getByText('取消')).not.toHaveClass('word-pos');
  });

  it('leaves no gap where the part of speech, or the Chinese, is not given', () => {
    render(
      <Meanings
        meaning={[
          { pos: '', zh: '取消' },
          { pos: 'n.', zh: '' },
        ]}
      />,
    );

    expect(said()).toBe('取消；n.');
  });

  it('says nothing of a word whose meaning is not written yet', () => {
    const { container } = render(<Meanings meaning={[]} />);

    expect(container.querySelector('.word-meaning')?.textContent).toBe('');
  });
});

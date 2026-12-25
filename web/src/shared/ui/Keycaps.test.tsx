import { screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';

import { renderWithProviders } from '@/test/render';

import { Keycaps } from './Keycaps';

/** The row of keys, once it is on the page. */
const row = () => screen.getByRole('progressbar', { name: '这一组学了多少' });

/** How each key of the row stands, from the first to the last. */
const keysOfRow = () =>
  Array.from(row().querySelectorAll('[data-key]'), (key) => key.getAttribute('data-key'));

describe('a row of keys, one for each word', () => {
  it('has a key for every word, each saying how that word stands', () => {
    renderWithProviders(
      <Keycaps keys={['done', 'done', 'now', 'todo']} label="这一组学了多少" value={2} max={4} />,
    );

    expect(keysOfRow()).toEqual(['done', 'done', 'now', 'todo']);
    expect(row()).toHaveAttribute('aria-valuenow', '2');
    expect(row()).toHaveAttribute('aria-valuemax', '4');
  });

  it('says how far in words, and nothing of each key: one by one they would say it twice', () => {
    renderWithProviders(
      <Keycaps keys={['done', 'todo']} label="这一组学了多少" value={1} max={2} text="1 / 2" />,
    );

    expect(row()).toHaveAttribute('aria-valuetext', '1 / 2');
    expect(row().querySelectorAll('[aria-hidden="true"]')).toHaveLength(2);
  });

  it('is empty when there is no word to show', () => {
    renderWithProviders(<Keycaps keys={[]} label="这一组学了多少" value={0} max={0} />);

    expect(row()).toBeEmptyDOMElement();
  });
});

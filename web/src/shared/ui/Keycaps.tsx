import './keycaps.css';

/** How a word of the set stands: got right, tried and not got right, on screen, or still to come. */
export type Keycap = 'done' | 'missed' | 'now' | 'todo';

interface KeycapsProps {
  /** One for each word of the set, in the order they come. */
  keys: readonly Keycap[];
  /** What the row is, for whoever hears it rather than sees it. */
  label: string;
  /** How far the set is, on the scale `max` sets. */
  value: number;
  max: number;
  /** How far, put in words — "3 / 12" — where the scale alone would not say it. */
  text?: string;
  /** Smaller keys, for a row that sits in a line rather than over a block. */
  compact?: boolean;
}

/**
 * A set of words as a row of keys, one for each word. Filled for a word that
 * was got right, red for one that was tried and not got right, outlined for
 * the one on screen, hollow for the rest.
 *
 * It is a picture: each key says nothing, and the row itself says how far.
 */
export function Keycaps({ keys, label, value, max, text, compact = false }: KeycapsProps) {
  return (
    <span
      className={compact ? 'keycaps keycaps--compact' : 'keycaps'}
      // Not a `<progress>`: the keys are what is seen, and a progress bar shows nothing inside it.
      // oxlint-disable-next-line jsx-a11y/prefer-tag-over-role
      role="progressbar"
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={max}
      aria-valuenow={value}
      aria-valuetext={text}
    >
      {keys.map((key, at) => (
        <i key={at} className="keycap" data-key={key} aria-hidden="true" />
      ))}
    </span>
  );
}

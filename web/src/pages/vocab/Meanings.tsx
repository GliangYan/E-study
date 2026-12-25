import type { VocabWordList } from '@/shared/api/vocab';

import './meanings.css';

/**
 * What a word means, the way a dictionary prints it: the part of speech set
 * apart — small, in the ink of the pen — and the Chinese after it. Where the
 * part of speech or the Chinese is not given, nothing stands in its place.
 */
export function Meanings({ meaning }: { meaning: VocabWordList['meaning'] }) {
  return (
    <p className="word-meaning">
      {meaning.map((one, at) => (
        <span key={at}>
          {at > 0 ? '；' : null}
          {one.pos ? <i className="word-pos">{one.pos}</i> : null}
          {one.pos && one.zh ? ' ' : null}
          {one.zh}
        </span>
      ))}
    </p>
  );
}

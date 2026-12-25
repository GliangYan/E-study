import { SoundOutlined } from '@ant-design/icons';
import type { VocabWordBrief } from '@/shared/api/vocab';
import type { BrowserSpeech } from '@/shared/speech/useBrowserSpeech';

export function WordExamples({ word, speech }: { word: VocabWordBrief; speech: BrowserSpeech }) {
  const extra = word.extra;
  const sentences = extra?.sentences.length
    ? extra.sentences
    : word.sentence_en
      ? [{ c: word.sentence_en, cn: word.sentence_zh }]
      : [];
  const [first, ...others] = sentences;
  function line(pair: { c: string; cn: string | null | undefined }, index: number) {
    return (
      <div key={index} className="word-example">
        <p className="study-sentence" lang="en">
          {pair.c}
        </p>
        <button
          type="button"
          aria-label={'朗读例句 ' + (index + 1)}
          onClick={() => {
            speech.speak(pair.c, true, undefined, true);
            document.getElementById('study-field')?.focus({ preventScroll: true });
          }}
        >
          <SoundOutlined />
        </button>
        <p className="study-sentence-zh">{pair.cn}</p>
      </div>
    );
  }
  return (
    <div className="word-examples">
      {first && line(first, 0)}
      {others.length > 0 && (
        <details>
          <summary>更多例句 · {others.length}</summary>
          {others.map((pair, i) => line(pair, i + 1))}
        </details>
      )}
      {extra && (
        <div className="word-more">
          {[
            { title: '短语', items: extra.phrases },
            { title: '近义词', items: extra.synonyms },
            { title: '同根词', items: extra.related },
            { title: '词源', items: extra.origins },
          ].map(
            ({ title, items }) =>
              items.length > 0 && (
                <details key={title}>
                  <summary>
                    {title} · {items.length}
                  </summary>
                  {items.map(({ c, cn }, i) => (
                    <p key={i}>
                      <strong>{c}</strong> {cn}
                    </p>
                  ))}
                </details>
              ),
          )}
        </div>
      )}
    </div>
  );
}

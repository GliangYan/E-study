import type { VocabWordBrief } from '@/shared/api/vocab';

const forms: Record<string, string> = {
  p: '过去式',
  d: '过去分词',
  i: '现在分词',
  3: '第三人称单数',
  s: '复数',
  r: '比较级',
  t: '最高级',
  0: '原形',
};
const exams: Record<string, string> = {
  zk: '中考',
  gk: '高考',
  cet4: '四级',
  cet6: '六级',
  ky: '考研',
  toefl: '托福',
  ielts: '雅思',
  gre: 'GRE',
  oxford: '牛津',
};

export function WordNotes({ word }: { word: VocabWordBrief }) {
  const definitions =
    word.definition
      ?.split(/\\n|\r?\n/)
      .map((line) => line.trim())
      .filter(Boolean) ?? [];
  const variants = (word.forms ?? []).filter((form) => forms[form.kind]);
  const tags = (word.exam_tags ?? '').split(/\s+/).filter(Boolean);
  if (!definitions.length && !variants.length && !tags.length && !word.frequency_rank) return null;
  return (
    <div className="study-notes">
      {definitions.length > 0 && (
        <div>
          <span>英释</span>
          <div lang="en">
            {definitions[0]}
            {definitions.length > 1 && (
              <details>
                <summary lang="zh">另有 {definitions.length - 1} 条释义</summary>
                {definitions.slice(1).map((line, i) => (
                  <div key={i}>{line}</div>
                ))}
              </details>
            )}
          </div>
        </div>
      )}
      {variants.length > 0 && (
        <div>
          <span>词形</span>
          <div className="study-variants">
            {variants.map(({ kind, word: variant }, i) => (
              <span key={i}>
                {forms[kind]} <strong lang="en">{variant}</strong>
              </span>
            ))}
          </div>
        </div>
      )}
      {(tags.length > 0 || !!word.frequency_rank) && (
        <div>
          <span>收录</span>
          <div className="study-tags">
            {tags.map((tag) => (
              <span key={tag}>{exams[tag] ?? tag.toUpperCase()}</span>
            ))}
            {word.frequency_rank ? <span>词频排名 {word.frequency_rank}</span> : null}
          </div>
        </div>
      )}
    </div>
  );
}

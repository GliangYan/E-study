import type { VocabCreateDictionaryView, VocabDictionary } from '@/shared/api/vocab';
import type { ReactNode } from 'react';

import { PlusOutlined } from '@ant-design/icons';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { App, Button, Popconfirm, Tag, Typography } from 'antd';
import { useState } from 'react';

import { Can } from '@/auth/Can';
import { VOCAB_DICTIONARIES_KEY } from '@/shared/api/keys';
import { addToMine, deleteDictionary, fetchDictionaries, removeFromMine } from '@/shared/api/vocab';
import { ErrorAlert } from '@/shared/ui/ErrorAlert';
import { Keycaps } from '@/shared/ui/Keycaps';
import { LoadFailure } from '@/shared/ui/LoadFailure';

import { CreateDictionaryModal } from './CreateDictionaryModal';
import { DailyGoalModal } from './DailyGoalModal';
import { DictionaryWordsModal } from './DictionaryWordsModal';
import { useStudyDictionary } from './useStudyDictionary';
import './dictionaries.css';

/** Making a dictionary of one's own, and deleting one, takes more than seeing the catalogue does. */
const MANAGE = 'vocab:dictionary:manage';

/** A dictionary I made myself: it is in my dictionaries alone, and in nobody else's. */
const CUSTOM = 'custom';

/** The built-in dictionaries under the names the catalogue groups them by, in the order it has them. */
function groupedByCategory(dictionaries: VocabDictionary[]): [string, VocabDictionary[]][] {
  const groups = new Map<string, VocabDictionary[]>();
  for (const dictionary of dictionaries) {
    const group = groups.get(dictionary.category) ?? [];
    group.push(dictionary);
    groups.set(dictionary.category, group);
  }
  return Array.from(groups);
}

/**
 * The catalogue of dictionaries and my own: which are mine, which of mine is
 * studied, how many new words a day each holds — and, for whoever may, a
 * dictionary of their own made from a list of words.
 *
 * What is true is the backend's to say. Every change is answered by asking
 * for the catalogue again, and what is said of a change is said of the
 * dictionary it was made to, not of whatever the backend answered with.
 */
export function DictionariesPage() {
  const { message } = App.useApp();
  const queryClient = useQueryClient();
  const catalogue = useQuery({
    queryKey: VOCAB_DICTIONARIES_KEY,
    // A lambda on purpose: TanStack Query calls `queryFn` with its own context
    // as the first argument, which an API function with an optional parameter
    // would take for itself.
    queryFn: ({ signal }) => fetchDictionaries(signal),
  });
  const [failure, setFailure] = useState<{ error: unknown } | null>(null);
  const [creating, setCreating] = useState(false);
  const [goalOf, setGoalOf] = useState<VocabDictionary | null>(null);
  const [listOf, setListOf] = useState<VocabDictionary | null>(null);

  const hearOf = (error: unknown): void => setFailure({ error });
  const changed = (): void => {
    // Which dictionary is current, or how much a day it asks, may have changed
    // under the rest of the vocabulary study: all of it is asked for again
    // when it is next shown.
    void queryClient.invalidateQueries({ queryKey: ['vocab'] });
  };

  const add = useMutation({
    mutationFn: (dictionary: VocabDictionary) => addToMine(dictionary.id),
    onSuccess: (kept) => {
      message.success(
        kept.mine?.is_current
          ? `已把《${kept.name}》加入我的词典，它是当前的词典。`
          : `已把《${kept.name}》加入我的词典。`,
      );
      changed();
    },
    onError: hearOf,
  });

  const study = useStudyDictionary(hearOf);

  const takeOut = useMutation({
    mutationFn: (dictionary: VocabDictionary) => removeFromMine(dictionary.id),
    onSuccess: (_nothing, dictionary) => {
      message.success(
        dictionary.mine?.is_current === true
          ? `已把《${dictionary.name}》移出我的词典，现在没有当前的词典了。`
          : `已把《${dictionary.name}》移出我的词典。`,
      );
      changed();
    },
    onError: hearOf,
  });

  const remove = useMutation({
    mutationFn: (dictionary: VocabDictionary) => deleteDictionary(dictionary.id),
    onSuccess: (_nothing, dictionary) => {
      message.success(`已删除《${dictionary.name}》，学过的记录还在。`);
      changed();
    },
    onError: hearOf,
  });

  /** What is said of taking a dictionary out, before it is done. */
  const saidOfTakingOut = (dictionary: VocabDictionary): string => {
    if (dictionary.source === CUSTOM) return '自己建的词典只在我的词典里，移出就是删掉它。';
    if (dictionary.mine?.is_current === true)
      return '它现在是当前的词典，移出后要再设一本才能学习。';
    return '学过的记录还在，以后再加进来接着学。';
  };

  const mine = catalogue.data?.mine ?? [];
  const builtin = catalogue.data?.builtin ?? [];

  return (
    <main className="page dictionaries">
      <div className="page-heading">
        <Typography.Title level={1}>词典库</Typography.Title>
        <Can code={MANAGE}>
          <Button
            type="primary"
            icon={<PlusOutlined aria-hidden="true" />}
            onClick={() => setCreating(true)}
          >
            新建词典
          </Button>
        </Can>
      </div>
      {failure ? (
        <div className="page-notice">
          <ErrorAlert error={failure.error} onClose={() => setFailure(null)} />
        </div>
      ) : null}
      <LoadFailure of={catalogue} />
      {catalogue.data ? (
        <>
          <section className="dictionary-section" aria-labelledby="dictionaries-mine">
            <Typography.Title level={2} id="dictionaries-mine">
              我的词典
            </Typography.Title>
            {mine.length === 0 ? (
              <p className="dictionary-none">从下方词库挑一本加入，再到“我的词典”点“去学习”。</p>
            ) : (
              <ul
                className="dictionary-list dictionary-list--mine"
                aria-labelledby="dictionaries-mine"
              >
                {mine.map((dictionary) => (
                  <DictionaryRow
                    key={dictionary.id}
                    dictionary={dictionary}
                    onWords={setListOf}
                    marks={
                      <>
                        {dictionary.mine?.is_current === true ? (
                          <span className="dictionary-current">当前</span>
                        ) : null}
                        {dictionary.source === CUSTOM ? <Tag>自建</Tag> : null}
                      </>
                    }
                  >
                    <p className="dictionary-goal">
                      每日目标 {dictionary.mine?.per_day} 个新词
                      <Button
                        type="link"
                        size="small"
                        aria-label="修改每日目标"
                        onClick={() => setGoalOf(dictionary)}
                      >
                        修改
                      </Button>
                    </p>
                    <div className="table-actions">
                      <Button
                        type={dictionary.mine?.is_current ? 'primary' : 'default'}
                        size="small"
                        disabled={study.isPending || add.isPending}
                        onClick={() =>
                          study.mutate({
                            id: dictionary.id,
                            current: dictionary.mine?.is_current === true,
                          })
                        }
                      >
                        去学习
                      </Button>
                      <Popconfirm
                        title={`把《${dictionary.name}》移出我的词典？`}
                        description={saidOfTakingOut(dictionary)}
                        okText="确定"
                        cancelText="取消"
                        okButtonProps={{ danger: true }}
                        onConfirm={() => takeOut.mutate(dictionary)}
                      >
                        <Button type="link" size="small">
                          移出
                        </Button>
                      </Popconfirm>
                      {dictionary.source === CUSTOM ? (
                        <Can code={MANAGE}>
                          <Popconfirm
                            title={`删除《${dictionary.name}》？`}
                            description="学过的记录还在，但词表删掉后找不回来。"
                            okText="确定"
                            cancelText="取消"
                            okButtonProps={{ danger: true }}
                            onConfirm={() => remove.mutate(dictionary)}
                          >
                            <Button type="link" size="small" danger>
                              删除
                            </Button>
                          </Popconfirm>
                        </Can>
                      ) : null}
                    </div>
                  </DictionaryRow>
                ))}
              </ul>
            )}
          </section>

          <section className="dictionary-section" aria-labelledby="dictionaries-catalogue">
            <Typography.Title level={2} id="dictionaries-catalogue">
              词库
            </Typography.Title>
            {groupedByCategory(builtin).map(([category, dictionaries]) => (
              <div key={category} className="dictionary-category">
                <Typography.Title level={3}>{category}</Typography.Title>
                <ul className="dictionary-list" aria-label={category}>
                  {dictionaries.map((dictionary) => (
                    <DictionaryRow key={dictionary.id} dictionary={dictionary} onWords={setListOf}>
                      <div className="table-actions">
                        {dictionary.mine ? (
                          <span className="dictionary-added">已加入</span>
                        ) : (
                          <Button
                            disabled={study.isPending || add.isPending}
                            size="small"
                            loading={add.isPending && add.variables?.id === dictionary.id}
                            onClick={() => add.mutate(dictionary)}
                          >
                            加入我的词典
                          </Button>
                        )}
                      </div>
                    </DictionaryRow>
                  ))}
                </ul>
              </div>
            ))}
          </section>
        </>
      ) : null}

      {creating ? (
        <CreateDictionaryModal
          onClose={() => setCreating(false)}
          onCreated={(made: VocabCreateDictionaryView) => {
            setCreating(false);
            message.success(
              `已创建《${made.dictionary.name}》，共 ${made.dictionary.word_count} 个词。`,
            );
            if (made.created > 0) {
              message.info(`有 ${made.created} 个词词库里没有，仅保存单词，不自动生成释义和例句。`);
            }
            changed();
          }}
        />
      ) : null}
      {goalOf ? (
        <DailyGoalModal
          key={goalOf.id}
          dictionary={goalOf}
          onClose={() => setGoalOf(null)}
          onSaved={(perDay) => {
            // A set already made keeps its size; the next one, today's included, is made by the new goal.
            message.success(`《${goalOf.name}》的每日目标改成 ${perDay}，下一组起生效。`);
            setGoalOf(null);
            changed();
          }}
        />
      ) : null}
      {listOf ? (
        <DictionaryWordsModal key={listOf.id} dictionary={listOf} onClose={() => setListOf(null)} />
      ) : null}
    </main>
  );
}

interface DictionaryRowProps {
  dictionary: VocabDictionary;
  /** What sets this dictionary apart, by its name: that it is current, or one I made. */
  marks?: ReactNode;
  /** Its name is pressed: to see the words of it. */
  onWords: (dictionary: VocabDictionary) => void;
  /** What can be done with it from where it stands. */
  children: ReactNode;
}

function DictionaryRow({ dictionary, marks, onWords, children }: DictionaryRowProps) {
  const { mine, name, description, word_count: total } = dictionary;
  return (
    <li>
      <article className="dictionary-row" aria-label={name} data-current={mine?.is_current}>
        <div>
          <h4 className="dictionary-row-name">
            <button type="button" className="dictionary-name" onClick={() => onWords(dictionary)}>
              {name}
            </button>
            {marks}
          </h4>
          {description ? <p className="dictionary-description">{description}</p> : null}
        </div>
        <div className="dictionary-figures">
          <span>{total} 个词</span>
          {mine ? <span>学过 {mine.learned} 个</span> : null}
          {mine && total > 0 ? <BookKeys name={name} learned={mine.learned} total={total} /> : null}
        </div>
        {children}
      </article>
    </li>
  );
}

/** A book can hold thousands of words. Outline the partial group and count only full groups as done. */
function BookKeys({ name, learned, total }: { name: string; learned: number; total: number }) {
  const count = Math.min(total, 12);
  const filled = (learned * count) / total;
  return (
    <Keycaps
      compact
      label={`${name}学习进度`}
      keys={Array.from({ length: count }, (_, index) =>
        index + 1 <= filled ? 'done' : index < filled ? 'now' : 'todo',
      )}
      value={learned}
      max={total}
      text={`学过 ${learned} 个，共 ${total} 个词`}
    />
  );
}

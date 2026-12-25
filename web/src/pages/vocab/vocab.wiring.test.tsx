import type { AxiosAdapter } from 'axios';

import type { Answer } from '@/test/axios';

import { createEvent, fireEvent, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, expect, it, vi } from 'vitest';

import { http } from '@/shared/api/http';
import { profile } from '@/test/fixtures';
import { renderApp } from '@/test/render';
import { adapterAnswering, envelopeError, envelopeOf } from '@/test/axios';
import type { VocabDictionary, VocabDictionaries } from '@/shared/api/vocab';
import {
  CATALOGUE,
  CET4,
  CET6,
  MY_OWN,
  ofMine,
  vocabDay,
  vocabResult,
  vocabStats,
  vocabStudy,
  wordsFrom,
} from './fixtures.test-data';

// The 12th of December 2026: the tests say what day it is, and so which month opens first.
vi.mock('@/shared/clock', async () => {
  const { default: dayjs } = await import('dayjs');
  return { now: () => dayjs('2026-12-12T10:00:00') };
});

// Nothing in the application is mocked here: only the transport underneath axios.
// The other tests of the page replace the API module whole, which hides a broken
// wire between the page and the request layer; this test is for that wire.
const originalAdapter = http.raw.defaults.adapter;

afterEach(() => {
  http.raw.defaults.adapter = originalAdapter;
});

interface Asked {
  method: string;
  url: string;
  /** What was sent, read back as JSON; `undefined` when nothing was. */
  body: unknown;
  /** What the address asked for after `?`; `undefined` when nothing. */
  params: unknown;
}

/** Whether what the test's backend answered is an answer built whole, to be sent as it is. */
function isAnswer(value: unknown): value is Answer {
  return typeof value === 'function';
}

/**
 * The backend, answering each request from `answer`, and keeping what it was
 * asked. The answers are put in the backend's envelope as its transport would.
 */
function backend(answer: (asked: Asked) => unknown): Asked[] {
  const asked: Asked[] = [];
  const adapter: AxiosAdapter = adapterAnswering((config) => {
    const request: Asked = {
      method: config.method ?? '',
      url: config.url ?? '',
      body: typeof config.data === 'string' ? JSON.parse(config.data) : undefined,
      params: config.params,
    };
    asked.push(request);
    const response = answer(request);
    // An answer built whole is sent as it is; a bare value is put in the
    // envelope. Nothing to answer with is a refusal, as the backend would have sent.
    if (isAnswer(response)) return response(config);
    return response
      ? envelopeOf('OK', 'ok', response, 'req-1')(config)
      : envelopeError(500, 'INTERNAL_ERROR', 'the test had no answer for this', 'req-1')(config);
  });
  http.raw.defaults.adapter = adapter;
  return asked;
}

/** What was sent, read as a record: the test has nothing to say if nothing was. */
function sentRecord(value: unknown): Record<string, unknown> {
  if (typeof value !== 'object' || value === null) throw new Error('nothing was sent');
  return { ...value };
}

const open = () =>
  renderApp('/vocab/study', { user: profile({ permissions: ['vocab:study:view'] }) });

/** How the word on screen is drawn: each letter, and how it stands. */
function drawn(): string[] {
  const word = screen.getByLabelText('要敲的词');
  return Array.from(word.querySelectorAll('[data-letter]'), (letter) => {
    return `${letter.textContent}:${letter.getAttribute('data-letter')}`;
  });
}

it('asks for today’s task when the page opens, and draws its first word', async () => {
  const asked = backend(() => vocabStudy());

  open();

  expect(await screen.findByLabelText('要敲的词')).toBeInTheDocument();
  expect(drawn()).toEqual(['c:next', 'a:todo', 'n:todo', 'c:todo', 'e:todo', 'l:todo']);
  // Opening the page is one request: the task comes with its words.
  expect(asked).toEqual([
    { method: 'get', url: '/vocab/study', body: undefined, params: { smart: true, review: false } },
  ]);
});

it('sends how a word was typed as soon as it is typed through, and shows what is answered', async () => {
  const user = userEvent.setup();
  const asked = backend((request) => (request.method === 'post' ? vocabResult() : vocabStudy()));

  open();
  await screen.findByLabelText('要敲的词');
  expect(screen.getByText('新词 0/3')).toBeInTheDocument();

  await user.keyboard('cancel{Enter}');

  await waitFor(() => expect(asked).toHaveLength(2));
  expect(asked[1]).toMatchObject({ method: 'post', url: '/vocab/tasks/task-1/results' });
  // What is sent is what happened: the word, how many keys were wrong, that it
  // was not given up on, how long it took, and an id of the attempt's own.
  const sent = sentRecord(asked[1]?.body);
  expect(sent).toMatchObject({ word_id: 11, wrong_count: 0, gave_up: false });
  expect(sent.attempt_id).toMatch(/^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/);
  expect(sent.ms_spent).toEqual(expect.any(Number));
  // The numbers at the top are the server's, from its answer.
  expect(await screen.findByText('新词 1/3')).toBeInTheDocument();
});

it('types nothing when something is pasted into the field', async () => {
  const user = userEvent.setup();
  const asked = backend(() => vocabStudy());

  open();
  await user.click(await screen.findByLabelText('跟着敲这个词'));
  await user.paste('cancel');

  // The word is to be typed a letter at a time: a whole one pasted in changes nothing.
  expect(drawn()).toEqual(['c:next', 'a:todo', 'n:todo', 'c:todo', 'e:todo', 'l:todo']);
  expect(screen.getByLabelText('跟着敲这个词')).toHaveValue('');
  expect(asked).toHaveLength(1);
  // By the page's own refusal of it: a browser would otherwise put it in.
  const pasted = createEvent.paste(screen.getByLabelText('跟着敲这个词'));
  fireEvent(screen.getByLabelText('跟着敲这个词'), pasted);
  expect(pasted.defaultPrevented).toBe(true);
});

/** The backend's answer to a deletion: a good one, with nothing in it. */
const nothing: Answer = envelopeOf('OK', 'ok', null, 'req-1');

/** The nine as the catalogue answers them, with what is kept about those that are mine. */
function catalogueWith(...mine: VocabDictionary[]): VocabDictionaries {
  return {
    builtin: CATALOGUE.map((one) => mine.find((kept) => kept.id === one.id) ?? one),
    mine,
  };
}

/** Types a daily goal over the one that stands: the field is cleared first, as a person would select it. */
async function setGoal(
  user: ReturnType<typeof userEvent.setup>,
  opened: HTMLElement,
  goal: string,
) {
  const field = within(opened).getByRole('spinbutton', { name: '每天学几个新词' });
  await user.clear(field);
  await user.type(field, goal);
}

/** The card of a dictionary in a part of the page, by its name. */
const cardOf = (part: string, name: string) =>
  within(screen.getByRole('region', { name: part })).getByRole('article', { name });

/** Opens the page for someone who may see the catalogue and make their own; it is there when this resolves. */
async function openCatalogue() {
  renderApp('/vocab/dictionaries', {
    user: profile({ permissions: ['vocab:dictionary:view', 'vocab:dictionary:manage'] }),
  });
  await screen.findByRole('region', { name: '词库' });
}

it('asks for the catalogue when the page opens, and for nothing else', async () => {
  const asked = backend(() => catalogueWith());

  await openCatalogue();
  await screen.findByRole('region', { name: '词库' });

  expect(asked).toEqual([{ method: 'get', url: '/vocab/dictionaries', body: undefined }]);
});

it('sends adding one and taking one out to the address of that one dictionary', async () => {
  const user = userEvent.setup();
  let mine: VocabDictionary[] = [ofMine(CET4, { is_current: true })];
  const asked = backend((request) => {
    if (request.url === '/vocab/dictionaries' && request.method === 'get') {
      return catalogueWith(...mine);
    }
    const ofCet6 = `/vocab/dictionaries/${CET6.id}/mine`;
    if (request.url === ofCet6 && request.method === 'post') {
      mine = [...mine, ofMine(CET6)];
      return ofMine(CET6);
    }
    if (request.url === ofCet6 && request.method === 'delete') {
      mine = mine.filter((one) => one.id !== CET6.id);
      return nothing;
    }
    return null;
  });
  await openCatalogue();
  await user.click(
    await within(cardOf('词库', '大学英语六级')).findByRole('button', { name: '加入我的词典' }),
  );
  await screen.findByText('已把《大学英语六级》加入我的词典。');

  await user.click(
    await within(cardOf('我的词典', '大学英语六级')).findByRole('button', { name: '移出' }),
  );
  await user.click(await screen.findByRole('button', { name: '确定' }));
  await screen.findByText('已把《大学英语六级》移出我的词典。');

  // Adding says nothing of how many a day: the backend's own number stands.
  expect(asked.filter((request) => request.url.endsWith('/mine'))).toEqual([
    { method: 'post', url: `/vocab/dictionaries/${CET6.id}/mine`, body: {}, params: undefined },
    {
      method: 'delete',
      url: `/vocab/dictionaries/${CET6.id}/mine`,
      body: undefined,
      params: undefined,
    },
  ]);
  // Asked for again after each change, to show what is true now.
  expect(asked.filter((request) => request.url === '/vocab/dictionaries')).toHaveLength(3);
});

it('sends making one current and changing the daily goal as they are asked', async () => {
  const user = userEvent.setup();
  let kept: VocabDictionary[] = [ofMine(CET4, { is_current: true }), ofMine(CET6, { per_day: 20 })];
  const asked = backend((request) => {
    if (request.url === '/vocab/dictionaries' && request.method === 'get') {
      return catalogueWith(...kept);
    }
    const ofCet6 = `/vocab/dictionaries/${CET6.id}/mine`;
    const ofCet4 = `/vocab/dictionaries/${CET4.id}/mine`;
    if (request.url === ofCet6 && request.method === 'patch') {
      kept = [ofMine(CET4), ofMine(CET6, { is_current: true })];
      return kept[1];
    }
    if (request.url === ofCet4 && request.method === 'patch') {
      kept = [
        ofMine(CET4, { per_day: sentNumber(request.body, 'per_day') ?? 20 }),
        kept[1] ?? CET6,
      ];
      return kept[0] ?? null;
    }
    return null;
  });
  await openCatalogue();
  await user.click(
    await within(cardOf('我的词典', '大学英语四级')).findByRole('button', {
      name: '修改每日目标',
    }),
  );
  const goal = await screen.findByRole('dialog');
  await setGoal(user, goal, '30');
  await user.click(within(goal).getByRole('button', { name: '保存' }));
  await screen.findByText('《大学英语四级》的每日目标改成 30，下一组起生效。');

  await user.click(
    await within(cardOf('我的词典', '大学英语六级')).findByRole('button', { name: '去学习' }),
  );
  await screen.findByText('已把《大学英语六级》设为当前词典。');

  // Only what was asked of: nothing is said of the goal when the current one is changed.
  expect(asked.filter((request) => request.method === 'patch')).toEqual([
    {
      method: 'patch',
      url: `/vocab/dictionaries/${CET4.id}/mine`,
      body: { per_day: 30 },
      params: undefined,
    },
    {
      method: 'patch',
      url: `/vocab/dictionaries/${CET6.id}/mine`,
      body: { make_current: true },
      params: undefined,
    },
  ]);
});

it('sends a pasted list one word a line, and deletes a dictionary of its own by its own address', async () => {
  const user = userEvent.setup();
  let mine: VocabDictionary[] = [];
  const asked = backend((request) => {
    if (request.url === '/vocab/dictionaries' && request.method === 'get') {
      return catalogueWith(...mine);
    }
    if (request.url === '/vocab/dictionaries' && request.method === 'post') {
      const made = { ...MY_OWN, word_count: 3 };
      mine = [made];
      return { dictionary: made, matched: 2, created: 1, duplicates: 0 };
    }
    if (request.url === `/vocab/dictionaries/${MY_OWN.id}` && request.method === 'delete') {
      mine = [];
      return nothing;
    }
    return null;
  });
  await openCatalogue();
  await user.click(await screen.findByRole('button', { name: '新建词典' }));
  const form = await screen.findByRole('dialog');
  await user.type(within(form).getByRole('textbox', { name: '名字' }), '我自己整理的词');
  fireEvent.change(within(form).getByRole('textbox', { name: '单词表' }), {
    target: { value: 'cancel\nice cream\ndon’t' },
  });
  await user.click(within(form).getByRole('button', { name: '创建' }));
  await screen.findByText('已创建《我自己整理的词》，共 3 个词。');
  expect(
    screen.getByText('有 1 个词词库里没有，仅保存单词，不自动生成释义和例句。'),
  ).toBeInTheDocument();

  await user.click(
    await within(cardOf('我的词典', '我自己整理的词')).findByRole('button', { name: '删除' }),
  );
  await user.click(await screen.findByRole('button', { name: '确定' }));
  await screen.findByText('已删除《我自己整理的词》，学过的记录还在。');

  expect(asked.filter((request) => request.method !== 'get')).toEqual([
    {
      method: 'post',
      url: '/vocab/dictionaries',
      body: {
        name: '我自己整理的词',
        description: undefined,
        words: ['cancel', 'ice cream', "don't"],
      },
      params: undefined,
    },
    {
      method: 'delete',
      url: `/vocab/dictionaries/${MY_OWN.id}`,
      body: undefined,
      params: undefined,
    },
  ]);
});

it('asks for a page of a dictionary’s words with the page in the address', async () => {
  const user = userEvent.setup();
  const asked = backend((request) => {
    if (request.url === '/vocab/dictionaries') return catalogueWith();
    if (request.url === `/vocab/dictionaries/${CET6.id}/words`) {
      const page = Number(sentRecord(request.params).page);
      return wordsFrom(page === 1 ? 1 : 21, page === 1 ? 20 : 1, 45, page);
    }
    return null;
  });
  await openCatalogue();
  await user.click(
    await within(cardOf('词库', '大学英语六级')).findByRole('button', { name: '大学英语六级' }),
  );
  const list = await screen.findByRole('dialog');
  await within(list).findByText('word1');
  await user.click(within(list).getByRole('button', { name: '页 2' }));
  await within(list).findByText('word21');

  expect(asked.filter((request) => request.url.endsWith('/words'))).toEqual([
    {
      method: 'get',
      url: `/vocab/dictionaries/${CET6.id}/words`,
      body: undefined,
      params: { page: 1, page_size: 20 },
    },
    {
      method: 'get',
      url: `/vocab/dictionaries/${CET6.id}/words`,
      body: undefined,
      params: { page: 2, page_size: 20 },
    },
  ]);
});

/** A field of what was sent, when it was a number. */
function sentNumber(body: unknown, field: string): number | undefined {
  const value = sentRecord(body)[field];
  return typeof value === 'number' ? value : undefined;
}

it('asks for the statistics and for the days of the month, the month in the address', async () => {
  const user = userEvent.setup();
  const asked = backend((request) => {
    if (request.url === '/vocab/stats') return vocabStats();
    if (request.url === '/vocab/stats/days') {
      // December has a day studied; November, when it is turned to, has none.
      return sentRecord(request.params).from === '2026-12-01'
        ? [vocabDay('2026-12-08', { study_ms: 45 * 60_000 })]
        : [];
    }
    // A day asked for by its date: nothing was done in it.
    if (request.url.startsWith('/vocab/stats/days/')) return [];
    return null;
  });

  renderApp('/vocab/stats', { user: profile({ permissions: ['vocab:stats:view'] }) });
  const calendar = await screen.findByRole('region', { name: '月历' });
  await within(calendar).findByRole('button', { name: '12 月 8 日，45 分' });

  expect(asked.filter((request) => request.url.startsWith('/vocab/stats'))).toEqual([
    { method: 'get', url: '/vocab/stats', body: undefined, params: undefined },
    {
      method: 'get',
      url: '/vocab/stats/days',
      body: undefined,
      params: { from: '2026-12-01', to: '2026-12-31' },
    },
  ]);

  // A day is asked for by its date, in the address.
  await user.click(within(calendar).getByRole('button', { name: '12 月 4 日' }));
  await screen.findByText('这一天没有学习记录。');
  expect(asked.at(-1)).toEqual({
    method: 'get',
    url: '/vocab/stats/days/2026-12-04',
    body: undefined,
    params: undefined,
  });

  // So is another month, by its first and its last day.
  await user.click(screen.getByRole('button', { name: '上一个月' }));
  await screen.findByRole('heading', { level: 3, name: '2026 年 11 月' });
  await waitFor(() =>
    expect(asked.at(-1)).toEqual({
      method: 'get',
      url: '/vocab/stats/days',
      body: undefined,
      params: { from: '2026-11-01', to: '2026-11-30' },
    }),
  );
});

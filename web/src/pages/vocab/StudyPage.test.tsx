import { act, fireEvent, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';

import * as api from '@/shared/api/vocab';
import { QUERY_DEFAULTS } from '@/app/queryDefaults';
import { ApiError } from '@/shared/api/envelope';
import { fetchBackendHealth } from '@/shared/api/health';
import { profile } from '@/test/fixtures';
import { createTestQueryClient, renderApp } from '@/test/render';
import {
  BRIGHT,
  RECORD,
  vocabOverview,
  vocabResult,
  vocabStudy,
  vocabTask,
  vocabWord,
  wordsFrom,
} from './fixtures.test-data';

vi.mock('@/shared/api/health');
vi.mock('@/shared/api/vocab', async (original) => ({
  ...(await original<typeof api>()),
  fetchDictionaryWords: vi.fn<typeof api.fetchDictionaryWords>(),
  fetchStudy: vi.fn<typeof api.fetchStudy>(),
  fetchWord: vi.fn<typeof api.fetchWord>(),
  postResult: vi.fn<typeof api.postResult>(),
  fetchVocabOverview: vi.fn<typeof api.fetchVocabOverview>(),
}));

// The sounds are heard by nobody in a test: what is asked of them is read instead.
const { correctSound, wrongSound } = vi.hoisted(() => ({
  correctSound: vi.fn<() => void>(),
  wrongSound: vi.fn<() => void>(),
}));

vi.mock('./sounds', () => ({
  createSounds: () => ({ wrong: wrongSound, correct: correctSound }),
}));

const speak = vi.fn<(utterance: SpeechSynthesisUtterance) => void>();
const cancel = vi.fn<() => void>();

/** What the browser is told to say: a stand-in for the utterances it is given. */
const said: FakeUtterance[] = [];
class FakeUtterance {
  text: string;
  lang = '';
  voice: SpeechSynthesisVoice | null = null;
  rate = 1;
  onend: (() => void) | null = null;
  onerror: (() => void) | null = null;
  constructor(text: string) {
    this.text = text;
    said.push(this);
  }
}

/** The browser's speech synthesis, listing the voices it is given. */
class FakeSynthesis extends EventTarget {
  pending = false;
  speaking = false;
  paused = false;
  onvoiceschanged: (() => void) | null = null;
  speak = speak;
  cancel = cancel;
  resume = vi.fn<() => void>();
  pause = vi.fn<() => void>();
  listed: SpeechSynthesisVoice[];

  constructor(listed: SpeechSynthesisVoice[]) {
    super();
    this.listed = listed;
  }

  getVoices = (): SpeechSynthesisVoice[] => this.listed;
}

function voice(name: string, lang: string): SpeechSynthesisVoice {
  return { voiceURI: name, name, lang, default: false, localService: true };
}

/** A browser with these English voices — or, for `null`, one with no speech at all. */
function aBrowserWith(voices: SpeechSynthesisVoice[] | null = []): void {
  if (voices === null) return;
  vi.stubGlobal('speechSynthesis', new FakeSynthesis(voices));
  vi.stubGlobal('SpeechSynthesisUtterance', FakeUtterance);
}

type User = ReturnType<typeof userEvent.setup>;

const open = () =>
  renderApp('/vocab/study', { user: profile({ permissions: ['vocab:study:view'] }) });

/** The field that takes the keys, once the page has its word. */
const theField = () => screen.findByLabelText('跟着敲这个词');

/** How the word on screen is drawn: each letter, and how it stands. */
function drawn(): string[] {
  const word = screen.getByLabelText('要敲的词');
  return Array.from(word.querySelectorAll('[data-letter]'), (letter) => {
    return `${letter.textContent}:${letter.getAttribute('data-letter')}`;
  });
}

/** A word of which `typed` letters are typed: how it is drawn. */
const wordDrawn = (headword: string, typed = '') =>
  Array.from(headword).map((letter, at) => {
    const state = at < typed.length ? 'done' : at === typed.length ? 'next' : 'todo';
    return `${letter}:${state}`;
  });

/** Types the word on screen through, and goes on to the next at once. */
async function typeThrough(user: User, word: string): Promise<void> {
  await user.keyboard(`${word}{Enter}`);
}

/** Waits for `headword` to be the word on screen, with nothing typed. */
function wordComes(headword: string): Promise<void> {
  return waitFor(() => expect(drawn()).toEqual(wordDrawn(headword)), { timeout: 3000 });
}

/** The last result the page sent. */
function lastResult() {
  const call = vi.mocked(api.postResult).mock.calls.at(-1);
  if (!call) throw new Error('no result was sent');
  return call[1];
}

beforeEach(() => {
  vi.clearAllMocks();
  said.length = 0;
  // How the word is read aloud is kept by the browser, from one page to the next.
  window.localStorage.clear();
  aBrowserWith();
  vi.mocked(api.fetchStudy).mockResolvedValue(vocabStudy());
  // The server's own way with a result: it is passed unless given up on, or wrong three times.
  vi.mocked(api.postResult).mockImplementation(async (_taskId, body) => ({
    task: vocabTask({ done: 1, remaining: 2, wrong: body.gave_up ? 3 : body.wrong_count }),
    passed: !body.gave_up && body.wrong_count < 3,
    quality: 5,
    due_date: '2026-12-13',
  }));
});

afterEach(() => {
  vi.unstubAllGlobals();
});

it('requires the permission to study', async () => {
  renderApp('/vocab/study', { user: profile({ permissions: [] }) });

  expect(await screen.findByText(/没有权限/)).toBeInTheDocument();
  expect(api.fetchStudy).not.toHaveBeenCalled();
});

it('shows the word with its meaning and its sentence, and reads it aloud', async () => {
  aBrowserWith([voice('Google US English', 'en-US')]);

  open();
  await screen.findByLabelText('要敲的词');

  expect(drawn()).toEqual(wordDrawn('cancel'));
  expect(screen.getByText('ˈkæns(ə)l')).toBeInTheDocument();
  // The part of speech is set apart, so the meaning is read as one line.
  expect(screen.getByText('取消').closest('.word-meaning')).toHaveTextContent('vt. 取消');
  expect(screen.getByText('The customer called to cancel the order.')).toBeInTheDocument();
  expect(screen.getByText('顾客打电话来取消了订单。')).toBeInTheDocument();
  // A word is read once as it appears.
  expect(said.map((one) => one.text)).toEqual(['cancel']);
});

it('tells the stylesheet how long the longest word is, so that a long one is made smaller', async () => {
  vi.mocked(api.fetchStudy).mockResolvedValue(
    vocabStudy({ queue: [vocabWord({ headword: 'ice cream' })] }),
  );
  open();
  await theField();

  // Of "ice cream", "cream": the two go on separate lines if there is no room for both.
  expect(screen.getByLabelText('要敲的词')).toHaveStyle({ '--study-longest': '5' });
});

it('takes keys only while its field has the keyboard, and says where to click', async () => {
  const user = userEvent.setup();
  open();
  await theField();

  // Looked away from: the word says what to do, and keys go wherever they went.
  await user.click(screen.getByRole('main', { name: '单词学习' }));
  expect(screen.getByText('点这里开始敲')).toBeInTheDocument();
  await user.keyboard('c');
  expect(drawn()).toEqual(wordDrawn('cancel'));

  await user.click(screen.getByText('点这里开始敲'));

  expect(screen.queryByText('点这里开始敲')).not.toBeInTheDocument();
  await user.keyboard('c');
  expect(drawn()).toEqual(wordDrawn('cancel', 'c'));
});

it('turns a typed letter to ink and a wrong one red, and counts the wrong one', async () => {
  const user = userEvent.setup();
  open();
  await theField();

  await user.keyboard('c');
  expect(drawn()).toEqual(wordDrawn('cancel', 'c'));

  // The wrong key is shown red where it fell, and types nothing.
  await user.keyboard('x');
  expect(drawn()).toEqual(['c:done', 'x:wrong', 'a:next', 'n:todo', 'c:todo', 'e:todo', 'l:todo']);
  await waitFor(() => expect(screen.queryByText('x')).not.toBeInTheDocument(), {
    timeout: 1000,
  });

  // It is gone when the right letter comes, and the wrong one is counted.
  await user.keyboard('x');
  await user.keyboard('ancel');
  expect(drawn()).toEqual(wordDrawn('cancel', 'cancel'));
  await waitFor(() => expect(api.postResult).toHaveBeenCalledTimes(1));
  expect(lastResult()).toMatchObject({ word_id: 11, wrong_count: 2, gave_up: false });
});

it('takes the last letter off on backspace', async () => {
  const user = userEvent.setup();
  open();
  await theField();

  await user.keyboard('can{Backspace}');
  expect(drawn()).toEqual(wordDrawn('cancel', 'ca'));

  // Nothing is below the beginning.
  await user.keyboard('{Backspace}{Backspace}{Backspace}');
  expect(drawn()).toEqual(wordDrawn('cancel'));
});

it('shows the numbers the server answers with, and only those', async () => {
  const user = userEvent.setup();
  vi.mocked(api.postResult).mockResolvedValue(
    vocabResult({
      task: vocabTask({ new_total: 20, new_done: 3, done: 3, wrong: 2, remaining: 4 }),
    }),
  );
  open();
  await theField();
  expect(screen.getByText('新词 0/3')).toBeInTheDocument();
  expect(screen.getByText('错误 0')).toBeInTheDocument();

  await typeThrough(user, 'cancel');

  expect(await screen.findByText('新词 3/20')).toBeInTheDocument();
  expect(screen.getByText('错误 2')).toBeInTheDocument();
  expect(screen.getByText('剩余 4 个')).toBeInTheDocument();
});

it('goes on to the next word by itself when one is typed through', async () => {
  const user = userEvent.setup();
  open();
  await theField();

  await user.keyboard('cancel');

  expect(await screen.findByText('敲对了')).toBeInTheDocument();
  // The result is sent at once, while the word is still on screen.
  await waitFor(() => expect(api.postResult).toHaveBeenCalledTimes(1));
  expect(drawn()).toEqual(wordDrawn('cancel', 'cancel'));
  expect(vi.mocked(api.postResult).mock.calls[0]?.[0]).toBe('task-1');
  const sent = lastResult();
  expect(sent).toMatchObject({ word_id: 11, gave_up: false, wrong_count: 0 });
  // An id of this attempt's own, and how long the word took.
  expect(sent.attempt_id).toMatch(/^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/);
  expect(sent.ms_spent).toEqual(expect.any(Number));

  // A moment later the next word comes by itself, and is read as it appears.
  await wordComes('record');
  expect(said.map((one) => one.text)).toEqual(['cancel', 'record']);
});

it('goes on at once when Enter is pressed after a word is typed through', async () => {
  const user = userEvent.setup();
  open();
  await theField();

  await typeThrough(user, 'cancel');

  await waitFor(() => expect(drawn()).toEqual(wordDrawn('record')), { timeout: 1000 });
});

it('moves a word given up on to the end of the group, and shows it whole for a moment', async () => {
  const user = userEvent.setup();
  open();
  await theField();

  await user.click(screen.getByRole('button', { name: '不认识' }));

  // The whole word is shown and said of, and the server is told at once.
  expect(drawn()).toEqual(Array.from('cancel', (letter) => `${letter}:done`));
  expect(screen.getByText(/记 3 次错误/)).toBeInTheDocument();
  await waitFor(() => expect(api.postResult).toHaveBeenCalledTimes(1));
  expect(lastResult()).toMatchObject({ word_id: 11, gave_up: true });

  // The word stays to be looked at, but Enter goes on at once: the keyboard stayed on it.
  await user.keyboard('{Enter}');
  await waitFor(() => expect(drawn()).toEqual(wordDrawn('record')), { timeout: 700 });

  // The two others are typed through; then the word comes round once more.
  await typeThrough(user, 'record');
  await wordComes('bright');
  await typeThrough(user, 'bright');
  await wordComes('cancel');
  expect(screen.getByText('再练一遍')).toBeInTheDocument();

  await typeThrough(user, 'cancel');

  // Got right the second time, and the group is over. It went wrong all the
  // same, so it is a word to type again — though not one left unlearned.
  const summary = await screen.findByRole('region', { name: '这一组的总结' });
  expect(summary).toBeInTheDocument();
  expect(screen.getByRole('button', { name: '再敲一遍敲错过的词' })).toBeInTheDocument();
  expect(screen.queryByText(/没记住/)).not.toBeInTheDocument();
  // Given up on, then got right: not once right.
  expect(summary).toHaveTextContent('一次敲对 2 / 3（67%）');
});

it('says which word of the group is on screen', async () => {
  const user = userEvent.setup();
  open();
  await theField();
  const heading = () => screen.getByRole('heading', { level: 1 });

  expect(heading()).toHaveTextContent('第 1 / 3 个');
  await typeThrough(user, 'cancel');
  await wordComes('record');
  expect(heading()).toHaveTextContent('第 2 / 3 个');
  await typeThrough(user, 'record');
  await wordComes('bright');
  expect(heading()).toHaveTextContent('第 3 / 3 个');
});

it('shows the set as a row of keys: the word on screen outlined, one got right filled, one missed red', async () => {
  const user = userEvent.setup();
  vi.mocked(api.fetchStudy).mockResolvedValue(
    vocabStudy({
      task: vocabTask({ new_total: 4, remaining: 4 }),
      queue: [
        vocabWord(),
        RECORD,
        BRIGHT,
        vocabWord({
          word_id: 14,
          headword: 'dawn',
          phonetic: 'dɔːn',
          meaning: [{ pos: 'n.', zh: '黎明' }],
        }),
      ],
    }),
  );
  open();
  await theField();
  const keys = () =>
    Array.from(
      screen.getByRole('progressbar', { name: '这一组的进度' }).querySelectorAll('[data-key]'),
      (key) => key.getAttribute('data-key'),
    );

  expect(keys()).toEqual(['now', 'todo', 'todo', 'todo']);
  // Nothing above the heading in English: the page says what it is where it is.
  expect(screen.queryByText(/E STUDY/)).toBeNull();

  await typeThrough(user, 'cancel');
  await wordComes('record');
  expect(keys()).toEqual(['done', 'now', 'todo', 'todo']);

  await user.click(screen.getByRole('button', { name: '不认识' }));
  await user.keyboard('{Enter}');
  await wordComes('bright');
  expect(keys()).toEqual(['done', 'missed', 'now', 'todo']);
});

it('reads the word again from an icon of the set, not a note sign out of the text', async () => {
  open();
  await theField();
  const again = screen.getByRole('button', { name: '再听一遍' });

  expect(again).toHaveTextContent(/^再听一遍$/);
  expect(again.querySelector('[role="img"]')).toHaveAttribute('aria-label', 'sound');
  expect(again.querySelector('[role="img"]')).toHaveAttribute('aria-hidden', 'true');
});

it('takes up a task left unfinished where it was left: the words tried and not passed come last', async () => {
  const user = userEvent.setup();
  vi.mocked(api.fetchStudy).mockResolvedValue(
    vocabStudy({
      task: vocabTask({ done: 1, remaining: 2 }),
      // "record" was passed in an earlier sitting, and is left out; "cancel" was tried there and not got right.
      queue: [BRIGHT, vocabWord({ kind: 'relearn' })],
    }),
  );
  open();
  await theField();

  expect(drawn()).toEqual(wordDrawn('bright'));
  expect(screen.getByRole('heading', { level: 1 })).toHaveTextContent('第 3 / 3 个');

  await typeThrough(user, 'bright');
  await wordComes('cancel');
  // On its second go in the task, though this page saw nothing of the first.
  expect(screen.getByText('再练一遍')).toBeInTheDocument();
  await user.click(screen.getByRole('button', { name: '不认识' }));

  // Not got right twice in one task: the next task brings it back, not this page.
  expect(await screen.findByRole('region', { name: '这一组的总结' })).toBeInTheDocument();
  expect(screen.getByText('有 1 个词没记住，下一次学习时会再出现。')).toBeInTheDocument();
});

it('keeps a word that was not got right on screen longer than one that was', async () => {
  const user = userEvent.setup();
  open();
  await theField();

  await typeThrough(user, 'cancel');
  // Typed through, and gone past after a moment: the next word comes in little more than half a second.
  await waitFor(() => expect(drawn()).toEqual(wordDrawn('record')), { timeout: 1200 });

  await user.click(screen.getByRole('button', { name: '不认识' }));
  // Given up on: the whole word stays to be looked at, for two seconds.
  await new Promise((resolve) => setTimeout(resolve, 900));
  expect(drawn()).toEqual(wordDrawn('record', 'record'));
  await waitFor(() => expect(drawn()).toEqual(wordDrawn('bright')), { timeout: 2500 });
});

it('keeps the wrong count of one word within what the server takes', async () => {
  open();
  const field = await theField();

  // A key leaned on: more wrong keys than the server will hear of.
  for (let at = 0; at < 300; at += 1) fireEvent.keyDown(field, { key: 'x' });
  for (const letter of 'cancel') fireEvent.keyDown(field, { key: letter });

  await waitFor(() => expect(api.postResult).toHaveBeenCalledTimes(1));
  expect(lastResult()).toMatchObject({ wrong_count: 255, gave_up: false });
});

it('makes a sound for a wrong key, and another for a word typed through', async () => {
  const user = userEvent.setup();
  open();
  await theField();

  await user.keyboard('xcancel');

  await waitFor(() => expect(api.postResult).toHaveBeenCalledTimes(1));
  expect(wrongSound).toHaveBeenCalledTimes(1);
  expect(correctSound).toHaveBeenCalledTimes(1);

  // Typed through with three wrong keys: not got right, and nothing to ring about.
  await user.keyboard('{Enter}');
  await wordComes('record');
  await user.keyboard('xxxrecord');
  await waitFor(() => expect(api.postResult).toHaveBeenCalledTimes(2));
  expect(wrongSound).toHaveBeenCalledTimes(4);
  expect(correctSound).toHaveBeenCalledTimes(1);
});

it('counts in the summary a word typed wrong both times as not got right', async () => {
  const user = userEvent.setup();
  open();
  await theField();

  await user.keyboard('xxxcancel{Enter}');
  await wordComes('record');
  await typeThrough(user, 'record');
  await wordComes('bright');
  await typeThrough(user, 'bright');
  await wordComes('cancel');
  await user.keyboard('xxxcancel{Enter}');

  const summary = await screen.findByRole('region', { name: '这一组的总结' });
  expect(within(summary).getByText('有 1 个词没记住，下一次学习时会再出现。')).toBeInTheDocument();
  // Typed through twice, and right neither time.
  expect(summary).toHaveTextContent('一次敲对 2 / 3（67%）');
});

it('counts in the summary the words typed before the page was opened again', async () => {
  const user = userEvent.setup();
  // The page was opened again with two of the set typed already. It saw
  // nothing of how they went: the server says.
  vi.mocked(api.fetchStudy).mockResolvedValue(
    vocabStudy({
      tried: [
        { word_id: 21, clean: true },
        { word_id: 22, clean: false },
      ],
    }),
  );
  open();
  await theField();
  await typeThrough(user, 'cancel');
  await wordComes('record');
  await typeThrough(user, 'record');
  await wordComes('bright');
  // One wrong key in this one.
  await user.keyboard('xbright{Enter}');

  const summary = await screen.findByRole('region', { name: '这一组的总结' });
  // Five words in all: one typed right the first time before, two now.
  expect(summary).toHaveTextContent('一次敲对 3 / 5（60%）');
});

it('counts a word typed right on its second go as not typed right the first time', async () => {
  const user = userEvent.setup();
  // `cancel` was given up on before the page was opened again: it comes last, on its second go.
  vi.mocked(api.fetchStudy).mockResolvedValue(
    vocabStudy({
      queue: [vocabWord({ kind: 'relearn' }), RECORD, BRIGHT],
      tried: [{ word_id: 11, clean: false }],
    }),
  );
  open();
  await theField();
  await wordComes('record');
  await typeThrough(user, 'record');
  await wordComes('bright');
  await typeThrough(user, 'bright');
  await wordComes('cancel');
  await typeThrough(user, 'cancel');

  const summary = await screen.findByRole('region', { name: '这一组的总结' });
  // All three are got right by now; two of them the first time.
  expect(summary).toHaveTextContent('一次敲对 2 / 3（67%）');
});

it('gives a word up from the keyboard, with Tab', async () => {
  const user = userEvent.setup();
  open();
  await theField();

  await user.keyboard('{Tab}');

  await waitFor(() => expect(api.postResult).toHaveBeenCalledTimes(1));
  expect(lastResult()).toMatchObject({ word_id: 11, gave_up: true });
  expect(drawn()).toEqual(Array.from('cancel', (letter) => `${letter}:done`));
});

it('leaves to the next task a word that was not got right the second time', async () => {
  const user = userEvent.setup();
  open();
  await theField();

  await user.click(screen.getByRole('button', { name: '不认识' }));
  await user.keyboard('{Enter}');
  await wordComes('record');
  await typeThrough(user, 'record');
  await wordComes('bright');
  await typeThrough(user, 'bright');
  await wordComes('cancel');

  // Given up on again: not a third time in this group.
  await user.click(screen.getByRole('button', { name: '不认识' }));

  const summary = await screen.findByRole('region', { name: '这一组的总结' });
  expect(within(summary).getByText('有 1 个词没记住，下一次学习时会再出现。')).toBeInTheDocument();
});

it('counts a word typed through with three wrong keys as not got right', async () => {
  const user = userEvent.setup();
  open();
  await theField();

  await user.keyboard('xxxcancel');

  // Told of at once, as the three wrong keys it was.
  await waitFor(() => expect(api.postResult).toHaveBeenCalledTimes(1));
  expect(lastResult()).toMatchObject({ wrong_count: 3, gave_up: false });
  expect(screen.getByText(/错了 3 次/)).toBeInTheDocument();
  await user.keyboard('{Enter}');
  await wordComes('record');
});

it('counts a wrong key that came in the same batch as the letters that typed the word through', async () => {
  open();
  // A keyboard that puts a whole word in at once, as one on a phone does.
  fireEvent.input(await theField(), { inputType: 'insertText', data: 'xcancel' });

  expect(drawn()).toEqual(wordDrawn('cancel', 'cancel'));
  await waitFor(() => expect(api.postResult).toHaveBeenCalledTimes(1));
  expect(lastResult()).toMatchObject({ wrong_count: 1, gave_up: false });
});

it('does not set a word apart as on its second go when it is typed once more for practice', async () => {
  const user = userEvent.setup();
  open();
  await theField();

  // Given up on, and then got right the second time, with one wrong key.
  await user.click(screen.getByRole('button', { name: '不认识' }));
  await user.keyboard('{Enter}');
  await wordComes('record');
  await typeThrough(user, 'record');
  await wordComes('bright');
  await typeThrough(user, 'bright');
  await wordComes('cancel');
  expect(screen.getByText('再练一遍')).toBeInTheDocument();
  await user.keyboard('xcancel{Enter}');

  const summary = await screen.findByRole('region', { name: '这一组的总结' });
  await user.click(within(summary).getByRole('button', { name: '再敲一遍敲错过的词' }));

  // Every word there is typed once more: none of them is set apart.
  await waitFor(() => expect(drawn()).toEqual(wordDrawn('cancel')), { timeout: 1000 });
  expect(screen.queryByText('再练一遍')).not.toBeInTheDocument();
});

it('lists in the summary what the group came to', async () => {
  const user = userEvent.setup();
  vi.mocked(api.postResult).mockResolvedValue(
    vocabResult({
      task: vocabTask({
        new_done: 3,
        done: 3,
        wrong: 2,
        remaining: 0,
        study_ms: 75_000,
        finished: true,
      }),
    }),
  );
  open();
  await theField();

  // The first word with one wrong key; the others clean.
  await user.keyboard('xcancel{Enter}');
  await waitFor(() => expect(drawn()).toEqual(wordDrawn('record')), { timeout: 1000 });
  await typeThrough(user, 'record');
  await waitFor(() => expect(drawn()).toEqual(wordDrawn('bright')), { timeout: 1000 });
  await typeThrough(user, 'bright');

  const summary = await screen.findByRole('region', { name: '这一组的总结' });
  // The time, the counts and the mistakes are the server's; what was typed cleanly is the page's own.
  expect(summary).toHaveTextContent('用时 1 分 15 秒');
  expect(summary).toHaveTextContent(/新学 3(?!\d)/);
  expect(summary).toHaveTextContent(/错误 2(?!\d)/);
  expect(summary).toHaveTextContent('一次敲对 2 / 3（67%）');
  expect(within(summary).getByRole('link', { name: '回到首页' })).toHaveAttribute('href', '/home');
});

it('makes the home page ask for its numbers again once the study page is left', async () => {
  vi.mocked(fetchBackendHealth).mockResolvedValue({
    status: 'ok',
    checks: { mysql: 'ok', redis: 'ok' },
  });
  vi.mocked(api.fetchVocabOverview).mockResolvedValue(vocabOverview());
  // Answers stay fresh for as long as the application keeps them: whether the home
  // page asks again is then the study page's doing, and not the clock's.
  const view = renderApp(
    '/home',
    { user: profile({ permissions: ['vocab:study:view'] }) },
    createTestQueryClient(QUERY_DEFAULTS.queries.staleTime),
  );
  await screen.findByRole('region', { name: '单词 · 大学英语四级' });
  expect(api.fetchVocabOverview).toHaveBeenCalledTimes(1);

  // Into the study page and out again, though not a word was typed: the numbers
  // of the home page are older than whatever was done there.
  await act(async () => {
    await view.router.navigate('/vocab/study');
  });
  await theField();
  await act(async () => {
    await view.router.navigate('/home');
  });

  expect(await screen.findByRole('region', { name: '单词 · 大学英语四级' })).toBeInTheDocument();
  expect(api.fetchVocabOverview).toHaveBeenCalledTimes(2);
});

it('asks for the study again when the page is come back to', async () => {
  // What the page holds of the study is kept for as long as the page is open, and
  // no longer: how far the set has got is for the server to say, each time.
  const client = createTestQueryClient();
  const first = renderApp(
    '/vocab/study',
    { user: profile({ permissions: ['vocab:study:view'] }) },
    client,
  );
  await theField();
  expect(api.fetchStudy).toHaveBeenCalledTimes(1);
  first.unmount();

  renderApp('/vocab/study', { user: profile({ permissions: ['vocab:study:view'] }) }, client);
  await theField();

  expect(api.fetchStudy).toHaveBeenCalledTimes(2);
});

it('types the words that went wrong once more when asked, and keeps no record of it', async () => {
  const user = userEvent.setup();
  open();
  await theField();

  await user.keyboard('xcancel{Enter}');
  await waitFor(() => expect(drawn()).toEqual(wordDrawn('record')), { timeout: 1000 });
  await typeThrough(user, 'record');
  await waitFor(() => expect(drawn()).toEqual(wordDrawn('bright')), { timeout: 1000 });
  await typeThrough(user, 'bright');

  const summary = await screen.findByRole('region', { name: '这一组的总结' });
  const sent = vi.mocked(api.postResult).mock.calls.length;
  await user.click(within(summary).getByRole('button', { name: '再敲一遍敲错过的词' }));

  expect(await screen.findByText('再敲一遍，不记录')).toBeInTheDocument();
  await waitFor(() => expect(drawn()).toEqual(wordDrawn('cancel')), { timeout: 1000 });
  await typeThrough(user, 'cancel');

  expect(await screen.findByText('敲完了。')).toBeInTheDocument();
  // Only the word that went wrong, and nothing told to the server.
  expect(api.postResult).toHaveBeenCalledTimes(sent);
});

it('previews remaining words without polling or recording an attempt', async () => {
  const user = userEvent.setup();
  vi.mocked(api.fetchStudy).mockResolvedValue(
    vocabStudy({ queue: [vocabWord({ sentence_en: null, sentence_zh: null }), RECORD] }),
  );
  open();
  await theField();
  await user.click(screen.getByRole('button', { name: '今日单词预览' }));
  expect(await screen.findByRole('dialog')).toHaveTextContent(RECORD.headword);
  expect(api.fetchWord).not.toHaveBeenCalled();
  expect(api.postResult).not.toHaveBeenCalled();
});

it('does not ask after a sentence the word already has', async () => {
  open();
  await screen.findByText('The customer called to cancel the order.');

  expect(api.fetchWord).not.toHaveBeenCalled();
});

it('lets a voice of the other accent go when the accent is changed', async () => {
  aBrowserWith([
    voice('Microsoft Emma Online (Natural) - English (United States)', 'en-US'),
    voice('Daniel', 'en-GB'),
  ]);
  const user = userEvent.setup();
  open();
  await theField();

  await user.click(screen.getByRole('button', { name: '声音设置' }));
  const voices = screen.getByRole('combobox', { name: '音色' });
  await user.selectOptions(voices, 'Daniel');
  // A voice of its own accent is kept.
  await user.click(screen.getByRole('radio', { name: '英音' }));
  expect(voices).toHaveValue('Daniel');

  // Daniel would go on reading in English English: the accent picks again.
  await user.click(screen.getByRole('radio', { name: '美音' }));

  expect(voices).toHaveValue('');
});

it('gives the keyboard back to the word when the sound settings are put away', async () => {
  const user = userEvent.setup();
  open();
  const field = await theField();

  await user.click(screen.getByRole('button', { name: '声音设置' }));
  expect(field).not.toHaveFocus();
  await user.click(screen.getByRole('button', { name: '声音设置' }));

  expect(screen.queryByRole('region', { name: '声音设置' })).not.toBeInTheDocument();
  expect(field).toHaveFocus();
});

it('keeps the sound settings open through every key but Escape', async () => {
  const user = userEvent.setup();
  open();
  await theField();
  await user.click(screen.getByRole('button', { name: '声音设置' }));

  // On a choice of the panel, Enter is no click on anything: the panel stays.
  await user.click(screen.getByRole('radio', { name: '英音' }));
  await user.keyboard('{Enter}');

  expect(screen.getByRole('region', { name: '声音设置' })).toBeInTheDocument();
});

it('lists the natural voices of Edge first among the voices', async () => {
  aBrowserWith([
    voice('Microsoft David - English (United States)', 'en-US'),
    voice('Google US English', 'en-US'),
    voice('Microsoft Emma Online (Natural) - English (United States)', 'en-US'),
  ]);
  const user = userEvent.setup();
  open();
  await theField();

  await user.click(screen.getByRole('button', { name: '声音设置' }));

  const voices = within(screen.getByRole('combobox', { name: '音色' })).getAllByRole('option');
  expect(voices.map((option) => option.textContent)).toEqual([
    '有道词典发音',
    'Samantha · 美音',
    'Daniel · 英音',
    'Kathy · 美音',
    'Fred · 美音',
    'Microsoft Emma Online (Natural) - English (United States)',
    'Microsoft David - English (United States)',
    'Google US English',
  ]);
});

it('works without any English voice, and says so in the sound settings', async () => {
  aBrowserWith(null);
  const user = userEvent.setup();
  open();
  await theField();

  await user.click(screen.getByRole('button', { name: '声音设置' }));

  expect(screen.getByText('浏览器没有英语音色，仍可使用有道词典发音。')).toBeInTheDocument();
});

it('reads the next word in the accent chosen in the sound settings', async () => {
  aBrowserWith([voice('Microsoft Emma Online (Natural) - English (United States)', 'en-US')]);
  const user = userEvent.setup();
  open();
  await theField();

  await user.click(screen.getByRole('button', { name: '声音设置' }));
  await user.click(screen.getByRole('radio', { name: '英音' }));
  await user.keyboard('{Escape}');

  expect(screen.queryByRole('region', { name: '声音设置' })).not.toBeInTheDocument();
  await typeThrough(user, 'cancel');
  await waitFor(() => expect(said.at(-1)?.text).toBe('record'));
  expect(said.at(-1)?.lang).toBe('en-GB');
});

it('reads the word again when asked, and gives the keyboard straight back', async () => {
  const user = userEvent.setup();
  open();
  await theField();
  expect(said).toHaveLength(1);

  await user.click(screen.getByRole('button', { name: '再听一遍' }));
  expect(said.map((one) => one.text)).toEqual(['cancel', 'cancel']);

  await user.keyboard('{Control>}p{/Control}');
  expect(said.map((one) => one.text)).toEqual(['cancel', 'cancel', 'cancel']);

  // No clicking back on the word: the next key is a letter.
  await user.keyboard('c');
  expect(drawn()).toEqual(wordDrawn('cancel', 'c'));
});

it('shows the way to the dictionaries when no dictionary is current', async () => {
  vi.mocked(api.fetchStudy).mockRejectedValue(
    new ApiError({
      code: 'NO_CURRENT_DICTIONARY',
      message: '先选一本词典',
      status: 409,
      requestId: '',
    }),
  );

  open();

  expect(await screen.findByText('还没有选词典。')).toBeInTheDocument();
  expect(screen.getByRole('link', { name: '去选词典' })).toHaveAttribute(
    'href',
    '/vocab/dictionaries',
  );
});

it('says so when the dictionary has nothing left to study today', async () => {
  vi.mocked(api.fetchStudy).mockRejectedValue(
    new ApiError({
      code: 'NOTHING_TO_STUDY',
      message: '这本词典学完了，今天也没有要复习的词',
      status: 409,
      requestId: '',
    }),
  );

  open();

  expect(await screen.findByText('这本词典学完了，今天也没有要复习的词')).toBeInTheDocument();
  expect(screen.getByRole('link', { name: '回到首页' })).toHaveAttribute('href', '/home');
});

it('offers to try again when the task could not be opened', async () => {
  const user = userEvent.setup();
  vi.mocked(api.fetchStudy).mockRejectedValueOnce(
    new ApiError({
      code: 'NETWORK_ERROR',
      message: '无法连接服务器，请检查网络后重试',
      status: 0,
      requestId: '',
    }),
  );

  open();

  expect(await screen.findByText('无法连接服务器，请检查网络后重试')).toBeInTheDocument();
  await user.click(screen.getByRole('button', { name: '重试' }));
  await theField();
});

it('keeps a result that could not be sent, and sends the same one again when asked', async () => {
  const user = userEvent.setup();
  const offline = new ApiError({
    code: 'NETWORK_ERROR',
    message: '无法连接服务器，请检查网络后重试',
    status: 0,
    requestId: '',
  });
  vi.mocked(api.postResult).mockRejectedValueOnce(offline);
  open();
  await theField();

  await typeThrough(user, 'cancel');

  expect(await screen.findByText('无法连接服务器，请检查网络后重试')).toBeInTheDocument();
  expect(screen.getByText(/这个词的结果还没有记下/)).toBeInTheDocument();
  const sent = vi.mocked(api.postResult).mock.calls[0];

  await user.click(screen.getByRole('button', { name: '重试' }));

  await waitFor(() =>
    expect(screen.queryByText('无法连接服务器，请检查网络后重试')).not.toBeInTheDocument(),
  );
  // The very same attempt: the server counts an attempt once, however often it arrives.
  expect(vi.mocked(api.postResult).mock.calls[1]).toEqual(sent);
});

it('does not count the time the page was left hidden', async () => {
  let now = 1_000_000;
  vi.spyOn(Date, 'now').mockImplementation(() => now);
  const visibility = vi.spyOn(document, 'visibilityState', 'get');
  visibility.mockReturnValue('visible');
  const user = userEvent.setup();
  open();
  await theField();

  now += 5000;
  visibility.mockReturnValue('hidden');
  document.dispatchEvent(new Event('visibilitychange'));
  now += 60_000;
  visibility.mockReturnValue('visible');
  document.dispatchEvent(new Event('visibilitychange'));
  now += 2000;

  await typeThrough(user, 'cancel');

  await waitFor(() => expect(api.postResult).toHaveBeenCalledTimes(1));
  expect(lastResult().ms_spent).toBe(7000);
});

it('stops the speech when the page is left', async () => {
  const user = userEvent.setup();
  const view = open();
  await theField();
  await user.click(screen.getByRole('button', { name: '再听一遍' }));
  cancel.mockClear();

  view.unmount();

  expect(cancel).toHaveBeenCalledTimes(1);
});

it('shows dictionary notes, remembers the size and hides clues during dictation', async () => {
  const user = userEvent.setup();
  vi.mocked(api.fetchStudy).mockResolvedValue(
    vocabStudy({
      queue: [
        vocabWord({
          definition: 'call off\nwithdraw',
          forms: [{ kind: 'p', word: 'cancelled' }],
          exam_tags: 'cet4',
          frequency_rank: 371,
        }),
      ],
    }),
  );
  open();
  const field = await theField();
  expect(screen.getByText('call off')).toBeVisible();
  expect(screen.getByText('cancelled')).toBeVisible();
  expect(screen.getByText('四级')).toBeVisible();
  expect(screen.getByText('词频排名 371')).toBeVisible();
  await user.selectOptions(screen.getByRole('combobox', { name: '字号' }), '120');
  expect(localStorage.getItem('estudy.study.fontSize')).toBe('120');
  await user.click(screen.getByRole('button', { name: '听写' }));
  expect(screen.queryByText('cancelled')).toBeNull();
  expect(drawn()[0]).toBe('·:next');
  expect(field).toHaveFocus();
  await user.keyboard('c');
  expect(drawn()[0]).toBe('c:done');
  await user.click(screen.getByRole('button', { name: '跟写' }));
  expect(screen.getByText('cancelled')).toBeVisible();
  expect(api.postResult).not.toHaveBeenCalled();
});
it('previews a selected English voice and switches accent from the toolbar', async () => {
  aBrowserWith([voice('Daniel', 'en-GB')]);
  const user = userEvent.setup();
  open();
  await theField();
  await user.click(screen.getByRole('button', { name: '声音设置' }));
  await user.selectOptions(screen.getByRole('combobox', { name: '音色' }), 'Daniel');
  await user.click(screen.getByRole('button', { name: '试听当前词' }));
  expect(said.at(-1)?.voice?.name).toBe('Daniel');
  expect(screen.getByRole('button', { name: '试听英音' })).toHaveAttribute('aria-pressed', 'true');
  await user.click(screen.getByRole('button', { name: '试听美音' }));
  expect(screen.getByRole('button', { name: '试听美音' })).toHaveAttribute('aria-pressed', 'true');
});

it('opens the current dictionary without losing progress or submitting a result', async () => {
  const user = userEvent.setup();
  vi.mocked(api.fetchDictionaryWords).mockResolvedValue(wordsFrom(1, 2, 2));
  renderApp('/vocab/study', {
    user: profile({ permissions: ['vocab:study:view', 'vocab:dictionary:view'] }),
  });
  const field = await theField();
  await user.keyboard('c');
  await user.click(screen.getByRole('button', { name: '词表' }));
  const dialog = await screen.findByRole('dialog');
  expect(await within(dialog).findByText('word1')).toBeInTheDocument();
  expect(api.fetchDictionaryWords).toHaveBeenCalledWith('3', 1, 20, expect.anything());
  await user.click(within(dialog).getByText('关闭'));
  await waitFor(() => expect(field).toHaveFocus());
  expect(drawn()[0]).toBe('c:done');
  expect(api.postResult).not.toHaveBeenCalled();
});
it('reveals a completed dictation for review before advancing', async () => {
  const user = userEvent.setup();
  open();
  await theField();
  await user.click(screen.getByRole('button', { name: '听写' }));
  await user.keyboard('cancel');
  expect(screen.getByText('取消')).toBeVisible();
  await user.click(screen.getByRole('button', { name: /下一词/ }));
  expect(drawn()[0]).toBe('·:next');
  expect(api.postResult).toHaveBeenCalledTimes(1);
});

it('runs a smart session through spelling, listening and recall and sends one FSRS result', async () => {
  const user = userEvent.setup();
  vi.mocked(api.fetchStudy).mockResolvedValue(vocabStudy({ memory: [], queue: [vocabWord()] }));
  open();
  await theField();
  await user.click(screen.getByRole('button', { name: '朗读例句 1' }));
  expect(said.at(-1)?.text).toBe('The customer called to cancel the order.');
  for (const mode of ['跟写', '拼写', '听写', '默写']) {
    expect(screen.getByText(new RegExp('新词 · ' + mode))).toBeInTheDocument();
    const field = await theField();
    await user.click(field);
    await user.keyboard('cancel{Enter}');
  }
  expect(await screen.findByText('本组完成')).toBeInTheDocument();
  expect(api.postResult).toHaveBeenCalledTimes(1);
  expect(lastResult().fsrs_minutes).toBe(11520);
});

it('changes smart study display and playback without dropping typed letters', async () => {
  const user = userEvent.setup();
  vi.mocked(api.fetchStudy).mockResolvedValue(vocabStudy({ memory: [], queue: [vocabWord()] }));
  open();
  const field = await theField();
  await user.keyboard('c');
  await user.click(screen.getByRole('button', { name: '学习设置' }));
  await user.selectOptions(screen.getByRole('combobox', { name: '字号' }), '120');
  const chain = screen.getByRole('checkbox', { name: '连读例句' });
  const before = chain.matches(':checked');
  await user.click(chain);
  expect(localStorage.getItem('estudy.chain')).toBe(before ? 'off' : 'on');
  expect(localStorage.getItem('estudy.study.fontSize')).toBe('120');
  await user.keyboard('{Escape}');
  await waitFor(() => expect(field).toHaveFocus());
  expect(drawn()[0]).toBe('c:done');
  expect(api.postResult).not.toHaveBeenCalled();
});

import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import * as api from '@/shared/api/vocab';
import { ApiError } from '@/shared/api/envelope';
import type { VocabDictionary, VocabDictionaries } from '@/shared/api/vocab';
import { profile, vocabMenus } from '@/test/fixtures';
import { renderApp } from '@/test/render';
import {
  CATALOGUE,
  CET4,
  CET6,
  KAOYAN,
  MY_OWN,
  ofMine,
  vocabMine,
  vocabWordList,
  wordsFrom,
} from './fixtures.test-data';

vi.mock('@/shared/api/vocab', async (original) => ({
  ...(await original<typeof api>()),
  fetchDictionaries: vi.fn<typeof api.fetchDictionaries>(),
  fetchDictionaryWords: vi.fn<typeof api.fetchDictionaryWords>(),
  addToMine: vi.fn<typeof api.addToMine>(),
  patchMine: vi.fn<typeof api.patchMine>(),
  removeFromMine: vi.fn<typeof api.removeFromMine>(),
  deleteDictionary: vi.fn<typeof api.deleteDictionary>(),
  createDictionary: vi.fn<typeof api.createDictionary>(),
}));

const VIEW = 'vocab:dictionary:view';
const MANAGE = 'vocab:dictionary:manage';

/** Opens the page for someone who may see the catalogue, and — unless said otherwise — make their own. The page is there when this resolves. */
async function open(permissions: string[] = [VIEW, MANAGE]) {
  const view = renderApp('/vocab/dictionaries', {
    user: profile({ permissions, menus: vocabMenus() }),
  });
  // Its code loads when the page is asked for, and the catalogue after that.
  await screen.findByRole('region', { name: '词库' });
  return view;
}
/** The nine as the catalogue answers them, with what is kept about those that are mine. */
function catalogueWith(...mine: VocabDictionary[]): VocabDictionaries {
  return {
    builtin: CATALOGUE.map((one) => mine.find((kept) => kept.id === one.id) ?? one),
    mine,
  };
}

/** A part of the page: my dictionaries, or the catalogue. */
const part = (name: string) => within(screen.getByRole('region', { name }));

/** The card of a dictionary in a part of the page, by its name. */
const cardOf = (inPart: ReturnType<typeof part>, name: string) =>
  inPart.getByRole('article', { name });

/** The dialog that is open. */
const dialog = async () => screen.findByRole('dialog');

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

beforeEach(() => {
  vi.clearAllMocks();
  vi.mocked(api.fetchDictionaries).mockResolvedValue(catalogueWith());
  vi.mocked(api.addToMine).mockImplementation(async (id) =>
    ofMine(CATALOGUE.find((one) => one.id === id) ?? CET4),
  );
  vi.mocked(api.patchMine).mockImplementation(async (id, changes) => ({
    ...(CATALOGUE.find((one) => one.id === id) ?? MY_OWN),
    mine: vocabMine({
      is_current: changes.make_current === true,
      per_day: changes.per_day ?? 20,
    }),
  }));
  vi.mocked(api.removeFromMine).mockResolvedValue(null);
  vi.mocked(api.deleteDictionary).mockResolvedValue(null);
});

describe('the page of dictionaries', () => {
  it('requires the permission to see the catalogue', async () => {
    renderApp('/vocab/dictionaries', { user: profile({ permissions: [] }) });

    expect(await screen.findByText(/没有权限/)).toBeInTheDocument();
    expect(api.fetchDictionaries).not.toHaveBeenCalled();
  });

  it('is led to from the shared vocabulary dropdown', async () => {
    await open();
    await screen.findByRole('heading', { name: '词典库', level: 1 });

    const menu = within(screen.getByRole('navigation', { name: '主导航' }));
    await userEvent.setup().click(menu.getByRole('button', { name: '单词学习' }));
    expect(await screen.findByRole('link', { name: '词典库' })).toHaveAttribute(
      'href',
      '/vocab/dictionaries',
    );
  });

  it('shows my dictionaries first and the catalogue after, by category', async () => {
    vi.mocked(api.fetchDictionaries).mockResolvedValue(
      catalogueWith(ofMine(CET4, { learned: 12, is_current: true }), MY_OWN),
    );
    await open();

    const mine = await screen.findByRole('region', { name: '我的词典' });
    const catalogue = screen.getByRole('region', { name: '词库' });
    expect(mine.compareDocumentPosition(catalogue) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();

    // What is kept about each of mine: the goal, how far, and which one is current.
    const cet = cardOf(within(mine), '大学英语四级');
    expect(within(mine).getByRole('list', { name: '我的词典' })).toBeInTheDocument();
    const meter = within(cet).getByRole('progressbar', { name: /大学英语四级/ });
    expect(meter).toHaveAttribute('aria-valuenow', '12');
    expect(meter).toHaveAttribute('aria-valuemax', '3849');
    expect(within(cet).getByText('当前')).toBeInTheDocument();
    expect(within(cet).getByText('学过 12 个')).toBeInTheDocument();
    expect(within(cet).getByText('每日目标 20 个新词')).toBeInTheDocument();
    const own = cardOf(within(mine), '我自己整理的词');
    expect(within(own).getByText('自建')).toBeInTheDocument();

    // Deleting is for the ones made here. A built-in one among mine is only taken out.
    expect(within(own).getByRole('button', { name: '删除' })).toBeInTheDocument();
    expect(within(cet).queryByRole('button', { name: '删除' })).not.toBeInTheDocument();

    // The nine built-in ones, grouped as the catalogue groups them and in its order.
    const groups = screen.getAllByRole('heading', { level: 3 }).map((one) => one.textContent);
    expect(groups).toEqual(['中学', '大学', '考研', '出国考试', '常用']);
    const gk = cardOf(part('词库'), '高考词汇');
    expect(within(gk).getByText('高中英语要掌握的词')).toBeInTheDocument();
    expect(within(gk).getByText('3677 个词')).toBeInTheDocument();
  });

  it('says how to begin when no dictionary is mine yet', async () => {
    await open();

    expect(
      await part('我的词典').findByText('从下方词库挑一本加入，再到“我的词典”点“去学习”。'),
    ).toBeInTheDocument();
    expect(part('词库').getAllByRole('button', { name: '加入我的词典' })).toHaveLength(9);
    expect(part('词库').queryByRole('button', { name: '去学习' })).not.toBeInTheDocument();
  });

  it('says when the catalogue cannot be loaded, quotes the request, and offers to try again', async () => {
    const user = userEvent.setup();
    vi.mocked(api.fetchDictionaries).mockRejectedValueOnce(
      new ApiError({
        code: 'INTERNAL_ERROR',
        message: '服务内部出错了，请稍后再试',
        status: 500,
        requestId: 'req-61',
      }),
    );
    // Not through `open`: the catalogue never comes, and `open` waits for it.
    renderApp('/vocab/dictionaries', {
      user: profile({ permissions: [VIEW, MANAGE], menus: vocabMenus() }),
    });

    expect(await screen.findByText('服务内部出错了，请稍后再试')).toBeInTheDocument();
    expect(screen.getByText('请求编号：req-61')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: '重试' }));

    expect(await screen.findByRole('region', { name: '词库' })).toBeInTheDocument();
  });
});

describe('adding and studying', () => {
  it('adds one from the catalogue, and says so when it became the current one', async () => {
    const user = userEvent.setup();
    const added = ofMine(CET6, { is_current: true });
    vi.mocked(api.fetchDictionaries)
      .mockResolvedValueOnce(catalogueWith())
      .mockResolvedValue(catalogueWith(added));
    vi.mocked(api.addToMine).mockResolvedValue(added);
    await open();

    await user.click(
      within(cardOf(part('词库'), '大学英语六级')).getByRole('button', { name: '加入我的词典' }),
    );

    expect(api.addToMine).toHaveBeenCalledWith(CET6.id);
    expect(
      await screen.findByText('已把《大学英语六级》加入我的词典，它是当前的词典。'),
    ).toBeInTheDocument();
    // Asked for again: it is mine now, and the catalogue reads as much.
    await waitFor(() =>
      expect(within(cardOf(part('我的词典'), '大学英语六级')).getByText('当前')).toBeVisible(),
    );
    expect(api.fetchDictionaries).toHaveBeenCalledTimes(2);
  });

  it('adds one without touching the dictionary that is current', async () => {
    const user = userEvent.setup();
    vi.mocked(api.fetchDictionaries)
      .mockResolvedValueOnce(catalogueWith(ofMine(CET4, { is_current: true })))
      .mockResolvedValue(catalogueWith(ofMine(CET4, { is_current: true }), ofMine(CET6)));
    await open();

    await user.click(
      await within(part('词库').getByRole('article', { name: '大学英语六级' })).findByRole(
        'button',
        { name: '加入我的词典' },
      ),
    );

    expect(await screen.findByText('已把《大学英语六级》加入我的词典。')).toBeInTheDocument();
    await waitFor(() => expect(api.fetchDictionaries).toHaveBeenCalledTimes(2));
    expect(within(cardOf(part('我的词典'), '大学英语四级')).getByText('当前')).toBeVisible();
  });

  it('shows what the backend said when it would not take one', async () => {
    const user = userEvent.setup();
    vi.mocked(api.addToMine).mockRejectedValue(
      new ApiError({
        code: 'ALREADY_MINE',
        message: '它已经在我的词典里了',
        status: 409,
        requestId: 'req-62',
      }),
    );
    await open();

    await user.click(
      await within(part('词库').getByRole('article', { name: '大学英语六级' })).findByRole(
        'button',
        { name: '加入我的词典' },
      ),
    );

    expect(await screen.findByText('它已经在我的词典里了')).toBeInTheDocument();
  });

  it('studies the dictionary that is current', async () => {
    const user = userEvent.setup();
    vi.mocked(api.fetchDictionaries).mockResolvedValue(
      catalogueWith(ofMine(CET4, { is_current: true })),
    );
    const view = await open();
    await user.click(
      await within(part('我的词典').getByRole('article', { name: '大学英语四级' })).findByRole(
        'button',
        { name: '去学习' },
      ),
    );

    await waitFor(() => expect(view.router.state.location.pathname).toBe('/vocab/study'));
    // It is the current one already: nothing was changed on the way, and nothing is said to be.
    expect(api.patchMine).not.toHaveBeenCalled();
    expect(screen.queryByText(/设为当前词典/)).not.toBeInTheDocument();
  });

  it('makes a dictionary current before studying it, when another one is', async () => {
    const user = userEvent.setup();
    vi.mocked(api.fetchDictionaries).mockResolvedValue(
      catalogueWith(ofMine(CET4, { is_current: true }), ofMine(CET6)),
    );
    const view = await open();

    await user.click(
      await within(part('我的词典').getByRole('article', { name: '大学英语六级' })).findByRole(
        'button',
        { name: '去学习' },
      ),
    );

    expect(await screen.findByText('已把《大学英语六级》设为当前词典。')).toBeInTheDocument();
    await waitFor(() => expect(view.router.state.location.pathname).toBe('/vocab/study'));
    expect(api.patchMine).toHaveBeenCalledWith(CET6.id, { make_current: true });
  });

  it('goes to study from the dictionary that is current among mine', async () => {
    const user = userEvent.setup();
    vi.mocked(api.fetchDictionaries).mockResolvedValue(
      catalogueWith(ofMine(MY_OWN, { is_current: true })),
    );
    const view = await open();

    await user.click(
      await within(part('我的词典').getByRole('article', { name: '我自己整理的词' })).findByRole(
        'button',
        { name: '去学习' },
      ),
    );

    await waitFor(() => expect(view.router.state.location.pathname).toBe('/vocab/study'));
  });
});

describe('my dictionaries', () => {
  it('makes one the current dictionary', async () => {
    const user = userEvent.setup();
    vi.mocked(api.fetchDictionaries).mockResolvedValue(
      catalogueWith(ofMine(CET4, { is_current: true }), ofMine(KAOYAN)),
    );
    const view = await open();
    await user.click(
      await within(part('我的词典').getByRole('article', { name: '考研英语' })).findByRole(
        'button',
        { name: '去学习' },
      ),
    );

    expect(api.patchMine).toHaveBeenCalledWith(KAOYAN.id, { make_current: true });
    expect(await screen.findByText('已把《考研英语》设为当前词典。')).toBeInTheDocument();
    await waitFor(() => expect(view.router.state.location.pathname).toBe('/vocab/study'));
  });

  it('changes the daily goal, and says that the next set is made by it', async () => {
    const user = userEvent.setup();
    vi.mocked(api.fetchDictionaries)
      .mockResolvedValueOnce(catalogueWith(ofMine(CET4, { is_current: true })))
      .mockResolvedValue(catalogueWith(ofMine(CET4, { is_current: true, per_day: 30 })));
    await open();
    await user.click(
      await within(part('我的词典').getByRole('article', { name: '大学英语四级' })).findByRole(
        'button',
        { name: '修改每日目标' },
      ),
    );
    const opened = await dialog();
    // The form starts from the goal as it stands, and says when a change
    // takes effect: with the next set, today's included — not from tomorrow.
    expect(
      within(opened).getByText(
        '每天的任务里有几个新词。改了以后，之后开的组按新的来，已经开的那组不变。',
      ),
    ).toBeInTheDocument();
    expect(within(opened).getByRole('spinbutton', { name: '每天学几个新词' })).toHaveValue('20');
    await setGoal(user, opened, '30');
    await user.click(within(opened).getByRole('button', { name: '保存' }));

    expect(api.patchMine).toHaveBeenCalledWith(CET4.id, { per_day: 30 });
    expect(
      await screen.findByText('《大学英语四级》的每日目标改成 30，下一组起生效。'),
    ).toBeInTheDocument();
    // Asked for again: the card says what the goal is now.
    expect(
      await within(part('我的词典').getByRole('article', { name: '大学英语四级' })).findByText(
        '每日目标 30 个新词',
      ),
    ).toBeInTheDocument();
  });

  // More than a hundred, nothing, and not a whole number: the field is left as typed when it is
  // left, so that the rule can refuse it where the person looks, and not quietly send a rounder one.
  it.each(['101', '0', '2.5'])(
    'refuses a daily goal of %s in the field, and sends nothing',
    async (goal) => {
      const user = userEvent.setup();
      vi.mocked(api.fetchDictionaries).mockResolvedValue(
        catalogueWith(ofMine(CET4, { is_current: true })),
      );
      await open();
      await user.click(
        await within(part('我的词典').getByRole('article', { name: '大学英语四级' })).findByRole(
          'button',
          { name: '修改每日目标' },
        ),
      );
      const opened = await dialog();
      await setGoal(user, opened, goal);
      await user.click(within(opened).getByRole('button', { name: '保存' }));

      expect(await within(opened).findByText('每天学几个新词：1 到 100')).toBeInTheDocument();
      expect(api.patchMine).not.toHaveBeenCalled();
    },
  );

  it('puts the backend’s objection to a daily goal under the field', async () => {
    const user = userEvent.setup();
    vi.mocked(api.fetchDictionaries).mockResolvedValue(
      catalogueWith(ofMine(CET4, { is_current: true })),
    );
    vi.mocked(api.patchMine).mockRejectedValue(
      new ApiError({
        code: 'VALIDATION_ERROR',
        message: '参数不对',
        status: 400,
        requestId: 'req-63',
        details: {
          field: 'per_day',
          message: '这个数服务器不收',
          retry_after_secs: null,
          detail: null,
        },
      }),
    );
    await open();
    await user.click(
      await within(part('我的词典').getByRole('article', { name: '大学英语四级' })).findByRole(
        'button',
        { name: '修改每日目标' },
      ),
    );
    const opened = await dialog();
    await setGoal(user, opened, '50');
    await user.click(within(opened).getByRole('button', { name: '保存' }));

    expect(await within(opened).findByText('这个数服务器不收')).toBeInTheDocument();
  });

  it('asks before taking one out, and does nothing when that is thought better of', async () => {
    const user = userEvent.setup();
    vi.mocked(api.fetchDictionaries)
      .mockResolvedValueOnce(catalogueWith(ofMine(CET4, { is_current: true }), ofMine(KAOYAN)))
      .mockResolvedValue(catalogueWith(ofMine(CET4, { is_current: true })));
    await open();
    const out = async () =>
      user.click(
        await within(part('我的词典').getByRole('article', { name: '考研英语' })).findByRole(
          'button',
          { name: '移出' },
        ),
      );

    await out();
    expect(await screen.findByText('把《考研英语》移出我的词典？')).toBeInTheDocument();
    // Not the current one: what was studied in it is kept, and it says so.
    expect(await screen.findByText('学过的记录还在，以后再加进来接着学。')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: '取消' }));
    expect(api.removeFromMine).not.toHaveBeenCalled();

    await out();
    await user.click(await screen.findByRole('button', { name: '确定' }));

    expect(api.removeFromMine).toHaveBeenCalledWith(KAOYAN.id);
    expect(await screen.findByText('已把《考研英语》移出我的词典。')).toBeInTheDocument();
    // Asked for again: it is not mine now.
    await waitFor(() =>
      expect(part('我的词典').queryByRole('article', { name: '考研英语' })).not.toBeInTheDocument(),
    );
  });

  it('warns, before one of my own is taken out, that taking it out deletes it', async () => {
    const user = userEvent.setup();
    vi.mocked(api.fetchDictionaries).mockResolvedValue(catalogueWith(MY_OWN));
    await open();
    await user.click(
      await within(part('我的词典').getByRole('article', { name: '我自己整理的词' })).findByRole(
        'button',
        { name: '移出' },
      ),
    );

    expect(
      await screen.findByText('自己建的词典只在我的词典里，移出就是删掉它。'),
    ).toBeInTheDocument();
  });

  it('warns, before the current one is taken out, that none will be left', async () => {
    const user = userEvent.setup();
    vi.mocked(api.fetchDictionaries).mockResolvedValue(
      catalogueWith(ofMine(CET4, { is_current: true })),
    );
    await open();
    await user.click(
      await within(part('我的词典').getByRole('article', { name: '大学英语四级' })).findByRole(
        'button',
        { name: '移出' },
      ),
    );

    expect(
      await screen.findByText('它现在是当前的词典，移出后要再设一本才能学习。'),
    ).toBeInTheDocument();
    await user.click(await screen.findByRole('button', { name: '确定' }));

    expect(
      await screen.findByText('已把《大学英语四级》移出我的词典，现在没有当前的词典了。'),
    ).toBeInTheDocument();
  });

  it('deletes a dictionary of my own only after asking, and says the record of it stays', async () => {
    const user = userEvent.setup();
    vi.mocked(api.fetchDictionaries)
      .mockResolvedValueOnce(catalogueWith(MY_OWN))
      .mockResolvedValue(catalogueWith());
    await open();
    await user.click(
      await within(part('我的词典').getByRole('article', { name: '我自己整理的词' })).findByRole(
        'button',
        { name: '删除' },
      ),
    );

    expect(await screen.findByText('删除《我自己整理的词》？')).toBeInTheDocument();
    expect(await screen.findByText('学过的记录还在，但词表删掉后找不回来。')).toBeInTheDocument();
    await user.click(await screen.findByRole('button', { name: '确定' }));

    expect(api.deleteDictionary).toHaveBeenCalledWith(MY_OWN.id);
    expect(
      await screen.findByText('已删除《我自己整理的词》，学过的记录还在。'),
    ).toBeInTheDocument();
    // Asked for again: it is nowhere now.
    await waitFor(() =>
      expect(
        part('我的词典').queryByRole('article', { name: '我自己整理的词' }),
      ).not.toBeInTheDocument(),
    );
  });

  it('offers no way to delete to someone who may not make their own', async () => {
    vi.mocked(api.fetchDictionaries).mockResolvedValue(catalogueWith(MY_OWN));
    await open([VIEW]);
    const mine = await part('我的词典').findByRole('article', { name: '我自己整理的词' });

    expect(within(mine).queryByRole('button', { name: '删除' })).not.toBeInTheDocument();
    expect(within(mine).getByRole('button', { name: '移出' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: '新建词典' })).not.toBeInTheDocument();
  });
});

describe('making a dictionary of my own', () => {
  /** Opens the form of a new dictionary and fills it in. */
  async function fillIn(
    user: ReturnType<typeof userEvent.setup>,
    fields: { name: string; description?: string; words: string },
  ): Promise<HTMLElement> {
    await user.click(await screen.findByRole('button', { name: '新建词典' }));
    const opened = await dialog();
    await user.type(within(opened).getByRole('textbox', { name: '名字' }), fields.name);
    if (fields.description) {
      await user.type(within(opened).getByRole('textbox', { name: '说明' }), fields.description);
    }
    await user.type(within(opened).getByRole('textbox', { name: '单词表' }), fields.words);
    return opened;
  }

  it('is offered only to whoever may make one', async () => {
    await open([VIEW]);

    await screen.findByRole('region', { name: '词库' });
    expect(screen.queryByRole('button', { name: '新建词典' })).not.toBeInTheDocument();
  });

  it('does not start the next dictionary from one that was begun and left', async () => {
    const user = userEvent.setup();
    await open();
    const begun = await fillIn(user, { name: '生词', description: '半途而废', words: 'cancel' });
    await user.click(within(begun).getByRole('button', { name: '取消' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());

    await user.click(screen.getByRole('button', { name: '新建词典' }));
    const again = await dialog();

    expect(within(again).getByRole('textbox', { name: '名字' })).toHaveValue('');
    expect(within(again).getByRole('textbox', { name: '说明' })).toHaveValue('');
    expect(within(again).getByRole('textbox', { name: '单词表' })).toHaveValue('');
    expect(api.createDictionary).not.toHaveBeenCalled();
  });

  it('says what came of a list with words the pool did not have', async () => {
    const user = userEvent.setup();
    const made = { ...MY_OWN, word_count: 5 };
    vi.mocked(api.createDictionary).mockResolvedValue({
      dictionary: made,
      matched: 3,
      created: 2,
      duplicates: 0,
    });
    vi.mocked(api.fetchDictionaries)
      .mockResolvedValueOnce(catalogueWith())
      .mockResolvedValue(catalogueWith(made));
    await open();

    const opened = await fillIn(user, {
      name: '我自己整理的词',
      description: '从一本书里抄的',
      words: 'cancel\nice cream\nzorble\nflim\nflam',
    });
    await user.click(within(opened).getByRole('button', { name: '创建' }));

    expect(api.createDictionary).toHaveBeenCalledWith({
      name: '我自己整理的词',
      description: '从一本书里抄的',
      words: ['cancel', 'ice cream', 'zorble', 'flim', 'flam'],
    });
    expect(await screen.findByText('已创建《我自己整理的词》，共 5 个词。')).toBeInTheDocument();
    expect(
      await screen.findByText('有 2 个词词库里没有，仅保存单词，不自动生成释义和例句。'),
    ).toBeInTheDocument();
    // Among mine now.
    expect(
      await part('我的词典').findByRole('article', { name: '我自己整理的词' }),
    ).toBeInTheDocument();
  });

  it('says nothing of words the pool lacked when it had them all', async () => {
    const user = userEvent.setup();
    vi.mocked(api.createDictionary).mockResolvedValue({
      dictionary: { ...MY_OWN, word_count: 2 },
      matched: 2,
      created: 0,
      duplicates: 1,
    });
    vi.mocked(api.fetchDictionaries)
      .mockResolvedValueOnce(catalogueWith())
      .mockResolvedValue(catalogueWith({ ...MY_OWN, word_count: 2 }));
    await open();

    const opened = await fillIn(user, { name: '我自己整理的词', words: 'cancel\nice cream' });
    await user.click(within(opened).getByRole('button', { name: '创建' }));

    expect(await screen.findByText('已创建《我自己整理的词》，共 2 个词。')).toBeInTheDocument();
    await waitFor(() =>
      expect(part('我的词典').getByRole('article', { name: '我自己整理的词' })).toBeVisible(),
    );
    expect(screen.queryByText(/词库里没有/)).not.toBeInTheDocument();
  });

  it('shows what was wrong with the list under the list', async () => {
    const user = userEvent.setup();
    vi.mocked(api.createDictionary).mockRejectedValue(
      new ApiError({
        code: 'VALIDATION_ERROR',
        message: '参数不对',
        status: 400,
        requestId: 'req-64',
        details: {
          field: 'words',
          message: '每个词 1 到 40 个字符，只收字母、撇号、点、连字符和空格',
          retry_after_secs: null,
          detail: null,
        },
      }),
    );
    await open();

    const opened = await fillIn(user, { name: '生词', words: 'cancel\nice-cream!\nflim' });
    await user.click(within(opened).getByRole('button', { name: '创建' }));

    expect(
      await within(opened).findByText('每个词 1 到 40 个字符，只收字母、撇号、点、连字符和空格'),
    ).toBeInTheDocument();
    expect(api.createDictionary).toHaveBeenCalledWith({
      name: '生词',
      description: undefined,
      words: ['cancel', 'ice-cream!', 'flim'],
    });
  });
});

describe('the word list of a dictionary', () => {
  it('is paged, and asks for the page it is turned to', async () => {
    const user = userEvent.setup();
    vi.mocked(api.fetchDictionaryWords)
      .mockResolvedValueOnce(wordsFrom(1, 20, 45))
      .mockResolvedValue(wordsFrom(21, 1, 45, 2));
    vi.mocked(api.fetchDictionaries).mockResolvedValue(
      catalogueWith(ofMine(CET4, { is_current: true })),
    );
    await open();
    await user.click(
      await within(part('我的词典').getByRole('article', { name: '大学英语四级' })).findByRole(
        'button',
        { name: '大学英语四级' },
      ),
    );
    const opened = await dialog();
    expect(await within(opened).findByText('word1')).toBeInTheDocument();
    expect(within(opened).queryByText('word21')).not.toBeInTheDocument();
    expect(within(opened).getByText('共 45 条')).toBeInTheDocument();

    await user.click(within(opened).getByRole('button', { name: '页 2' }));

    expect(await within(opened).findByText('word21')).toBeInTheDocument();
    expect(api.fetchDictionaryWords).toHaveBeenNthCalledWith(
      2,
      CET4.id,
      2,
      20,
      expect.any(AbortSignal),
    );
    expect(within(opened).queryByText('word1')).not.toBeInTheDocument();
  });

  it('shows the sound of a word, and says of one with no meaning yet that it is to come', async () => {
    const user = userEvent.setup();
    vi.mocked(api.fetchDictionaries).mockResolvedValue(
      catalogueWith(ofMine(MY_OWN, { is_current: true })),
    );
    // A word pasted in that the pool did not have: no meaning, no sound.
    vi.mocked(api.fetchDictionaryWords).mockResolvedValue({
      items: [
        vocabWordList(),
        vocabWordList({ word_id: 12, headword: 'zorble', phonetic: '', meaning: [], position: 2 }),
      ],
      page: 1,
      page_size: 20,
      total: 2,
    });
    await open();
    await user.click(
      await within(part('我的词典').getByRole('article', { name: '我自己整理的词' })).findByRole(
        'button',
        { name: '我自己整理的词' },
      ),
    );
    const opened = await dialog();

    // The part of speech is set apart, so the meaning is read as one line.
    expect((await within(opened).findByText('取消')).closest('.word-meaning')).toHaveTextContent(
      'vt. 取消',
    );
    expect(within(opened).getAllByText('ˈkæns(ə)l')).toHaveLength(1);
    expect(within(opened).getByText('词库暂无释义')).toBeInTheDocument();
  });

  it('shows nothing of the dictionary before it while the words of another are still coming', async () => {
    const user = userEvent.setup();
    vi.mocked(api.fetchDictionaries).mockResolvedValue(
      catalogueWith(ofMine(CET4, { is_current: true }), ofMine(CET6)),
    );
    vi.mocked(api.fetchDictionaryWords).mockImplementation(async (id) => {
      // The first answers at once; the second has not answered yet.
      if (id !== CET4.id) {
        return new Promise(() => {
          // It never answers: what the list shows meanwhile is what is being looked at.
        });
      }
      return wordsFrom(1, 3, 3);
    });
    await open();
    const nameOf = (name: string) =>
      within(part('我的词典').getByRole('article', { name })).getByRole('button', { name });
    await user.click(nameOf('大学英语四级'));
    expect(await within(await dialog()).findByText('word1')).toBeInTheDocument();
    // The dialog's own button to close it by, at its foot: the cross above it is "关闭" as well.
    await user.click(within(screen.getByRole('dialog')).getByText('关闭'));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());

    await user.click(nameOf('大学英语六级'));
    const second = await dialog();

    expect(within(second).queryByText('word1')).not.toBeInTheDocument();
    expect(within(second).getByText('词表：大学英语六级')).toBeInTheDocument();
  });

  it('says when a page cannot be loaded, and offers to try again', async () => {
    const user = userEvent.setup();
    vi.mocked(api.fetchDictionaryWords)
      .mockRejectedValueOnce(
        new ApiError({
          code: 'INTERNAL_ERROR',
          message: '服务内部出错了，请稍后再试',
          status: 500,
          requestId: 'req-65',
        }),
      )
      .mockResolvedValue(wordsFrom(1, 3, 3));
    await open();
    await user.click(
      await within(part('词库').getByRole('article', { name: '高考词汇' })).findByRole('button', {
        name: '高考词汇',
      }),
    );
    const opened = await dialog();

    expect(await within(opened).findByText('服务内部出错了，请稍后再试')).toBeInTheDocument();
    await user.click(within(opened).getByRole('button', { name: '重试' }));

    expect(await within(opened).findByText('word1')).toBeInTheDocument();
  });
});

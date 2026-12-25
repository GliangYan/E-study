import { fireEvent, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, expect, it, vi } from 'vitest';

import * as api from '@/shared/api/vocab';
import { ApiError } from '@/shared/api/envelope';
import type { VocabCreateDictionaryView } from '@/shared/api/vocab';
import { renderWithProviders } from '@/test/render';
import { MY_OWN } from './fixtures.test-data';
import { CreateDictionaryModal } from './CreateDictionaryModal';

vi.mock('@/shared/api/vocab', async (original) => ({
  ...(await original<typeof api>()),
  createDictionary: vi.fn<typeof api.createDictionary>(),
}));

/** What came of a list: two words the pool had, two it had not, and one said twice. */
const MADE: VocabCreateDictionaryView = {
  dictionary: { ...MY_OWN, word_count: 4 },
  matched: 2,
  created: 2,
  duplicates: 1,
};

/** The form, open; and what the page that holds it is told. */
function mount() {
  const onClose = vi.fn<() => void>();
  const onCreated = vi.fn<(made: VocabCreateDictionaryView) => void>();
  const view = renderWithProviders(
    <CreateDictionaryModal onClose={onClose} onCreated={onCreated} />,
  );
  return { ...view, onClose, onCreated };
}

/** Puts `text` into a field of the form: what pasting into it does. */
async function pasteInto(user: ReturnType<typeof userEvent.setup>, field: string, text: string) {
  await user.click(screen.getByRole('textbox', { name: field }));
  fireEvent.change(screen.getByRole('textbox', { name: field }), { target: { value: text } });
}

beforeEach(() => {
  vi.clearAllMocks();
  vi.mocked(api.createDictionary).mockResolvedValue(MADE);
});

it('makes a dictionary of a pasted list, one word a line, and hands back what came of it', async () => {
  const user = userEvent.setup();
  const { onCreated } = mount();
  const form = await screen.findByRole('dialog');
  // As it is typed, with spaces about it: the name is what is between them.
  await user.type(within(form).getByRole('textbox', { name: '名字' }), '  我自己整理的词  ');
  await pasteInto(user, '说明', '从一本书里抄的');
  // As it is pasted: blank lines, spaces about the words, a phrase on one line.
  await pasteInto(user, '单词表', '  cancel \n\nice   cream\ndon’t\nMr.\n');

  await user.click(within(form).getByRole('button', { name: '创建' }));

  await waitFor(() =>
    expect(api.createDictionary).toHaveBeenCalledWith({
      name: '我自己整理的词',
      description: '从一本书里抄的',
      words: ['cancel', 'ice cream', "don't", 'Mr.'],
    }),
  );
  expect(onCreated).toHaveBeenCalledWith(MADE);
});

it('counts the words as they are pasted, and sends nothing of a description that says nothing', async () => {
  const user = userEvent.setup();
  vi.mocked(api.createDictionary).mockResolvedValue({
    ...MADE,
    dictionary: { ...MADE.dictionary, name: '生词' },
  });
  mount();
  await user.type(await screen.findByRole('textbox', { name: '名字' }), '生词');
  await pasteInto(user, '说明', '   ');
  await pasteInto(user, '单词表', 'zorble\nflim');

  expect(screen.getByText('2 个词。一行一个词或者一个短语。')).toBeInTheDocument();
  await user.click(within(screen.getByRole('dialog')).getByRole('button', { name: '创建' }));

  // Only spaces were said of the dictionary: nothing about it is sent.
  await waitFor(() =>
    expect(api.createDictionary).toHaveBeenCalledWith({
      name: '生词',
      description: undefined,
      words: ['zorble', 'flim'],
    }),
  );
});

// Nothing typed, and nothing but spaces: both are a name with nothing in it.
it.each([
  ['nothing', ''],
  ['only spaces', '   '],
])('refuses to send a name with %s in it', async (_typed, name) => {
  const user = userEvent.setup();
  mount();
  if (name !== '') {
    await user.type(await screen.findByRole('textbox', { name: '名字' }), name);
  }
  await pasteInto(user, '单词表', 'cancel');
  await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: '创建' }));

  expect(await screen.findByText('请给词典起个名字')).toBeInTheDocument();
  expect(api.createDictionary).not.toHaveBeenCalled();
});

it('refuses to send a list with nothing in it', async () => {
  const user = userEvent.setup();
  mount();
  await user.type(await screen.findByRole('textbox', { name: '名字' }), '生词');
  await pasteInto(user, '单词表', '   \n\n\t\n');
  await user.click(within(screen.getByRole('dialog')).getByRole('button', { name: '创建' }));

  expect(await screen.findByText('请粘贴至少一个词，一行一个')).toBeInTheDocument();
  expect(api.createDictionary).not.toHaveBeenCalled();
});

it('refuses to send a list longer than the backend takes', async () => {
  const user = userEvent.setup();
  mount();
  await user.type(await screen.findByRole('textbox', { name: '名字' }), '生词');
  await pasteInto(user, '单词表', Array.from({ length: 2001 }, (_, at) => `word${at}`).join('\n'));
  await user.click(within(screen.getByRole('dialog')).getByRole('button', { name: '创建' }));

  expect(await screen.findByText('一本词典最多 2000 个词，再多请分成几本')).toBeInTheDocument();
  expect(api.createDictionary).not.toHaveBeenCalled();
});

it('puts the backend’s objection under the field it is about, and keeps what was typed', async () => {
  const user = userEvent.setup();
  vi.mocked(api.createDictionary).mockRejectedValue(
    new ApiError({
      code: 'VALIDATION_ERROR',
      message: '参数不对',
      status: 400,
      requestId: 'req-71',
      details: {
        field: 'name',
        message: '名字须为 1 到 40 个字符',
        retry_after_secs: null,
        detail: null,
      },
    }),
  );
  mount();
  await user.type(await screen.findByRole('textbox', { name: '名字' }), '生词');
  await pasteInto(user, '单词表', 'cancel');
  await user.click(within(screen.getByRole('dialog')).getByRole('button', { name: '创建' }));

  expect(await screen.findByText('名字须为 1 到 40 个字符')).toBeInTheDocument();
  // Said under the field, and nowhere else; and the list is still there to be sent again from.
  const form = screen.getByRole('dialog');
  expect(within(form).queryByRole('alert')).not.toBeInTheDocument();
  expect(within(form).getByRole('textbox', { name: '单词表' })).toHaveValue('cancel');
});

it('says a failure that is about no field above the form, and not once the form is sent again', async () => {
  const user = userEvent.setup();
  vi.mocked(api.createDictionary)
    .mockRejectedValueOnce(
      new ApiError({
        code: 'INTERNAL_ERROR',
        message: '服务内部出错了，请稍后再试',
        status: 500,
        requestId: 'req-73',
      }),
    )
    .mockRejectedValueOnce(
      new ApiError({
        code: 'VALIDATION_ERROR',
        message: '参数不对',
        status: 400,
        requestId: 'req-74',
        details: {
          field: 'name',
          message: '名字须为 1 到 40 个字符',
          retry_after_secs: null,
          detail: null,
        },
      }),
    );
  mount();
  await user.type(await screen.findByRole('textbox', { name: '名字' }), '生词');
  await pasteInto(user, '单词表', 'cancel');
  const send = async () =>
    user.click(within(screen.getByRole('dialog')).getByRole('button', { name: '创建' }));

  await send();
  const form = screen.getByRole('dialog');
  expect(await within(form).findByRole('alert')).toHaveTextContent('服务内部出错了，请稍后再试');

  await send();
  expect(await within(form).findByText('名字须为 1 到 40 个字符')).toBeInTheDocument();
  expect(within(form).queryByRole('alert')).not.toBeInTheDocument();
});

it('waits as long as the backend says after too many were made', async () => {
  const user = userEvent.setup();
  vi.mocked(api.createDictionary).mockRejectedValue(
    new ApiError({
      code: 'RATE_LIMITED',
      message: '这一个小时建的词典够多了，过一会儿再来',
      status: 429,
      requestId: 'req-72',
      details: { field: null, message: null, retry_after_secs: 300, detail: null },
    }),
  );
  mount();
  await user.type(await screen.findByRole('textbox', { name: '名字' }), '生词');
  await pasteInto(user, '单词表', 'cancel');
  await user.click(within(screen.getByRole('dialog')).getByRole('button', { name: '创建' }));

  expect(await screen.findByText('这一个小时建的词典够多了，过一会儿再来')).toBeInTheDocument();
  expect(await screen.findByText(/还要等 \d+ 秒/)).toBeInTheDocument();
});

it('closes without making anything', async () => {
  const user = userEvent.setup();
  const { onClose, onCreated } = mount();
  await user.type(await screen.findByRole('textbox', { name: '名字' }), '生词');
  await user.click(within(screen.getByRole('dialog')).getByRole('button', { name: '取消' }));

  expect(onClose).toHaveBeenCalledTimes(1);
  expect(api.createDictionary).not.toHaveBeenCalled();
  expect(onCreated).not.toHaveBeenCalled();
});

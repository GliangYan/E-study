import { screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { expect, it, vi } from 'vitest';
import { profile } from '@/test/fixtures';
import { renderApp } from '@/test/render';
import * as api from '@/shared/api/listening';

vi.mock('@/shared/api/listening', async (original) => ({
  ...(await original<typeof api>()),
  useListeningHome: () => ({ data: { records: [] } }),
  generate: vi.fn<typeof api.generate>(),
  reviewMistakes: vi.fn<typeof api.reviewMistakes>(),
}));

it('only asks for my role and starts a fresh round with a preset, custom role or blank', async () => {
  const user = userEvent.setup();
  const generate = vi.mocked(api.generate).mockRejectedValue(new Error('unavailable'));
  renderApp('/listening', { user: profile({ permissions: ['practice:listening:view'] }) });
  const begin = await screen.findByRole('button', { name: '开始听力' });
  expect(screen.getAllByRole('textbox')).toHaveLength(1);
  expect(screen.queryByText(/固定练习|账户累计|历史最佳|对方角色|场景或任务/)).toBeNull();
  await user.click(screen.getByRole('button', { name: '酒店前台' }));
  await user.click(within(screen.getByRole('group', { name: '听力难度' })).getByText('挑战'));
  await user.click(begin);
  expect(generate).toHaveBeenCalledWith(
    { role: '酒店前台', level: '挑战' },
    expect.any(AbortSignal),
  );
  expect(await screen.findByRole('alert')).toBeVisible();
  expect(screen.getByLabelText('我的角色')).toHaveValue('酒店前台');
  await user.click(screen.getByLabelText('清空角色'));
  await user.type(screen.getByLabelText('我的角色'), '图书管理员');
  await user.click(begin);
  expect(generate).toHaveBeenLastCalledWith(
    { role: '图书管理员', level: '挑战' },
    expect.any(AbortSignal),
  );
  await user.click(screen.getByLabelText('清空角色'));
  await user.click(begin);
  expect(generate).toHaveBeenLastCalledWith({ role: '', level: '挑战' }, expect.any(AbortSignal));
  expect(api.reviewMistakes).not.toHaveBeenCalled();
});

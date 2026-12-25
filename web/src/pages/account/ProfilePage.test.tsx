import { screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { useAuthStore } from '@/auth/store';
import { fetchMe, updateProfile } from '@/shared/api/auth';
import { API_CODES, ApiError } from '@/shared/api/envelope';
import { profile } from '@/test/fixtures';
import { renderApp } from '@/test/render';

vi.mock('@/shared/api/auth');

const fetchMeMock = vi.mocked(fetchMe);
const updateProfileMock = vi.mocked(updateProfile);

const ada = profile({ display_name: 'Ada', email: 'ada@example.com' });

beforeEach(() => {
  fetchMeMock.mockReset();
  updateProfileMock.mockReset();
});

describe('the profile page', () => {
  it('shows who is signed in, as the backend tells it now', async () => {
    fetchMeMock.mockResolvedValue(ada);
    renderApp('/account/profile', { user: profile() });

    expect(await screen.findByRole('textbox', { name: '显示名' })).toHaveValue('Ada');
    expect(screen.getByRole('textbox', { name: '邮箱' })).toHaveValue('ada@example.com');
    expect(fetchMeMock).toHaveBeenCalledTimes(1);
  });

  it('offers to try again when the profile cannot be loaded', async () => {
    const user = userEvent.setup();
    fetchMeMock
      .mockRejectedValueOnce(
        new ApiError({
          code: API_CODES.INTERNAL_ERROR,
          message: '服务内部出错了，请稍后再试',
          status: 500,
          requestId: 'req-10',
        }),
      )
      .mockResolvedValueOnce(ada);
    renderApp('/account/profile', { user: profile() });

    expect(await screen.findByText('服务内部出错了，请稍后再试')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: '重试' }));

    expect(await screen.findByRole('textbox', { name: '显示名' })).toHaveValue('Ada');
  });

  it('updates the profile', async () => {
    const user = userEvent.setup();
    fetchMeMock.mockResolvedValue(ada);
    updateProfileMock.mockResolvedValue({ ...ada, display_name: 'Ada Lovelace' });
    renderApp('/account/profile', { user: profile() });
    await screen.findByRole('textbox', { name: '显示名' });

    await user.clear(screen.getByRole('textbox', { name: '显示名' }));
    await user.type(screen.getByRole('textbox', { name: '显示名' }), 'Ada Lovelace');
    await user.click(screen.getByRole('button', { name: '保存' }));

    await waitFor(() =>
      expect(updateProfileMock).toHaveBeenCalledWith({
        display_name: 'Ada Lovelace',
        email: 'ada@example.com',
      }),
    );
    expect(await screen.findByText('资料已保存')).toBeInTheDocument();
    expect(useAuthStore.getState().user?.display_name).toBe('Ada Lovelace');
  });

  it('lets the email be left out', async () => {
    const user = userEvent.setup();
    fetchMeMock.mockResolvedValue(ada);
    updateProfileMock.mockResolvedValue({ ...ada, email: null });
    renderApp('/account/profile', { user: profile() });
    await screen.findByRole('textbox', { name: '邮箱' });

    await user.clear(screen.getByRole('textbox', { name: '邮箱' }));
    await user.click(screen.getByRole('button', { name: '保存' }));

    await waitFor(() =>
      expect(updateProfileMock).toHaveBeenCalledWith({ display_name: 'Ada', email: null }),
    );
  });

  it('shows which field was refused', async () => {
    const user = userEvent.setup();
    fetchMeMock.mockResolvedValue(ada);
    updateProfileMock.mockRejectedValue(
      new ApiError({
        code: 'VALIDATION_ERROR',
        message: '请求参数有误',
        status: 400,
        requestId: 'req-8',
        details: { field: 'email', message: '邮箱格式不正确' },
      }),
    );
    // The application knows what it knew before the attempt.
    renderApp('/account/profile', { user: ada });
    await screen.findByRole('textbox', { name: '邮箱' });

    await user.clear(screen.getByRole('textbox', { name: '邮箱' }));
    await user.type(screen.getByRole('textbox', { name: '邮箱' }), 'not-an-address');
    await user.click(screen.getByRole('button', { name: '保存' }));

    expect(await screen.findByText('邮箱格式不正确')).toBeInTheDocument();
    expect(useAuthStore.getState().user).toBe(ada);
  });
});

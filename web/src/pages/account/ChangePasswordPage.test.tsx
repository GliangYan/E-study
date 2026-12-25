import { screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { useAuthStore } from '@/auth/store';
import { changePassword } from '@/shared/api/auth';
import { ApiError } from '@/shared/api/envelope';
import { profile } from '@/test/fixtures';
import { renderApp } from '@/test/render';

vi.mock('@/shared/api/auth');

const changePasswordMock = vi.mocked(changePassword);

const OLD_PASSWORD = 'correct horse battery staple';
const NEW_PASSWORD = 'a different and longer passphrase';

const address = () => `${window.location.pathname}${window.location.search}`;

async function typePasswords(
  user: ReturnType<typeof userEvent.setup>,
  confirm: string = NEW_PASSWORD,
): Promise<void> {
  await user.type(screen.getByLabelText('原密码'), OLD_PASSWORD);
  await user.type(screen.getByLabelText('新密码'), NEW_PASSWORD);
  await user.type(screen.getByLabelText('确认新密码'), confirm);
}

beforeEach(() => {
  changePasswordMock.mockReset();
});

afterEach(() => {
  vi.useRealTimers();
});

describe('the page where a password is changed', () => {
  it('changes the password and goes back to where the user was going', async () => {
    const user = userEvent.setup();
    changePasswordMock.mockResolvedValue(null);
    renderApp('/account/password?from=%2Fsystem%2Fusers', {
      user: profile({ must_change_password: true, permissions: ['system:user:view'] }),
    });
    await screen.findByRole('button', { name: '修改密码' });

    await typePasswords(user);
    await user.click(screen.getByRole('button', { name: '修改密码' }));

    expect(await screen.findByRole('heading', { level: 1, name: '用户管理' })).toBeInTheDocument();
    expect(address()).toBe('/system/users');
    expect(changePasswordMock).toHaveBeenCalledWith({
      old_password: OLD_PASSWORD,
      new_password: NEW_PASSWORD,
    });
    expect(useAuthStore.getState().user?.must_change_password).toBe(false);
  });

  it('asks for the initial password to be changed before anything else', async () => {
    renderApp('/account/password', { user: profile({ must_change_password: true }) });

    expect(
      await screen.findByText('这是你第一次登录，请先换一个只有你自己知道的密码。'),
    ).toBeInTheDocument();
  });

  it('puts a wrong old password on its field', async () => {
    const user = userEvent.setup();
    changePasswordMock.mockRejectedValue(
      new ApiError({
        code: 'VALIDATION_ERROR',
        message: '请求参数有误',
        status: 400,
        requestId: 'req-6',
        details: { field: 'old_password', message: '原密码不正确' },
      }),
    );
    renderApp('/account/password', { user: profile({ must_change_password: true }) });
    await screen.findByRole('button', { name: '修改密码' });

    await typePasswords(user);
    await user.click(screen.getByRole('button', { name: '修改密码' }));

    expect(await screen.findByText('原密码不正确')).toBeInTheDocument();
    expect(address()).toBe('/account/password');
    expect(useAuthStore.getState().user?.must_change_password).toBe(true);
  });

  it('shows how long the account is locked after too many wrong tries', async () => {
    const user = userEvent.setup();
    changePasswordMock.mockRejectedValue(
      new ApiError({
        code: 'ACCOUNT_LOCKED',
        message: '账号已被锁定，请稍后再试',
        status: 423,
        requestId: 'req-7',
        details: { retry_after_secs: 42 },
      }),
    );
    renderApp('/account/password', { user: profile() });
    await screen.findByRole('button', { name: '修改密码' });

    await typePasswords(user);
    await user.click(screen.getByRole('button', { name: '修改密码' }));

    expect(await screen.findByText('还要等 42 秒')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: '修改密码' })).toBeDisabled();
  });

  it('refuses passwords that do not match', async () => {
    const user = userEvent.setup();
    renderApp('/account/password', { user: profile() });
    await screen.findByRole('button', { name: '修改密码' });

    await typePasswords(user, 'not the same as the other one');
    await user.click(screen.getByRole('button', { name: '修改密码' }));

    expect(await screen.findByText('两次输入的新密码不一致')).toBeInTheDocument();
    expect(changePasswordMock).not.toHaveBeenCalled();
  });

  it('refuses a short password', async () => {
    const user = userEvent.setup();
    renderApp('/account/password', { user: profile() });
    await screen.findByRole('button', { name: '修改密码' });

    await user.type(screen.getByLabelText('原密码'), OLD_PASSWORD);
    await user.type(screen.getByLabelText('新密码'), 'short');
    await user.tab();
    await user.click(screen.getByRole('button', { name: '修改密码' }));

    expect(await screen.findByText('新密码至少 8 位')).toBeInTheDocument();
    expect(changePasswordMock).not.toHaveBeenCalled();
  });
});

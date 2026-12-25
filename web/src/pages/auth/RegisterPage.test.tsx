import { screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { useAuthStore } from '@/auth/store';
import { login, register } from '@/shared/api/auth';
import { ApiError } from '@/shared/api/envelope';
import { profile, tokenPair } from '@/test/fixtures';
import { renderApp } from '@/test/render';

vi.mock('@/shared/api/auth');

const registerMock = vi.mocked(register);
const loginMock = vi.mocked(login);

const USERNAME = 'newcomer';
const PASSWORD = 'correct horse battery staple';

const address = () => `${window.location.pathname}${window.location.search}`;

async function typeSignUp(
  user: ReturnType<typeof userEvent.setup>,
  confirm: string = PASSWORD,
): Promise<void> {
  // The page loads its code when first asked for, so it is waited for here.
  await user.type(await screen.findByRole('textbox', { name: '用户名' }), USERNAME);
  await user.type(screen.getByLabelText('密码'), PASSWORD);
  await user.type(screen.getByLabelText('确认密码'), confirm);
}

beforeEach(() => {
  registerMock.mockReset();
  loginMock.mockReset();
});

describe('the sign-up page', () => {
  it('registers and signs in', async () => {
    const user = userEvent.setup();
    registerMock.mockResolvedValue({ id: 9, username: USERNAME, display_name: USERNAME });
    loginMock.mockResolvedValue(tokenPair({ user: profile({ username: USERNAME }) }));
    renderApp('/register', { user: null, status: 'anonymous' });
    await screen.findByRole('button', { name: '注册' });

    await typeSignUp(user);
    await user.click(screen.getByRole('button', { name: '注册' }));

    await waitFor(() => expect(address()).toBe('/home'));
    expect(registerMock).toHaveBeenCalledWith({ username: USERNAME, password: PASSWORD });
    expect(loginMock).toHaveBeenCalledWith({
      username: USERNAME,
      password: PASSWORD,
      captcha_id: null,
      captcha_code: null,
    });
    expect(useAuthStore.getState()).toMatchObject({
      status: 'authenticated',
      user: { username: USERNAME },
    });
  });

  it('takes the display name along when there is one', async () => {
    const user = userEvent.setup();
    registerMock.mockResolvedValue({ id: 9, username: USERNAME, display_name: '新手' });
    loginMock.mockResolvedValue(tokenPair());
    renderApp('/register', { user: null, status: 'anonymous' });
    await screen.findByRole('button', { name: '注册' });

    await typeSignUp(user);
    await user.type(screen.getByRole('textbox', { name: '显示名' }), ' 新手 ');
    await user.click(screen.getByRole('button', { name: '注册' }));

    await waitFor(() => expect(address()).toBe('/home'));
    expect(registerMock).toHaveBeenCalledWith({
      username: USERNAME,
      password: PASSWORD,
      display_name: '新手',
    });
  });

  it('shows which field was refused', async () => {
    const user = userEvent.setup();
    registerMock.mockRejectedValue(
      new ApiError({
        code: 'VALIDATION_ERROR',
        message: '请求参数有误',
        status: 400,
        requestId: 'req-3',
        details: { field: 'username', message: '用户名已被使用' },
      }),
    );
    renderApp('/register', { user: null, status: 'anonymous' });
    await typeSignUp(user);
    await user.click(screen.getByRole('button', { name: '注册' }));

    expect(await screen.findByText('用户名已被使用')).toBeInTheDocument();
    expect(address()).toBe('/register');
    expect(loginMock).not.toHaveBeenCalled();
  });

  it('says when sign-up is closed', async () => {
    const user = userEvent.setup();
    registerMock.mockRejectedValue(
      new ApiError({
        code: 'REGISTRATION_DISABLED',
        message: '本系统未开放自助注册，请联系管理员开通账号',
        status: 403,
        requestId: 'req-4',
      }),
    );
    renderApp('/register', { user: null, status: 'anonymous' });
    await typeSignUp(user);
    await user.click(screen.getByRole('button', { name: '注册' }));

    expect(
      await screen.findByText('本系统未开放自助注册，请联系管理员开通账号'),
    ).toBeInTheDocument();
  });

  it('does not ask for two different passwords', async () => {
    const user = userEvent.setup();
    renderApp('/register', { user: null, status: 'anonymous' });
    await screen.findByRole('button', { name: '注册' });

    await typeSignUp(user, 'something else entirely');
    await user.click(screen.getByRole('button', { name: '注册' }));

    expect(await screen.findByText('两次输入的密码不一致')).toBeInTheDocument();
    expect(registerMock).not.toHaveBeenCalled();
  });

  it('brings the destination back to sign-in when signing in does not work at once', async () => {
    const user = userEvent.setup();
    registerMock.mockResolvedValue({ id: 9, username: USERNAME, display_name: USERNAME });
    loginMock.mockRejectedValue(
      new ApiError({
        code: 'CAPTCHA_REQUIRED',
        message: '请输入验证码',
        status: 428,
        requestId: 'req-5',
      }),
    );
    renderApp('/register?from=%2Fsystem%2Fusers', { user: null, status: 'anonymous' });
    await screen.findByRole('button', { name: '注册' });

    await typeSignUp(user);
    await user.click(screen.getByRole('button', { name: '注册' }));

    expect(await screen.findByRole('heading', { level: 1, name: '登录' })).toBeInTheDocument();
    expect(address()).toBe('/login?from=%2Fsystem%2Fusers');
  });
});

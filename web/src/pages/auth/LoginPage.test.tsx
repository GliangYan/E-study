import { screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { useAuthStore } from '@/auth/store';
import { fetchCaptcha, login } from '@/shared/api/auth';
import { API_CODES, ApiError } from '@/shared/api/envelope';
import { profile, tokenPair } from '@/test/fixtures';
import { renderApp } from '@/test/render';

vi.mock('@/shared/api/auth');

const loginMock = vi.mocked(login);
const captchaMock = vi.mocked(fetchCaptcha);

const PASSWORD = 'correct horse battery staple';
const captchaOf = (id: string) => ({
  id,
  image: `<svg xmlns="http://www.w3.org/2000/svg">${id}</svg>`,
  expires_in: 300,
});

function refusedWith(
  code: string,
  message: string,
  status: number,
  details: unknown = null,
): ApiError {
  return new ApiError({ code, message, status, requestId: 'req-9', details });
}

const address = () => `${window.location.pathname}${window.location.search}`;

async function typeCredentials(user: ReturnType<typeof userEvent.setup>): Promise<void> {
  // The page loads its code when first asked for, so it is waited for here.
  await user.type(await screen.findByRole('textbox', { name: '用户名' }), 'ada');
  await user.type(screen.getByLabelText('密码'), PASSWORD);
}

beforeEach(() => {
  loginMock.mockReset();
  captchaMock.mockReset();
});

afterEach(() => {
  vi.useRealTimers();
});

describe('the sign-in page', () => {
  it('signs in and goes where the visitor was going', async () => {
    const user = userEvent.setup();
    loginMock.mockResolvedValue(
      tokenPair({ user: profile({ permissions: ['system:user:view'] }) }),
    );
    renderApp('/login?from=%2Fsystem%2Fusers', { user: null, status: 'anonymous' });
    await screen.findByRole('heading', { level: 1, name: '登录' });

    await typeCredentials(user);
    await user.click(screen.getByRole('button', { name: '登录' }));

    expect(await screen.findByRole('heading', { level: 1, name: '用户管理' })).toBeInTheDocument();
    expect(address()).toBe('/system/users');
  });

  it('goes to the home page when there was nowhere in particular to go', async () => {
    const user = userEvent.setup();
    loginMock.mockResolvedValue(tokenPair());
    renderApp('/login', { user: null, status: 'anonymous' });
    await screen.findByRole('button', { name: '登录' });

    await typeCredentials(user);
    await user.click(screen.getByRole('button', { name: '登录' }));

    await waitFor(() => expect(address()).toBe('/home'));
    expect(useAuthStore.getState()).toMatchObject({
      status: 'authenticated',
      user: { username: 'ada' },
    });
  });

  it('sends only what the backend needs, and no captcha while none is asked for', async () => {
    const user = userEvent.setup();
    loginMock.mockResolvedValue(tokenPair());
    renderApp('/login', { user: null, status: 'anonymous' });
    await screen.findByRole('button', { name: '登录' });

    expect(screen.queryByLabelText('验证码')).not.toBeInTheDocument();
    await typeCredentials(user);
    await user.click(screen.getByRole('button', { name: '登录' }));

    await waitFor(() => expect(loginMock).toHaveBeenCalledTimes(1));
    expect(vi.mocked(login).mock.calls[0]?.[0]).toEqual({
      username: 'ada',
      password: PASSWORD,
      captcha_id: null,
      captcha_code: null,
    });
    expect(captchaMock).not.toHaveBeenCalled();
  });

  it('asks for a captcha when the account needs one, and sends it along', async () => {
    const user = userEvent.setup();
    loginMock.mockRejectedValueOnce(refusedWith('CAPTCHA_REQUIRED', '请输入验证码', 428));
    captchaMock.mockResolvedValue(captchaOf('captcha-1'));
    loginMock.mockResolvedValueOnce(tokenPair());
    renderApp('/login', { user: null, status: 'anonymous' });
    await typeCredentials(user);
    await user.click(screen.getByRole('button', { name: '登录' }));

    const image = await screen.findByRole('img', { name: '验证码' });
    expect(image).toHaveAttribute('src', expect.stringContaining('data:image/svg+xml'));
    await user.type(screen.getByLabelText('验证码'), 'abcd');
    await user.click(screen.getByRole('button', { name: '登录' }));

    await waitFor(() => expect(address()).toBe('/home'));
    expect(loginMock).toHaveBeenLastCalledWith({
      username: 'ada',
      password: PASSWORD,
      captcha_id: 'captcha-1',
      captcha_code: 'abcd',
    });
  });

  it('refreshes the captcha image on click', async () => {
    const user = userEvent.setup();
    loginMock.mockRejectedValueOnce(refusedWith('CAPTCHA_REQUIRED', '请输入验证码', 428));
    captchaMock
      .mockResolvedValueOnce(captchaOf('captcha-1'))
      .mockResolvedValueOnce(captchaOf('captcha-2'));
    renderApp('/login', { user: null, status: 'anonymous' });
    await typeCredentials(user);
    await user.click(screen.getByRole('button', { name: '登录' }));
    await screen.findByRole('img', { name: '验证码' });

    await user.click(screen.getByRole('button', { name: '换一张验证码' }));

    await waitFor(() =>
      expect(screen.getByRole('img', { name: '验证码' }).getAttribute('src')).toContain(
        'captcha-2',
      ),
    );
    expect(captchaMock).toHaveBeenCalledTimes(2);
  });

  it('says when the captcha was wrong, and brings a new one', async () => {
    const user = userEvent.setup();
    loginMock
      .mockRejectedValueOnce(refusedWith('CAPTCHA_REQUIRED', '请输入验证码', 428))
      .mockRejectedValueOnce(refusedWith('INVALID_CAPTCHA', '验证码不正确', 400));
    captchaMock
      .mockResolvedValueOnce(captchaOf('captcha-1'))
      .mockResolvedValueOnce(captchaOf('captcha-2'));
    renderApp('/login', { user: null, status: 'anonymous' });
    await typeCredentials(user);
    await user.click(screen.getByRole('button', { name: '登录' }));
    await user.type(await screen.findByLabelText('验证码'), 'zzzz');
    await user.click(screen.getByRole('button', { name: '登录' }));

    // The backend names no field for this one; the page puts it on the captcha.
    expect(await screen.findAllByText('验证码不正确')).not.toEqual([]);
    expect(screen.getByLabelText('验证码')).toHaveValue('');
    await waitFor(() =>
      expect(screen.getByRole('img', { name: '验证码' }).getAttribute('src')).toContain(
        'captcha-2',
      ),
    );
    expect(address()).toBe('/login');
  });

  it('shows how long the account is locked, and waits that long', async () => {
    // The clock only looks real: it moves by itself, as everything that waits
    // in a browser expects it to, and the test moves it too, so that the
    // forty-two seconds do not have to pass.
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const user = userEvent.setup();
    loginMock.mockRejectedValue(
      refusedWith('ACCOUNT_LOCKED', '账号已被锁定，请稍后再试', 423, { retry_after_secs: 42 }),
    );
    renderApp('/login', { user: null, status: 'anonymous' });
    await typeCredentials(user);
    await user.click(screen.getByRole('button', { name: '登录' }));

    expect(await screen.findByText('账号已被锁定，请稍后再试')).toBeInTheDocument();
    expect(await screen.findByText('还要等 42 秒')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: '登录' })).toBeDisabled();

    await vi.advanceTimersByTimeAsync(10_000);
    expect(await screen.findByText('还要等 32 秒')).toBeInTheDocument();

    await vi.advanceTimersByTimeAsync(32_000);
    await waitFor(() => expect(screen.getByRole('button', { name: '登录' })).toBeEnabled());
    expect(screen.queryByText(/^还要等/)).not.toBeInTheDocument();
  });

  it('shows when too many attempts were made', async () => {
    const user = userEvent.setup();
    loginMock.mockRejectedValue(
      refusedWith('RATE_LIMITED', '请求过于频繁，请稍后再试', 429, { retry_after_secs: 3 }),
    );
    renderApp('/login', { user: null, status: 'anonymous' });
    await typeCredentials(user);
    await user.click(screen.getByRole('button', { name: '登录' }));

    expect(await screen.findByText('请求过于频繁，请稍后再试')).toBeInTheDocument();
    expect(screen.getByText('还要等 3 秒')).toBeInTheDocument();
  });

  it('keeps the form, and what was typed, when the credentials are wrong', async () => {
    const user = userEvent.setup();
    loginMock.mockRejectedValue(refusedWith('INVALID_CREDENTIALS', '用户名或密码不正确', 401));
    renderApp('/login', { user: null, status: 'anonymous' });
    await typeCredentials(user);
    await user.click(screen.getByRole('button', { name: '登录' }));

    expect(await screen.findByText('用户名或密码不正确')).toBeInTheDocument();
    expect(screen.getByRole('textbox', { name: '用户名' })).toHaveValue('ada');
    expect(screen.getByLabelText('密码')).toHaveValue(PASSWORD);
    expect(address()).toBe('/login');
    expect(useAuthStore.getState().status).toBe('anonymous');
  });

  it('quotes the request id of a failure the person cannot do anything about', async () => {
    const user = userEvent.setup();
    loginMock.mockRejectedValue(
      new ApiError({
        code: API_CODES.INTERNAL_ERROR,
        message: '服务内部出错了，请稍后再试',
        status: 500,
        requestId: 'req-77',
      }),
    );
    renderApp('/login', { user: null, status: 'anonymous' });
    await typeCredentials(user);
    await user.click(screen.getByRole('button', { name: '登录' }));

    expect(await screen.findByText('服务内部出错了，请稍后再试')).toBeInTheDocument();
    expect(screen.getByText('请求编号：req-77')).toBeInTheDocument();
  });

  it('says when the account is disabled', async () => {
    const user = userEvent.setup();
    loginMock.mockRejectedValue(refusedWith('ACCOUNT_DISABLED', '账号已被停用，请联系管理员', 403));
    renderApp('/login', { user: null, status: 'anonymous' });
    await typeCredentials(user);
    await user.click(screen.getByRole('button', { name: '登录' }));

    expect(await screen.findByText('账号已被停用，请联系管理员')).toBeInTheDocument();
  });

  it('sends a user on an initial password to change it, remembering where they were going', async () => {
    const user = userEvent.setup();
    loginMock.mockResolvedValue(tokenPair({ user: profile({ must_change_password: true }) }));
    renderApp('/login?from=%2Fsystem%2Fusers', { user: null, status: 'anonymous' });
    await typeCredentials(user);
    await user.click(screen.getByRole('button', { name: '登录' }));

    await waitFor(() => expect(address()).toBe('/account/password?from=%2Fsystem%2Fusers'));
  });

  it('sends somebody who is already signed in on their way', async () => {
    renderApp('/login', { user: profile() });

    await waitFor(() => expect(address()).toBe('/home'));
  });

  it('carries the destination over to sign-up and back', async () => {
    const user = userEvent.setup();
    renderApp('/login?from=%2Fsystem%2Fusers', { user: null, status: 'anonymous' });

    await user.click(await screen.findByRole('link', { name: '注册' }));

    // The address follows the click a moment later; on a busy machine that
    // moment is long enough to be seen.
    await waitFor(() => expect(address()).toBe('/register?from=%2Fsystem%2Fusers'));
  });
});

import type { LoginRequest } from '@/shared/api/types';

import { useQuery } from '@tanstack/react-query';
import { Button, Form, Input } from 'antd';
import { useState } from 'react';
import { Link, Navigate, useLocation, useNavigate } from 'react-router';

import { destinationFrom } from '@/auth/destination';
import { useAuthStore } from '@/auth/store';
import { fetchCaptcha, login } from '@/shared/api/auth';
import { API_CODES, isApiError, secondsToWait } from '@/shared/api/envelope';
import { PASSWORD_MAX_LENGTH, USERNAME_MAX_LENGTH } from '@/shared/limits';
import { ErrorAlert } from '@/shared/ui/ErrorAlert';
import { showRefusalOn } from '@/shared/ui/formErrors';
import { useWaiting } from '@/shared/ui/useWaiting';

import { AuthFrame } from './AuthFrame';
import { CaptchaField } from './CaptchaField';

interface SignInForm {
  username: string;
  password: string;
  captcha_code?: string;
}

export function LoginPage() {
  const navigate = useNavigate();
  const { search } = useLocation();
  const [form] = Form.useForm<SignInForm>();
  const [failure, setFailure] = useState<unknown>(null);
  const [submitting, setSubmitting] = useState(false);
  const { secondsLeft, waitFor } = useWaiting();
  // Asked for only when the backend asks: every captcha is a key the backend
  // keeps for five minutes, and nobody needs one until the backend says so.
  const captcha = useQuery({
    queryKey: ['captcha'],
    queryFn: () => fetchCaptcha(),
    enabled: false,
  });
  const store = useAuthStore();
  const whereTo = destinationFrom(search);

  const submit = async (values: SignInForm): Promise<void> => {
    setSubmitting(true);
    setFailure(null);
    const input: LoginRequest = {
      username: values.username.trim(),
      password: values.password,
      captcha_id: captcha.data?.id ?? null,
      captcha_code: values.captcha_code?.trim() || null,
    };
    try {
      const pair = await login(input);
      store.signIn(pair);
      // Waited for: it ends when the next page is there, and the button keeps
      // saying so meanwhile.
      await navigate(
        pair.user.must_change_password
          ? `/account/password?from=${encodeURIComponent(whereTo)}`
          : whereTo,
        { replace: true },
      );
    } catch (error) {
      const seconds = secondsToWait(error);
      if (seconds !== null) waitFor(seconds);
      if (isApiError(error) && error.code === API_CODES.CAPTCHA_REQUIRED) {
        // Nothing is wrong with what was typed; the backend wants more.
        void captcha.refetch();
      } else if (isApiError(error) && error.code === API_CODES.INVALID_CAPTCHA) {
        // The backend names no field for this; the captcha is all it can be
        // about. The answer is spent either way, so another is brought, and
        // the field is emptied and told in one go: setting a value on its own
        // would clear what was just said.
        void captcha.refetch();
        form.setFields([{ name: 'captcha_code', value: '', errors: [error.message] }]);
      } else if (!showRefusalOn(form, error)) {
        setFailure(error);
      }
    } finally {
      setSubmitting(false);
    }
  };

  if (store.status === 'authenticated') return <Navigate to={whereTo} replace />;

  const signUp = new URLSearchParams(search).has('from') ? `/register${search}` : '/register';

  return (
    <AuthFrame title="登录">
      {failure ? <ErrorAlert error={failure} /> : null}
      {captcha.isError && !captcha.data ? (
        <ErrorAlert error={captcha.error}>
          <Button onClick={() => void captcha.refetch()} loading={captcha.isFetching}>
            重试
          </Button>
        </ErrorAlert>
      ) : null}
      {secondsLeft > 0 ? <output className="wait-notice">还要等 {secondsLeft} 秒</output> : null}
      <Form<SignInForm>
        form={form}
        layout="vertical"
        requiredMark={false}
        onFinish={(values) => void submit(values)}
      >
        <Form.Item
          name="username"
          label="用户名"
          rules={[{ required: true, whitespace: true, message: '请输入用户名' }]}
        >
          <Input autoComplete="username" maxLength={USERNAME_MAX_LENGTH} />
        </Form.Item>
        <Form.Item name="password" label="密码" rules={[{ required: true, message: '请输入密码' }]}>
          <Input.Password autoComplete="current-password" maxLength={PASSWORD_MAX_LENGTH} />
        </Form.Item>
        {captcha.data ? (
          <CaptchaField
            captcha={captcha.data}
            refreshing={captcha.isFetching}
            onRefresh={() => void captcha.refetch()}
          />
        ) : null}
        <Button
          type="primary"
          htmlType="submit"
          block
          loading={submitting}
          disabled={secondsLeft > 0}
        >
          登录
        </Button>
      </Form>
      <p className="auth-links">
        <span>还没有账号？</span> <Link to={signUp}>注册</Link>
      </p>
    </AuthFrame>
  );
}

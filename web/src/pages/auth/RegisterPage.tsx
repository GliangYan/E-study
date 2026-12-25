import type { RegisterRequest } from '@/shared/api/types';

import { App, Button, Form, Input } from 'antd';
import { useState } from 'react';
import { Link, Navigate, useLocation, useNavigate } from 'react-router';

import { destinationFrom } from '@/auth/destination';
import { useAuthStore } from '@/auth/store';
import { login, register } from '@/shared/api/auth';
import {
  DISPLAY_NAME_MAX_LENGTH,
  PASSWORD_HINT,
  PASSWORD_MAX_LENGTH,
  PASSWORD_MIN_LENGTH,
  USERNAME_MAX_LENGTH,
  passwordTooShort,
} from '@/shared/limits';
import { ErrorAlert } from '@/shared/ui/ErrorAlert';
import { showRefusalOn } from '@/shared/ui/formErrors';

import { AuthFrame } from './AuthFrame';

interface SignUpForm {
  username: string;
  password: string;
  confirm_password: string;
  display_name?: string;
}

export function RegisterPage() {
  const navigate = useNavigate();
  const { search } = useLocation();
  const { message } = App.useApp();
  const [form] = Form.useForm<SignUpForm>();
  const [failure, setFailure] = useState<unknown>(null);
  const [submitting, setSubmitting] = useState(false);
  const store = useAuthStore();
  const whereTo = destinationFrom(search);

  const submit = async (values: SignUpForm): Promise<void> => {
    setSubmitting(true);
    setFailure(null);
    const username = values.username.trim();
    const input: RegisterRequest = {
      username,
      password: values.password,
      display_name: values.display_name?.trim() || undefined,
    };
    try {
      try {
        await register(input);
      } catch (error) {
        if (!showRefusalOn(form, error)) setFailure(error);
        return;
      }
      // An account is of no use without a session for it, so signing in is
      // tried at once with what was just typed. When the backend wants more
      // first — a captcha, a wait — the sign-in page is where that is seen to.
      const pair = await login({
        username,
        password: values.password,
        captcha_id: null,
        captcha_code: null,
      });
      store.signIn(pair);
      await navigate(
        pair.user.must_change_password
          ? `/account/password?from=${encodeURIComponent(whereTo)}`
          : whereTo,
        { replace: true },
      );
    } catch {
      message.success('注册成功，请登录');
      await navigate(`/login?from=${encodeURIComponent(whereTo)}`, { replace: true });
    } finally {
      setSubmitting(false);
    }
  };

  if (store.status === 'authenticated') return <Navigate to={whereTo} replace />;

  const signIn = new URLSearchParams(search).has('from') ? `/login${search}` : '/login';

  return (
    <AuthFrame title="注册">
      {failure ? <ErrorAlert error={failure} /> : null}
      <Form<SignUpForm>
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
        <Form.Item
          name="password"
          label="密码"
          extra={PASSWORD_HINT}
          rules={[
            { required: true, message: '请输入密码' },
            { min: PASSWORD_MIN_LENGTH, message: passwordTooShort('密码') },
          ]}
        >
          <Input.Password autoComplete="new-password" maxLength={PASSWORD_MAX_LENGTH} />
        </Form.Item>
        <Form.Item
          name="confirm_password"
          label="确认密码"
          dependencies={['password']}
          rules={[
            { required: true, message: '请再输入一次密码' },
            ({ getFieldValue }) => ({
              validator(_rule, value: string | undefined) {
                if (!value || getFieldValue('password') === value) return Promise.resolve();
                return Promise.reject(new Error('两次输入的密码不一致'));
              },
            }),
          ]}
        >
          <Input.Password autoComplete="new-password" maxLength={PASSWORD_MAX_LENGTH} />
        </Form.Item>
        <Form.Item name="display_name" label="显示名" extra="可不填，留空就用用户名">
          <Input maxLength={DISPLAY_NAME_MAX_LENGTH} />
        </Form.Item>
        <Button type="primary" htmlType="submit" block loading={submitting}>
          注册
        </Button>
      </Form>
      <p className="auth-links">
        <span>已经有账号？</span> <Link to={signIn}>登录</Link>
      </p>
    </AuthFrame>
  );
}

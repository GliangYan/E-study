import type { ChangePasswordRequest } from '@/shared/api/types';

import { App, Button, Form, Input, Typography } from 'antd';
import { useState } from 'react';
import { useLocation, useNavigate } from 'react-router';

import { destinationFrom } from '@/auth/destination';
import { useAuthStore } from '@/auth/store';
import { AuthFrame } from '@/pages/auth/AuthFrame';
import { changePassword } from '@/shared/api/auth';
import { secondsToWait } from '@/shared/api/envelope';
import {
  PASSWORD_HINT,
  PASSWORD_MAX_LENGTH,
  PASSWORD_MIN_LENGTH,
  passwordTooShort,
} from '@/shared/limits';
import { ErrorAlert } from '@/shared/ui/ErrorAlert';
import { showRefusalOn } from '@/shared/ui/formErrors';
import { useWaiting } from '@/shared/ui/useWaiting';

interface PasswordForm {
  old_password: string;
  new_password: string;
  confirm_password: string;
}

export function ChangePasswordPage() {
  const navigate = useNavigate();
  const { search } = useLocation();
  const { message } = App.useApp();
  const [form] = Form.useForm<PasswordForm>();
  const [failure, setFailure] = useState<unknown>(null);
  const [submitting, setSubmitting] = useState(false);
  const { secondsLeft, waitFor } = useWaiting();
  const store = useAuthStore();
  const onInitialPassword = store.user?.must_change_password === true;

  const submit = async (values: PasswordForm): Promise<void> => {
    setSubmitting(true);
    setFailure(null);
    const input: ChangePasswordRequest = {
      old_password: values.old_password,
      new_password: values.new_password,
    };
    try {
      await changePassword(input);
      // The backend kept this session and ended the others; what the
      // application knows about the user follows.
      if (store.user) store.setUser({ ...store.user, must_change_password: false });
      message.success('密码已修改，其他设备上的登录已退出');
      await navigate(destinationFrom(search), { replace: true });
    } catch (error) {
      const seconds = secondsToWait(error);
      if (seconds !== null) waitFor(seconds);
      if (!showRefusalOn(form, error)) setFailure(error);
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <AuthFrame title="修改密码" standalone={false}>
      {onInitialPassword ? (
        <Typography.Paragraph>
          这是你第一次登录，请先换一个只有你自己知道的密码。
        </Typography.Paragraph>
      ) : null}
      {failure ? <ErrorAlert error={failure} /> : null}
      {secondsLeft > 0 ? <output className="wait-notice">还要等 {secondsLeft} 秒</output> : null}
      <Form<PasswordForm>
        form={form}
        layout="vertical"
        requiredMark={false}
        onFinish={(values) => void submit(values)}
      >
        <Form.Item
          name="old_password"
          label="原密码"
          rules={[{ required: true, message: '请输入原密码' }]}
        >
          <Input.Password autoComplete="current-password" maxLength={PASSWORD_MAX_LENGTH} />
        </Form.Item>
        <Form.Item
          name="new_password"
          label="新密码"
          extra={PASSWORD_HINT}
          rules={[
            { required: true, message: '请输入新密码' },
            { min: PASSWORD_MIN_LENGTH, message: passwordTooShort('新密码') },
          ]}
        >
          <Input.Password autoComplete="new-password" maxLength={PASSWORD_MAX_LENGTH} />
        </Form.Item>
        <Form.Item
          name="confirm_password"
          label="确认新密码"
          dependencies={['new_password']}
          rules={[
            { required: true, message: '请再输入一次新密码' },
            ({ getFieldValue }) => ({
              validator(_rule, value: string | undefined) {
                if (!value || getFieldValue('new_password') === value) return Promise.resolve();
                return Promise.reject(new Error('两次输入的新密码不一致'));
              },
            }),
          ]}
        >
          <Input.Password autoComplete="new-password" maxLength={PASSWORD_MAX_LENGTH} />
        </Form.Item>
        <Button
          type="primary"
          htmlType="submit"
          block
          loading={submitting}
          disabled={secondsLeft > 0}
        >
          修改密码
        </Button>
      </Form>
    </AuthFrame>
  );
}

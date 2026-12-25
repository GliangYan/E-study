import type { UpdateProfileRequest } from '@/shared/api/types';

import { useQueryClient } from '@tanstack/react-query';
import { App, Button, Form, Input, Typography } from 'antd';
import { useState } from 'react';

import { AuthFrame } from '@/pages/auth/AuthFrame';
import { useAuthStore } from '@/auth/store';
import { ME_QUERY_KEY, useMe } from '@/auth/useMe';
import { updateProfile } from '@/shared/api/auth';
import { DISPLAY_NAME_MAX_LENGTH, EMAIL_MAX_LENGTH } from '@/shared/limits';
import { ErrorAlert } from '@/shared/ui/ErrorAlert';
import { showRefusalOn } from '@/shared/ui/formErrors';
import { FullscreenNotice } from '@/shared/ui/FullscreenNotice';

interface ProfileForm {
  display_name: string;
  email?: string;
}

export function ProfilePage() {
  const { message } = App.useApp();
  const queryClient = useQueryClient();
  const [form] = Form.useForm<ProfileForm>();
  const [failure, setFailure] = useState<unknown>(null);
  const [submitting, setSubmitting] = useState(false);
  const store = useAuthStore();
  const me = useMe();

  const submit = async (values: ProfileForm): Promise<void> => {
    setSubmitting(true);
    setFailure(null);
    const input: UpdateProfileRequest = {
      display_name: values.display_name.trim(),
      // Blank means there is no email.
      email: values.email?.trim() || null,
    };
    try {
      const updated = await updateProfile(input);
      store.setUser(updated);
      queryClient.setQueryData(ME_QUERY_KEY, updated);
      message.success('资料已保存');
    } catch (error) {
      if (!showRefusalOn(form, error)) setFailure(error);
    } finally {
      setSubmitting(false);
    }
  };

  if (me.isPending) return <FullscreenNotice>正在加载…</FullscreenNotice>;

  return (
    <AuthFrame title="个人资料" standalone={false}>
      {me.data ? (
        <>
          <Typography.Paragraph type="secondary">用户名：{me.data.username}</Typography.Paragraph>
          {failure ? <ErrorAlert error={failure} /> : null}
          <Form<ProfileForm>
            form={form}
            layout="vertical"
            requiredMark={false}
            initialValues={{
              display_name: me.data.display_name,
              email: me.data.email ?? undefined,
            }}
            onFinish={(values) => void submit(values)}
          >
            <Form.Item
              name="display_name"
              label="显示名"
              rules={[{ required: true, whitespace: true, message: '请输入显示名' }]}
            >
              <Input maxLength={DISPLAY_NAME_MAX_LENGTH} />
            </Form.Item>
            {/* What counts as an email is the backend's to say, and it says it on this field. */}
            <Form.Item name="email" label="邮箱" extra="可不填">
              <Input inputMode="email" maxLength={EMAIL_MAX_LENGTH} />
            </Form.Item>
            <Button type="primary" htmlType="submit" loading={submitting}>
              保存
            </Button>
          </Form>
        </>
      ) : (
        <ErrorAlert error={me.error}>
          <Button onClick={() => void me.refetch()} loading={me.isFetching}>
            重试
          </Button>
        </ErrorAlert>
      )}
    </AuthFrame>
  );
}

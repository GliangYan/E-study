import type { RoleView, UserView } from '@/shared/api/types';

import { useMutation } from '@tanstack/react-query';
import { Button, Drawer, Form, Input, Select, Typography } from 'antd';
import { useState } from 'react';

import { createUser, updateUser } from '@/shared/api/users';
import {
  DISPLAY_NAME_MAX_LENGTH,
  EMAIL_MAX_LENGTH,
  PASSWORD_MAX_LENGTH,
  PASSWORD_MIN_LENGTH,
  USERNAME_MAX_LENGTH,
  passwordTooShort,
} from '@/shared/limits';
import { ErrorAlert } from '@/shared/ui/ErrorAlert';
import { PasswordSuggestion } from '@/shared/ui/PasswordSuggestion';
import { showRefusalOn } from '@/shared/ui/formErrors';

import { roleOptions } from '../roleOptions';

interface UserForm {
  username: string;
  password: string;
  display_name?: string;
  email?: string;
  role_ids?: number[];
}

interface UserFormDrawerProps {
  /** The user whose name and address are being changed; `null` for an account being made. */
  user: UserView | null;
  /** What there is to give a new account. */
  roles: RoleView[];
  onClose: () => void;
  /** Once the backend has taken it. */
  onSaved: (user: UserView, created: boolean) => void;
}

/**
 * The form's id. Its save button sits in the footer of the drawer, outside the
 * form, and submits it by this — Enter in a field submits it as before.
 */
const FORM_ID = 'user-form';

/**
 * The one form of making an account and of changing what a user is called and
 * how they are reached. An account starts with a password its owner has to
 * change at the first sign-in, so there is no such thing here as setting
 * somebody's password for good.
 */
export function UserFormDrawer({ user, roles, onClose, onSaved }: UserFormDrawerProps) {
  const creating = user === null;
  const [form] = Form.useForm<UserForm>();
  const [failure, setFailure] = useState<unknown>(null);

  const save = useMutation({
    mutationFn: (values: UserForm) => {
      const displayName = values.display_name?.trim();
      const email = values.email?.trim() || null;
      if (user === null) {
        return createUser({
          username: values.username.trim(),
          password: values.password,
          display_name: displayName || undefined,
          email,
          role_ids: values.role_ids,
        });
      }
      // The backend refuses a user with no name: blank is never sent as one.
      return updateUser(user.id, { display_name: displayName ?? user.display_name, email });
    },
  });

  const submit = async (values: UserForm): Promise<void> => {
    setFailure(null);
    try {
      onSaved(await save.mutateAsync(values), creating);
    } catch (error) {
      if (!showRefusalOn(form, error)) setFailure(error);
    }
  };

  return (
    <Drawer
      title={creating ? '新建用户' : '编辑用户'}
      open
      onClose={onClose}
      size={440}
      // In the footer, as they are on every drawer: where they stay in reach.
      footer={
        <div className="form-actions">
          <Button onClick={onClose}>取消</Button>
          <Button type="primary" htmlType="submit" form={FORM_ID} loading={save.isPending}>
            保存
          </Button>
        </div>
      }
      // Closed, it is gone: the next user does not start from this one's form.
      destroyOnHidden
    >
      {failure ? <ErrorAlert error={failure} /> : null}
      {creating ? (
        <Typography.Paragraph>
          这个账号一开始用的就是下面的密码，第一次登录时必须改掉。
        </Typography.Paragraph>
      ) : null}
      <Form<UserForm>
        id={FORM_ID}
        form={form}
        layout="vertical"
        requiredMark={false}
        initialValues={
          creating ? undefined : { display_name: user.display_name, email: user.email ?? undefined }
        }
        onFinish={(values) => void submit(values)}
      >
        {creating ? (
          <>
            <Form.Item
              name="username"
              label="用户名"
              rules={[{ required: true, whitespace: true, message: '请输入用户名' }]}
            >
              <Input autoComplete="off" maxLength={USERNAME_MAX_LENGTH} />
            </Form.Item>
            <Form.Item
              name="password"
              label="初始密码"
              extra={
                <PasswordSuggestion
                  onGenerate={(password) => form.setFieldValue('password', password)}
                />
              }
              rules={[
                { required: true, message: '请设置初始密码' },
                { min: PASSWORD_MIN_LENGTH, message: passwordTooShort('初始密码') },
              ]}
            >
              <Input.Password autoComplete="new-password" maxLength={PASSWORD_MAX_LENGTH} />
            </Form.Item>
            <Form.Item name="display_name" label="显示名" extra="可不填，留空就用用户名">
              <Input maxLength={DISPLAY_NAME_MAX_LENGTH} />
            </Form.Item>
            <Form.Item name="email" label="邮箱" extra="可不填">
              <Input inputMode="email" maxLength={EMAIL_MAX_LENGTH} />
            </Form.Item>
            <Form.Item name="role_ids" label="角色" extra="可不填；都不选就没有角色">
              {/* A handful of roles, not hundreds: every option is in the page, and can be found in it. */}
              <Select
                mode="multiple"
                virtual={false}
                placeholder="选择角色"
                options={roleOptions(roles)}
              />
            </Form.Item>
          </>
        ) : (
          <>
            <Form.Item label="用户名">
              <Input value={user.username} disabled />
            </Form.Item>
            <Form.Item
              name="display_name"
              label="显示名"
              rules={[{ required: true, whitespace: true, message: '请输入显示名' }]}
            >
              <Input maxLength={DISPLAY_NAME_MAX_LENGTH} />
            </Form.Item>
            <Form.Item name="email" label="邮箱" extra="可不填">
              <Input inputMode="email" maxLength={EMAIL_MAX_LENGTH} />
            </Form.Item>
          </>
        )}
      </Form>
    </Drawer>
  );
}

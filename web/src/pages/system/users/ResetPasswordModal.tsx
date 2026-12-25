import type { UserView } from '@/shared/api/types';

import { useMutation } from '@tanstack/react-query';
import { Form, Input, Modal, Typography } from 'antd';
import { useState } from 'react';

import { resetUserPassword } from '@/shared/api/users';
import { PASSWORD_MAX_LENGTH, PASSWORD_MIN_LENGTH, passwordTooShort } from '@/shared/limits';
import { ErrorAlert } from '@/shared/ui/ErrorAlert';
import { PasswordSuggestion } from '@/shared/ui/PasswordSuggestion';
import { showRefusalOn } from '@/shared/ui/formErrors';

interface PasswordForm {
  new_password: string;
}

interface ResetPasswordModalProps {
  user: UserView;
  onClose: () => void;
  /** Once the backend has taken it. */
  onSaved: () => void;
}

/**
 * Sets the password a user signs in with next. It is theirs to change right
 * after: the backend signs them out everywhere, and holds them to changing it
 * at the next sign-in. So it is shown once here, to be passed on, and then
 * this is gone.
 */
export function ResetPasswordModal({ user, onClose, onSaved }: ResetPasswordModalProps) {
  const [form] = Form.useForm<PasswordForm>();
  const [failure, setFailure] = useState<unknown>(null);
  // The password while it is there to be passed on; cleared with the modal.
  const [toPassOn, setToPassOn] = useState<string | null>(null);

  const save = useMutation({
    mutationFn: (values: PasswordForm) => resetUserPassword(user.id, values.new_password),
  });

  const submit = async (values: PasswordForm): Promise<void> => {
    setFailure(null);
    try {
      await save.mutateAsync(values);
      setToPassOn(values.new_password);
      onSaved();
    } catch (error) {
      if (!showRefusalOn(form, error)) setFailure(error);
    }
  };

  return (
    <Modal
      title={`重置密码：${user.username}`}
      open
      onCancel={onClose}
      okText={toPassOn === null ? '重置密码' : '完成'}
      cancelText="取消"
      okButtonProps={toPassOn === null ? { danger: true } : undefined}
      cancelButtonProps={toPassOn === null ? undefined : { style: { display: 'none' } }}
      confirmLoading={save.isPending}
      onOk={() => (toPassOn === null ? form.submit() : onClose())}
      destroyOnHidden
    >
      {failure ? <ErrorAlert error={failure} /> : null}
      {toPassOn === null ? (
        <Form<PasswordForm>
          form={form}
          layout="vertical"
          requiredMark={false}
          onFinish={(values) => void submit(values)}
        >
          <Typography.Paragraph>
            {user.display_name} 在所有设备上都会退出登录，下次登录要用这个密码，并且要再改一次。
          </Typography.Paragraph>
          <Form.Item
            name="new_password"
            label="新密码"
            extra={
              <PasswordSuggestion
                onGenerate={(password) => form.setFieldValue('new_password', password)}
              />
            }
            rules={[
              { required: true, message: '请设置新密码' },
              { min: PASSWORD_MIN_LENGTH, message: passwordTooShort('新密码') },
            ]}
          >
            <Input.Password autoComplete="new-password" maxLength={PASSWORD_MAX_LENGTH} />
          </Form.Item>
        </Form>
      ) : (
        <>
          <Typography.Paragraph>
            密码已重置。请现在把它告诉 {user.display_name}，关掉这个窗口后它不再显示。
          </Typography.Paragraph>
          <Typography.Paragraph className="secret-to-pass-on">
            <Typography.Text copyable>{toPassOn}</Typography.Text>
          </Typography.Paragraph>
        </>
      )}
    </Modal>
  );
}

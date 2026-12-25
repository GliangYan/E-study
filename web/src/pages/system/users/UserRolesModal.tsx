import type { RoleView, UserView } from '@/shared/api/types';

import { useMutation } from '@tanstack/react-query';
import { Form, Modal, Select } from 'antd';
import { useState } from 'react';

import { setUserRoles } from '@/shared/api/users';
import { ErrorAlert } from '@/shared/ui/ErrorAlert';
import { showRefusalOn } from '@/shared/ui/formErrors';

import { roleOptions } from '../roleOptions';

interface RolesForm {
  role_ids: number[];
}

interface UserRolesModalProps {
  user: UserView;
  roles: RoleView[];
  onClose: () => void;
  /** Once the backend has taken it. */
  onSaved: (user: UserView) => void;
}

/**
 * Which roles a user holds — exactly these once saved, from their next
 * request on. Whether this may be done to this user is the backend's to say:
 * only a super administrator changes a super administrator's roles.
 */
export function UserRolesModal({ user, roles, onClose, onSaved }: UserRolesModalProps) {
  const [form] = Form.useForm<RolesForm>();
  const [failure, setFailure] = useState<unknown>(null);

  const save = useMutation({
    mutationFn: (values: RolesForm) => setUserRoles(user.id, values.role_ids),
  });

  const submit = async (values: RolesForm): Promise<void> => {
    setFailure(null);
    try {
      onSaved(await save.mutateAsync(values));
    } catch (error) {
      if (!showRefusalOn(form, error)) setFailure(error);
    }
  };

  return (
    <Modal
      title={`分配角色：${user.username}`}
      open
      onCancel={onClose}
      okText="保存"
      cancelText="取消"
      confirmLoading={save.isPending}
      onOk={() => form.submit()}
      destroyOnHidden
    >
      {failure ? <ErrorAlert error={failure} /> : null}
      <Form<RolesForm>
        form={form}
        layout="vertical"
        requiredMark={false}
        initialValues={{
          role_ids: roles.filter((role) => user.roles.includes(role.code)).map((role) => role.id),
        }}
        onFinish={(values) => void submit(values)}
      >
        <Form.Item
          name="role_ids"
          label="角色"
          extra="保存后从下一个请求起生效，不用重新登录。都不选就没有角色。"
        >
          {/* A handful of roles, not hundreds: every option is in the page, and can be found in it. */}
          <Select
            mode="multiple"
            virtual={false}
            placeholder="选择角色"
            options={roleOptions(roles)}
          />
        </Form.Item>
      </Form>
    </Modal>
  );
}

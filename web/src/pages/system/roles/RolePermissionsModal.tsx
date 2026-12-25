import type { RoleView } from '@/shared/api/types';

import { useMutation } from '@tanstack/react-query';
import { Modal, Typography } from 'antd';
import { useState } from 'react';

import { setRolePermissions } from '@/shared/api/roles';
import { ErrorAlert } from '@/shared/ui/ErrorAlert';

import { usePermissionTree } from '../usePermissionTree';
import { PermissionPicker } from './PermissionTree';
import { giveableCodes } from './giveableCodes';

interface RolePermissionsModalProps {
  role: RoleView;
  onClose: () => void;
  /** Once the backend has taken it. */
  onSaved: () => void;
}

/**
 * Exactly which permissions a role grants once saved, from the next request
 * of whoever holds it. What is ticked is what is sent, and what is sent is
 * all the role holds afterwards: unticking one takes it away.
 */
export function RolePermissionsModal({ role, onClose, onSaved }: RolePermissionsModalProps) {
  const [checked, setChecked] = useState<string[]>(role.permissions);
  const [failure, setFailure] = useState<unknown>(null);
  const permissions = usePermissionTree();

  // Nothing can be saved before the tree is there: what would be sent is a
  // list nobody has seen, and the backend would make the role hold exactly it.
  const ready = permissions.data !== undefined;

  const save = useMutation({
    // Only what the tree can give is sent: a permission the role held that has
    // been switched off since is not shown as ticked, so nobody could untick
    // it — and the backend would refuse the whole list for its sake.
    mutationFn: (codes: string[]) =>
      setRolePermissions(role.id, giveableCodes(permissions.data ?? [], codes)),
  });

  const submit = async (): Promise<void> => {
    setFailure(null);
    try {
      await save.mutateAsync(checked);
      onSaved();
    } catch (error) {
      setFailure(error);
    }
  };

  return (
    <Modal
      title={`分配权限：${role.name}`}
      open
      onCancel={onClose}
      okText="保存"
      cancelText="取消"
      okButtonProps={{ disabled: !ready }}
      confirmLoading={save.isPending}
      onOk={() => void submit()}
      width={520}
      // Closed, it is gone: the next role starts from what it holds, and not from this one's ticks.
      destroyOnHidden
    >
      {failure ? <ErrorAlert error={failure} /> : null}
      <Typography.Paragraph>
        保存后，持有这个角色的人从下一个请求起就按这里的勾选来，不用重新登录。
      </Typography.Paragraph>
      <PermissionPicker tree={permissions} checked={checked} onCheckedChange={setChecked} />
    </Modal>
  );
}

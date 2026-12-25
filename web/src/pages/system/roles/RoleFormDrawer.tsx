import type { DataScope, RoleView } from '@/shared/api/types';

import { useMutation } from '@tanstack/react-query';
import { Button, Drawer, Form, Input, Select, Switch } from 'antd';
import { useState } from 'react';

import { SUPER_ADMINISTRATOR_ROLE, createRole, updateRole } from '@/shared/api/roles';
import {
  ROLE_CODE_HINT,
  ROLE_CODE_MAX_LENGTH,
  ROLE_CODE_MIN_LENGTH,
  ROLE_CODE_PATTERN,
  ROLE_DESCRIPTION_MAX_LENGTH,
  ROLE_NAME_MAX_LENGTH,
  roleCodeTooShort,
} from '@/shared/limits';
import { ErrorAlert } from '@/shared/ui/ErrorAlert';
import { showRefusalOn } from '@/shared/ui/formErrors';

import { usePermissionTree } from '../usePermissionTree';
import { PermissionPicker } from './PermissionTree';

interface RoleForm {
  name: string;
  code: string;
  description?: string;
  data_scope: DataScope;
  enabled: boolean;
}

interface RoleFormDrawerProps {
  /** The role being changed; `null` for one being made. */
  role: RoleView | null;
  onClose: () => void;
  /**
   * Once the backend has taken it. Said of what was sent — by the name typed
   * here — and not of what the backend answered: the two are not always the
   * same words.
   */
  onSaved: (sent: { name: string; code: string }, created: boolean) => void;
}

const SCOPE_OPTIONS = [
  { value: 'SELF', label: '仅自己的数据' },
  { value: 'ALL', label: '全部数据' },
];

/**
 * The form's id. Its save button sits in the footer of the drawer, outside the
 * form, and submits it by this — Enter in a field submits it as before.
 */
const FORM_ID = 'role-form';

/** The hint under the menu of how far a role reaches. */
function scopeHint(role: RoleView | null): string | undefined {
  if (role?.code === SUPER_ADMINISTRATOR_ROLE) return '超级管理员的数据范围不能改。';
  if (role === null) return '一个人的数据范围，取他所有角色里最宽的那个。';
  return undefined;
}

/**
 * The one form of making a role and of changing what it is called, how far it
 * reaches, and whether it is switched on. A role's code is its own for good:
 * it is typed once, when the role is made.
 *
 * Permissions are given here as a role is made, and afterwards from the list
 * (`RolePermissionsModal`). Whether a role may be changed at all — a built-in
 * one is the super administrator's to change — is the backend's to say.
 */
export function RoleFormDrawer({ role, onClose, onSaved }: RoleFormDrawerProps) {
  const creating = role === null;
  const [form] = Form.useForm<RoleForm>();
  const [failure, setFailure] = useState<unknown>(null);
  const [checked, setChecked] = useState<string[]>([]);
  // The tree is asked for when a role is being made: the only time it is shown here.
  const permissions = usePermissionTree({ enabled: creating });

  const save = useMutation({
    mutationFn: (values: RoleForm) => {
      const description = values.description?.trim();
      if (role === null) {
        return createRole({
          name: values.name.trim(),
          code: values.code.trim(),
          description: description || undefined,
          data_scope: values.data_scope,
          permission_codes: checked,
        });
      }
      // What was not typed is left as it was; blank clears it.
      return updateRole(role.id, {
        name: values.name.trim(),
        description: description ?? role.description,
        data_scope: values.data_scope,
        enabled: values.enabled,
      });
    },
  });

  const submit = async (values: RoleForm): Promise<void> => {
    setFailure(null);
    try {
      await save.mutateAsync(values);
      onSaved(
        { name: values.name.trim(), code: role === null ? values.code.trim() : role.code },
        creating,
      );
    } catch (error) {
      if (!showRefusalOn(form, error)) setFailure(error);
    }
  };

  return (
    <Drawer
      title={creating ? '新建角色' : '编辑角色'}
      open
      onClose={onClose}
      // Wide enough for a permission's name, code and kind to stay on one line.
      size={520}
      // In the footer, where they stay in reach below a form that scrolls.
      footer={
        <div className="form-actions">
          <Button onClick={onClose}>取消</Button>
          <Button type="primary" htmlType="submit" form={FORM_ID} loading={save.isPending}>
            保存
          </Button>
        </div>
      }
      // Closed, it is gone: the next role does not start from this one's form.
      destroyOnHidden
    >
      {failure ? <ErrorAlert error={failure} /> : null}
      <Form<RoleForm>
        id={FORM_ID}
        form={form}
        layout="vertical"
        requiredMark={false}
        initialValues={
          creating
            ? { data_scope: 'SELF' }
            : {
                name: role.name,
                code: role.code,
                description: role.description || undefined,
                data_scope: role.data_scope,
                enabled: role.enabled,
              }
        }
        onFinish={(values) => void submit(values)}
      >
        <Form.Item
          name="name"
          label="名称"
          rules={[{ required: true, whitespace: true, message: '请输入名称' }]}
        >
          <Input maxLength={ROLE_NAME_MAX_LENGTH} />
        </Form.Item>
        <Form.Item
          name="code"
          label="角色码"
          extra={creating ? `${ROLE_CODE_HINT}。建好以后不能改。` : '建好以后不能改。'}
          rules={[
            { required: true, whitespace: true, message: '请输入角色码' },
            { min: ROLE_CODE_MIN_LENGTH, message: roleCodeTooShort('角色码') },
            { pattern: ROLE_CODE_PATTERN, message: ROLE_CODE_HINT },
          ]}
        >
          <Input disabled={!creating} autoComplete="off" maxLength={ROLE_CODE_MAX_LENGTH} />
        </Form.Item>
        <Form.Item name="description" label="说明" extra="可不填">
          <Input.TextArea rows={3} maxLength={ROLE_DESCRIPTION_MAX_LENGTH} />
        </Form.Item>
        <Form.Item
          name="data_scope"
          label="数据范围"
          extra={scopeHint(role)}
          rules={[{ required: true, message: '请选择数据范围' }]}
        >
          {/* Two choices: both are in the page, where either can be found. */}
          <Select
            virtual={false}
            disabled={role?.code === SUPER_ADMINISTRATOR_ROLE}
            options={SCOPE_OPTIONS}
          />
        </Form.Item>
        {creating ? null : (
          <Form.Item
            name="enabled"
            label="启用"
            valuePropName="checked"
            extra={role.is_builtin ? '内置的角色不能停用。' : undefined}
          >
            <Switch disabled={role.is_builtin} />
          </Form.Item>
        )}
        {creating ? (
          <Form.Item
            label="权限"
            extra="每一条权限都是单独的：勾了一个页面，不会连带它上面的操作。之后还能再改。"
          >
            <PermissionPicker tree={permissions} checked={checked} onCheckedChange={setChecked} />
          </Form.Item>
        ) : null}
      </Form>
    </Drawer>
  );
}

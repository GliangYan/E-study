import type {
  CreatePermission,
  PermissionKind,
  PermissionNode,
  UpdatePermission,
} from '@/shared/api/types';

import { DownOutlined } from '@ant-design/icons';
import { useMutation } from '@tanstack/react-query';
import { Button, Drawer, Form, Input, InputNumber, Select, Switch, TreeSelect } from 'antd';
import { useMemo, useState } from 'react';

import { createPermission, updatePermission } from '@/shared/api/permissions';
import {
  PERMISSION_CODE_HINT,
  PERMISSION_CODE_MAX_LENGTH,
  PERMISSION_CODE_PATTERN,
  PERMISSION_NAME_MAX_LENGTH,
  PERMISSION_PATH_MAX_LENGTH,
  PERMISSION_PATH_RULE,
} from '@/shared/limits';
import { ErrorAlert } from '@/shared/ui/ErrorAlert';
import { showRefusalOn } from '@/shared/ui/formErrors';

import { ICON_OPTIONS, KIND_OPTIONS } from '../permissionKinds';
import { placesOf, withDescendants } from './places';

interface PermissionForm {
  parent_id?: number;
  name: string;
  code: string;
  kind: PermissionKind;
  path?: string;
  icon?: string;
  sort_order?: number;
  enabled: boolean;
}

interface PermissionFormDrawerProps {
  /** The permission being changed; `null` for one being made. */
  permission: PermissionNode | null;
  /** The whole tree: what there is to sit under. */
  tree: PermissionNode[];
  /** Where a new one starts, when it was asked of a row. */
  parent: PermissionNode | null;
  onClose: () => void;
  /** Once the backend has taken it. Said of what was sent, by its name and its code. */
  onSaved: (sent: { name: string; code: string }, created: boolean) => void;
}

/**
 * The form's id. Its save button sits in the footer of the drawer, outside the
 * form, and submits it by this — Enter in a field submits it as before.
 */
const FORM_ID = 'permission-form';

/**
 * The one form of making a permission and of changing what it is called,
 * where it sits, and whether it is switched on.
 *
 * A permission's code and what it stands for — a page, an action, a bare
 * endpoint — are decided when it is made and never after: a route is guarded
 * by a code, not by a row. A page has a route, and nothing else has one; a
 * page without a route is refused here, before the backend is asked.
 *
 * What a switched-off permission keeps is sent on purpose: the backend reads a
 * request that leaves it out as "switch it on".
 */
export function PermissionFormDrawer({
  permission,
  tree,
  parent,
  onClose,
  onSaved,
}: PermissionFormDrawerProps) {
  const creating = permission === null;
  const [form] = Form.useForm<PermissionForm>();
  const [failure, setFailure] = useState<unknown>(null);
  // Followed as the type is chosen: a page has a route and an icon; nothing else does.
  const kind = Form.useWatch('kind', form) ?? permission?.kind ?? 'button';
  const isPage = kind === 'menu';

  // Drawn once per tree, not once per keystroke. A permission is no place for
  // itself, nor is anything under it.
  const places = useMemo(
    () => placesOf(tree, permission ? withDescendants(permission) : new Set()),
    [tree, permission],
  );

  const make = useMutation({ mutationFn: (input: CreatePermission) => createPermission(input) });
  const change = useMutation({
    mutationFn: (sent: { id: number; input: UpdatePermission }) =>
      updatePermission(sent.id, sent.input),
  });
  const saving = make.isPending || change.isPending;

  const submit = async (values: PermissionForm): Promise<void> => {
    setFailure(null);
    const name = values.name.trim();
    const parentId = values.parent_id ?? null;
    const sortOrder = values.sort_order ?? 0;
    try {
      if (permission === null) {
        const code = values.code.trim();
        await make.mutateAsync({
          parent_id: parentId,
          name,
          code,
          kind: values.kind,
          // Only a page has a route and an icon; for the rest the backend refuses either.
          ...(isPage ? { path: values.path?.trim() ?? '', icon: values.icon ?? null } : {}),
          sort_order: sortOrder,
        });
        onSaved({ name, code }, true);
        return;
      }
      await change.mutateAsync({
        id: permission.id,
        input: {
          parent_id: parentId,
          name,
          path: isPage ? (values.path?.trim() ?? '') : '',
          icon: isPage ? (values.icon ?? null) : null,
          sort_order: sortOrder,
          enabled: values.enabled,
        },
      });
      onSaved({ name, code: permission.code }, false);
    } catch (error) {
      if (!showRefusalOn(form, error)) setFailure(error);
    }
  };

  return (
    <Drawer
      title={creating ? '新建权限' : '编辑权限'}
      open
      onClose={onClose}
      size={520}
      footer={
        <div className="form-actions">
          <Button onClick={onClose}>取消</Button>
          <Button type="primary" htmlType="submit" form={FORM_ID} loading={saving}>
            保存
          </Button>
        </div>
      }
      // Closed, it is gone: the next permission does not start from this one's form.
      destroyOnHidden
    >
      {failure ? <ErrorAlert error={failure} /> : null}
      <Form<PermissionForm>
        id={FORM_ID}
        form={form}
        layout="vertical"
        requiredMark={false}
        initialValues={
          creating
            ? { parent_id: parent?.id, kind: 'button', sort_order: 0 }
            : {
                parent_id: permission.parent_id ?? undefined,
                name: permission.name,
                code: permission.code,
                kind: permission.kind,
                path: permission.path || undefined,
                icon: permission.icon || undefined,
                sort_order: permission.sort_order,
                enabled: permission.enabled,
              }
        }
        onFinish={(values) => void submit(values)}
      >
        <Form.Item name="parent_id" label="上级" extra="不选就在最上一层。">
          {/* A handful of places: every one is in the page where it can be found. */}
          <TreeSelect
            allowClear
            showSearch
            virtual={false}
            treeNodeFilterProp="searchText"
            treeDefaultExpandAll
            // As on the tree of the roles page: the caret is hidden from what
            // is read out, so that a place is named by its own name.
            switcherIcon={<DownOutlined aria-hidden="true" />}
            placeholder="最上一层"
            treeData={places}
          />
        </Form.Item>
        <Form.Item
          name="name"
          label="名称"
          rules={[{ required: true, whitespace: true, message: '请输入名称' }]}
        >
          <Input maxLength={PERMISSION_NAME_MAX_LENGTH} />
        </Form.Item>
        <Form.Item
          name="code"
          label="权限码"
          extra={
            creating
              ? `${PERMISSION_CODE_HINT}。建好以后不能改，用过的也不能再用。`
              : '建好以后不能改。'
          }
          rules={[
            { required: true, whitespace: true, message: '请输入权限码' },
            { pattern: PERMISSION_CODE_PATTERN, message: PERMISSION_CODE_HINT },
          ]}
        >
          <Input disabled={!creating} autoComplete="off" maxLength={PERMISSION_CODE_MAX_LENGTH} />
        </Form.Item>
        <Form.Item
          name="kind"
          label="类型"
          extra={
            isPage
              ? '页面在侧栏里有一项，要有路由。建好以后不能改。'
              : '操作是页面里的一个动作；接口不出现在界面上。建好以后不能改。'
          }
          rules={[{ required: true, message: '请选择类型' }]}
        >
          <Select virtual={false} disabled={!creating} options={KIND_OPTIONS} />
        </Form.Item>
        {isPage ? (
          <>
            <Form.Item
              name="path"
              label="路由"
              extra="这个页面的地址。"
              rules={[
                { required: true, whitespace: true, message: '请输入路由' },
                { pattern: /^\//, message: PERMISSION_PATH_RULE },
              ]}
            >
              <Input maxLength={PERMISSION_PATH_MAX_LENGTH} placeholder="/system/users" />
            </Form.Item>
            <Form.Item name="icon" label="图标" extra="侧栏里这一项前面的图标。不选就没有。">
              <Select allowClear virtual={false} options={ICON_OPTIONS} />
            </Form.Item>
          </>
        ) : null}
        <Form.Item name="sort_order" label="排序" extra="同一个上级下面，小的排在前面。">
          <InputNumber precision={0} style={{ width: '100%' }} />
        </Form.Item>
        {creating ? null : (
          <Form.Item name="enabled" label="启用" valuePropName="checked">
            <Switch />
          </Form.Item>
        )}
      </Form>
    </Drawer>
  );
}

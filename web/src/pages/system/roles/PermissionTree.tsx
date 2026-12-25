import type { UseQueryResult } from '@tanstack/react-query';
import type { ReactNode } from 'react';

import type { PermissionNode } from '@/shared/api/types';

import { DownOutlined } from '@ant-design/icons';
import { Tag, Tree, Typography } from 'antd';
import { useMemo } from 'react';

import { LoadFailure } from '@/shared/ui/LoadFailure';

import { KIND_NAMES } from '../permissionKinds';
import { giveableCodes } from './giveableCodes';

interface Entry {
  key: string;
  title: ReactNode;
  /** Switched off: there to be seen, and not to be given — the backend refuses it. */
  disabled: boolean;
  children?: Entry[];
}

/** What the tree is given: each permission under its name, with its code and what it is. */
function entriesOf(permissions: PermissionNode[]): Entry[] {
  return permissions.map((permission) => {
    const entry: Entry = {
      key: permission.code,
      disabled: !permission.enabled,
      title: (
        <span className="permission-entry">
          <span>{permission.name}</span>
          {/* Whole in its tooltip, for when the line cuts it short. */}
          <code title={permission.code}>{permission.code}</code>
          <Tag>{KIND_NAMES[permission.kind]}</Tag>
          {permission.enabled ? null : <Tag color="warning">已停用</Tag>}
        </span>
      ),
    };
    if (permission.children.length > 0) entry.children = entriesOf(permission.children);
    return entry;
  });
}

/**
 * The tree as the backend gave it; said to be on its way; or said to have
 * failed to come, with a way to ask again. Nothing can be ticked until it is
 * there.
 */
export function PermissionPicker({
  tree,
  checked,
  onCheckedChange,
}: {
  tree: UseQueryResult<PermissionNode[]>;
  checked: string[];
  onCheckedChange: (codes: string[]) => void;
}) {
  if (tree.isPending) return <Typography.Text type="secondary">正在加载权限…</Typography.Text>;
  if (tree.data) {
    return (
      <PermissionTree permissions={tree.data} checked={checked} onCheckedChange={onCheckedChange} />
    );
  }
  return <LoadFailure of={tree} />;
}

/**
 * The tree of permissions with a box by each, for giving some to a role.
 *
 * Every permission is its own (`checkStrictly`): a page does not bring the
 * buttons on it with it, and a button does not bring its page. To grant more
 * than was meant by way of a parent would be the worst mistake this page
 * could make.
 *
 * A permission that is switched off is shown, and cannot be ticked.
 */
export function PermissionTree({
  permissions,
  checked,
  onCheckedChange,
}: {
  permissions: PermissionNode[];
  /** The codes ticked. */
  checked: string[];
  onCheckedChange: (codes: string[]) => void;
}) {
  // Drawn once per tree, not once per tick of a box.
  const entries = useMemo(() => entriesOf(permissions), [permissions]);
  // Whatever is switched off is not ticked, whoever is said to hold it: it cannot be given.
  const tickable = useMemo(() => giveableCodes(permissions, checked), [permissions, checked]);

  return (
    <Tree
      className="permission-tree"
      checkable
      checkStrictly
      defaultExpandAll
      // The caret of a node that opens. It is hidden from what is read out:
      // the icon's own name, "caret-down", would otherwise come before the
      // node's in the name of the node.
      switcherIcon={<DownOutlined aria-hidden="true" />}
      treeData={entries}
      checkedKeys={{ checked: tickable, halfChecked: [] }}
      onCheck={(keys) => {
        const ticked = Array.isArray(keys) ? keys : keys.checked;
        onCheckedChange(ticked.map(String));
      }}
    />
  );
}

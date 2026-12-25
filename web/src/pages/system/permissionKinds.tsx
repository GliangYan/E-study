import type { PermissionKind } from '@/shared/api/types';

import { iconNamed, MENU_ICON_NAMES } from '@/layouts/menuIcons';

/** What a permission stands for in the interface, as it is read. */
export const KIND_NAMES: Record<PermissionKind, string> = {
  menu: '页面',
  button: '操作',
  api: '接口',
};

/** The kinds there are, for choosing one; in the order they are usually met. */
export const KIND_OPTIONS: { value: PermissionKind; label: string }[] = [
  { value: 'menu', label: KIND_NAMES.menu },
  { value: 'button', label: KIND_NAMES.button },
  { value: 'api', label: KIND_NAMES.api },
];

/** Every icon a page can be given, to choose one by: each with its picture. */
export const ICON_OPTIONS = MENU_ICON_NAMES.map((name) => ({
  value: name,
  label: (
    <span className="icon-option">
      {iconNamed(name)}
      <span>{name}</span>
    </span>
  ),
}));

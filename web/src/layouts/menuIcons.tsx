import {
  AppstoreOutlined,
  BarChartOutlined,
  CommentOutlined,
  FileTextOutlined,
  KeyOutlined,
  ReadOutlined,
  RedoOutlined,
  SafetyCertificateOutlined,
  SettingOutlined,
  TeamOutlined,
  UnorderedListOutlined,
  UserOutlined,
} from '@ant-design/icons';
import type { ReactNode } from 'react';

/** The icon every name nobody has drawn falls back to. */
export const DEFAULT_ICON = 'appstore';

/**
 * The icons a sidebar entry can be given by name, as the backend keeps the
 * name. A name says what the entry is — a user, a role, a log — never what
 * it looks like, so the picture can change without a migration.
 *
 * They are hidden from assistive technology: the name next to each says it.
 */
const ICONS: Record<string, ReactNode> = {
  appstore: <AppstoreOutlined aria-hidden="true" />,
  review: <RedoOutlined aria-hidden="true" />,
  book: <ReadOutlined aria-hidden="true" />,
  chart: <BarChartOutlined aria-hidden="true" />,
  setting: <SettingOutlined aria-hidden="true" />,
  user: <UserOutlined aria-hidden="true" />,
  role: <SafetyCertificateOutlined aria-hidden="true" />,
  key: <KeyOutlined aria-hidden="true" />,
  list: <UnorderedListOutlined aria-hidden="true" />,
  online: <TeamOutlined aria-hidden="true" />,
  file_text: <FileTextOutlined aria-hidden="true" />,
  comment: <CommentOutlined aria-hidden="true" />,
};

/** Every name there is an icon for, for whoever lets a person choose one. */
export const MENU_ICON_NAMES: readonly string[] = Object.freeze(Object.keys(ICONS));

/** The icon of that name; the usual one for a name there is none for; nothing for no name. */
export function iconNamed(name: string): ReactNode {
  if (!name) return null;
  return ICONS[name] ?? ICONS[DEFAULT_ICON];
}

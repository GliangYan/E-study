import type { MenuProps } from 'antd';

import { DownOutlined, KeyOutlined, LogoutOutlined, UserOutlined } from '@ant-design/icons';
import { Button, Dropdown } from 'antd';
import { useNavigate } from 'react-router';

import { PASSWORD_PATH } from '@/auth/destination';

/** The key of the one entry that is not a page to go to. */
const SIGN_OUT = 'sign-out';

// The icons are hidden from assistive technology: each entry is named in words.
const ENTRIES: MenuProps['items'] = [
  { key: '/account/profile', icon: <UserOutlined aria-hidden="true" />, label: '个人资料' },
  { key: PASSWORD_PATH, icon: <KeyOutlined aria-hidden="true" />, label: '修改密码' },
  { type: 'divider' },
  {
    key: SIGN_OUT,
    icon: <LogoutOutlined aria-hidden="true" />,
    label: '退出登录',
    danger: true,
  },
];

/** Whoever is signed in, by name, with the little that concerns only them. */
export function UserMenu({ name, onSignOut }: { name: string; onSignOut: () => Promise<void> }) {
  const navigate = useNavigate();

  const choose: MenuProps['onClick'] = ({ key }) => {
    if (key === SIGN_OUT) {
      void onSignOut();
      return;
    }
    void navigate(key);
  };

  return (
    <Dropdown
      menu={{ items: ENTRIES, onClick: choose }}
      trigger={['click']}
      placement="bottomRight"
    >
      <Button type="text" className="app-user">
        <UserOutlined aria-hidden="true" />
        <span className="app-user-name">{name}</span>
        <DownOutlined aria-hidden="true" />
      </Button>
    </Dropdown>
  );
}

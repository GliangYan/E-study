import type { MenuProps } from 'antd';
import { Dropdown } from 'antd';
import { DownOutlined } from '@ant-design/icons';
import {
  useEffect,
  useRef,
  useState,
  type RefObject,
  type Dispatch,
  type SetStateAction,
} from 'react';
import { Link, useLocation } from 'react-router';
import { isFolder, trailTo, type SidebarEntry } from './sidebar';

function childrenOf(entry: SidebarEntry): NonNullable<MenuProps['items']> {
  const items: NonNullable<MenuProps['items']> = entry.children.map((child) =>
    isFolder(child)
      ? { key: child.key, label: child.name, children: childrenOf(child) }
      : { key: child.key, label: <Link to={child.path ?? '/'}>{child.name}</Link> },
  );
  // The study session shares the review permission and has no menu row of its own.
  if (
    entry.code === 'vocab:study:view' &&
    entry.children.some((child) => child.path === '/vocab/review') &&
    !entry.children.some((child) => child.path === '/vocab/study')
  )
    items.unshift({ key: '/vocab/study', label: <Link to="/vocab/study">去学习</Link> });
  return items;
}

interface NavigationProps {
  entries: SidebarEntry[];
  open: number;
  setOpen: Dispatch<SetStateAction<number>>;
  hot: number;
  sceneRef?: RefObject<
    | { focus: (i: number) => void; hover: (i: number) => void; enter: (i: number) => void }
    | undefined
  >;
}

export function PageNavigation({ entries }: { entries: SidebarEntry[] }) {
  const [open, setOpen] = useState(-1);
  const { pathname } = useLocation();
  const root = trailTo(entries, pathname)[0];
  const hot = entries.findIndex((e) =>
    pathname === '/vocab/study' ? e.code === 'vocab:study:view' : e.key === root,
  );
  return <PrimaryNavigation entries={entries} hot={hot} open={open} setOpen={setOpen} />;
}

export function PrimaryNavigation({ entries, open, setOpen, hot, sceneRef }: NavigationProps) {
  const navigation = useRef<HTMLElement>(null);
  useEffect(() => {
    if (open >= 0)
      navigation.current?.children[open]?.scrollIntoView?.({ block: 'nearest', inline: 'nearest' });
  }, [open]);
  if (!entries.length) return null;
  return (
    <nav className="primary-nav" ref={navigation} aria-label="主导航">
      {entries.map((entry, i) => {
        const props = {
          className: (open >= 0 ? open : hot) === i ? 'is-hot' : '',
          onFocus: () => sceneRef?.current?.focus(i),
          onBlur: () => sceneRef?.current?.focus(open),
          onPointerEnter: () => sceneRef?.current?.hover(i),
          onPointerLeave: () => sceneRef?.current?.hover(-1),
        };
        return entry.path ? (
          <Link
            {...props}
            key={entry.key}
            to={entry.path}
            onClick={(e) => {
              if (!sceneRef?.current || e.metaKey || e.ctrlKey || e.altKey || e.shiftKey) return;
              e.preventDefault();
              sceneRef.current.enter(i);
            }}
          >
            {entry.name}
          </Link>
        ) : (
          <Dropdown
            key={entry.key}
            trigger={['click']}
            placement="bottom"
            open={open === i}
            onOpenChange={(next) => setOpen((current) => (next ? i : current === i ? -1 : current))}
            menu={{ items: childrenOf(entry), onClick: () => setOpen(-1) }}
          >
            <button type="button" {...props} aria-haspopup="menu" aria-expanded={open === i}>
              {entry.name}
              <DownOutlined aria-hidden="true" />
            </button>
          </Dropdown>
        );
      })}
    </nav>
  );
}

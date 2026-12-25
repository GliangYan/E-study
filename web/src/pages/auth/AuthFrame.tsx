import { Backdrop } from '@/shared/space/Backdrop';
import { Brand } from '@/layouts/Brand';
import type { ReactNode } from 'react';
import { Typography } from 'antd';

/** Only the standalone forms need a brand. Account pages already have the app header. */
export function AuthFrame({
  title,
  children,
  standalone = true,
}: {
  title: string;
  children: ReactNode;
  standalone?: boolean;
}) {
  return (
    <>
      {standalone && <Backdrop kind="tiles" />}
      <main className={standalone ? 'page auth-page' : 'page narrow-page'}>
        {standalone ? (
          <div className="auth-intro">
            <div className="app-brand">
              <Brand />
            </div>
            <p>语言通向世界的阶梯</p>
            <span lang="en">A Stairway to the World</span>
          </div>
        ) : null}
        <div className="account-sheet">
          <Typography.Title level={1}>{title}</Typography.Title>
          {children}
        </div>
      </main>
    </>
  );
}

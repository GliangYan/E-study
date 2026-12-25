import type { ReactNode, Ref } from 'react';

export function PracticeFrame({ children, ref }: { children: ReactNode; ref?: Ref<HTMLElement> }) {
  return (
    <main className="page practice" aria-label="情景对话" ref={ref}>
      {children}
    </main>
  );
}

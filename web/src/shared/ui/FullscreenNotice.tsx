import { Spin } from 'antd';

/**
 * The whole page, while there is nothing to show but that there is something
 * to wait for.
 *
 * The text is an `<output>` element: it is what assistive technology reads
 * out when a page changes on its own, which is exactly what happens here.
 */
export function FullscreenNotice({ children }: { children: string }) {
  return (
    <main className="page page--centered" aria-busy="true">
      <Spin size="large" />
      <output style={{ display: 'block', marginTop: 16 }}>{children}</output>
    </main>
  );
}

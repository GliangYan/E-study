import { useEffect, useRef } from 'react';
import './backdrop.css';

export function Backdrop({ kind }: { kind: 'tiles' | 'orbit' }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const element = canvas.current;
    if (!element || typeof WebGL2RenderingContext === 'undefined') return undefined;
    const viewport = window.matchMedia('(min-width: 760px)');
    let controller: AbortController | undefined;
    function update() {
      controller?.abort();
      if (!element || (kind === 'orbit' && !viewport.matches)) return;
      controller = new AbortController();
      const { signal } = controller;
      const module = kind === 'tiles' ? import('./tiles') : import('./orbit');
      void module
        .then(({ mount }) => {
          return signal.aborted ? undefined : mount(element, signal);
        })
        .catch(() => {
          // The CSS panorama is also available when WebGL or a texture fails.
          if (!signal.aborted) controller?.abort();
        });
    }
    update();
    viewport.addEventListener('change', update);
    return () => {
      viewport.removeEventListener('change', update);
      controller?.abort();
    };
  }, [kind]);
  return <canvas ref={canvas} aria-hidden="true" className={'backdrop backdrop--' + kind} />;
}

import { WebGLRenderer } from 'three';

/** A decorative canvas never needs to drive the page's refresh rate. */
export function backgroundRenderer(canvas: HTMLCanvasElement, signal: AbortSignal, fps: number) {
  const renderer = new WebGLRenderer({
    canvas,
    alpha: true,
    antialias: true,
    powerPreference: 'low-power',
  });
  const reduce = matchMedia('(prefers-reduced-motion: reduce)');
  let handle = 0,
    elapsed = 0,
    last = 0;
  const stop = () => {
    window.clearTimeout(handle);
    last = 0;
  };
  signal.addEventListener('abort', () => {
    stop();
    renderer.dispose();
    canvas.classList.remove('is-ready');
  });
  function start(draw: (time: number, dt: number, reduced: boolean) => void) {
    const tick = () => {
      if (document.hidden || signal.aborted) return;
      const now = performance.now();
      const dt = last ? Math.min((now - last) / 1000, 0.1) : 0;
      last = now;
      elapsed += dt;
      draw(elapsed, dt, reduce.matches);
      canvas.classList.add('is-ready');
      if (!reduce.matches) handle = window.setTimeout(tick, 1000 / fps);
    };
    const refresh = () => {
      stop();
      const w = canvas.clientWidth,
        h = canvas.clientHeight;
      if (!w || !h) return;
      const ratio = Math.min(window.devicePixelRatio, 1.25, Math.sqrt(1500000 / (w * h)));
      renderer.setSize(w * ratio, h * ratio, false);
      tick();
    };
    const observer = new ResizeObserver(refresh);
    observer.observe(canvas);
    signal.addEventListener('abort', () => observer.disconnect());
    reduce.addEventListener('change', refresh, { signal });
    document.addEventListener('visibilitychange', refresh, { signal });
  }
  return { renderer, start };
}

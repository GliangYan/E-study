import * as T from 'three';
import { settings } from './config';
import type { Rig } from './camera';
import type { Flight } from './stateMachine';

export function interactions(
  canvas: HTMLCanvasElement,
  rig: Rig,
  f: Flight,
  globe: T.Mesh,
  models: T.Group[],
  labels: (HTMLElement | null)[],
  enter: (index: number) => void,
  wake: () => void,
  signal: AbortSignal,
) {
  const { controls } = rig;
  const ray = new T.Raycaster(),
    mouse = new T.Vector2();
  const { threshold, intentDelay } = settings.interaction;
  const contacts = new Set<number>();
  let press: { x: number; y: number; index: number; button: number } | undefined;
  let stationary: PointerEvent | undefined, last: PointerEvent | undefined;
  let pending: number | undefined;
  let previous = 0,
    wheel = false,
    lastHit = 0;
  function cancelIntent() {
    window.clearTimeout(pending);
    pending = undefined;
    last = undefined;
  }
  function hit(e: PointerEvent) {
    // Text is visually projected on the canvas. Route its taps through the
    // same pointer threshold as the mesh, including when a drag starts on it.
    if (f.state === 'NAVIGATION') {
      const caption = labels.findIndex((el) => {
        if (!el) return false;
        const r = el.getBoundingClientRect();
        return (
          e.clientX >= r.left && e.clientX <= r.right && e.clientY >= r.top && e.clientY <= r.bottom
        );
      });
      if (caption >= 0) return caption;
    }
    const r = canvas.getBoundingClientRect();
    mouse.set((2 * (e.clientX - r.left)) / r.width - 1, 1 - (2 * (e.clientY - r.top)) / r.height);
    ray.setFromCamera(mouse, rig.camera);
    const first = ray.intersectObjects([globe, ...models], true)[0];
    return first
      ? models.findIndex((rock) => rock.getObjectById(first.object.id) !== undefined)
      : -1;
  }
  function hover(i: number) {
    if (f.hover !== i) wake();
    f.hover = i;
    canvas.style.cursor = i >= 0 ? 'pointer' : 'grab';
  }
  function explore() {
    cancelIntent();
    press = stationary = undefined;
    hover(-1);
    f.explore();
    wake();
  }
  const capture = { capture: true, signal };
  canvas.addEventListener(
    'pointerdown',
    (e) => {
      if (f.locked) return;
      cancelIntent();
      stationary = undefined;
      hover(-1);
      rig.stopDolly();
      contacts.add(e.pointerId);
      if (contacts.size > 1 || e.button !== 0) {
        explore();
        return;
      }
      press = { x: e.clientX, y: e.clientY, index: hit(e), button: e.button };
    },
    capture,
  );
  canvas.addEventListener(
    'pointermove',
    (e) => {
      if (f.locked) return;
      if (contacts.has(e.pointerId)) {
        if (press && Math.hypot(e.clientX - press.x, e.clientY - press.y) < threshold) {
          // OrbitControls has recorded the starting point. Ignore click jitter.
          e.stopImmediatePropagation();
          return;
        }
        if (press) explore();
        wake();
        return;
      }
      if (contacts.size || e.pointerType !== 'mouse' || e.buttons !== 0) return;
      stationary = e;
      hover(hit(e));
      if (f.playing && f.state !== 'EXPLORE') rig.pointer.copy(mouse);
      if (!last) last = e;
      if (Math.hypot(e.clientX - last.clientX, e.clientY - last.clientY) < threshold) return;
      last = e;
      if (f.state === 'NAVIGATION' || f.state === 'TRANSITION_TO_NAV' || f.state === 'EXPLORE') {
        f.move();
      } else if (
        pending === undefined &&
        (f.state === 'IDLE' || f.state === 'TRANSITION_TO_IDLE')
      ) {
        pending = window.setTimeout(() => {
          pending = undefined;
          if (!contacts.size && (f.state === 'IDLE' || f.state === 'TRANSITION_TO_IDLE')) {
            f.activity();
            wake();
          }
        }, intentDelay);
      }
    },
    capture,
  );
  function release(e: PointerEvent) {
    if (!contacts.delete(e.pointerId)) return;
    const tap = press;
    press = undefined;
    if (contacts.size || !tap || e.type !== 'pointerup' || f.locked) return;
    f.dragging = false;
    if (tap.button !== e.button || Math.hypot(e.clientX - tap.x, e.clientY - tap.y) >= threshold)
      return;
    if (tap.index >= 0 && hit(e) === tap.index) enter(tap.index);
    else if (tap.index < 0 && f.state !== 'EXPLORE') f.activity();
    wake();
  }
  canvas.addEventListener('pointerup', release, capture);
  canvas.addEventListener('pointercancel', release, capture);
  canvas.addEventListener(
    'wheel',
    () => {
      if (!f.locked && !contacts.size) {
        explore();
        wheel = true;
        rig.wheelStart();
      }
    },
    { ...capture, passive: true },
  );
  canvas.addEventListener(
    'pointerleave',
    () => {
      cancelIntent();
      stationary = undefined;
      hover(-1);
      rig.pointer.set(0, 0);
    },
    { signal },
  );
  function start() {
    f.dragging = true;
    wake();
  }
  function end() {
    if (wheel) {
      rig.wheelEnd();
      wheel = false;
    }
    f.dragging = false;
    wake();
  }
  controls.addEventListener('start', start);
  controls.addEventListener('end', end);
  controls.connect(canvas);
  signal.addEventListener(
    'abort',
    () => {
      cancelIntent();
      controls.removeEventListener('start', start);
      controls.removeEventListener('end', end);
      controls.dispose();
    },
    { once: true },
  );
  return () => {
    // Orbiting rocks can move away from a stationary mouse. A stale hit
    // must not pin the exploration timer indefinitely.
    if (
      stationary &&
      !contacts.size &&
      !f.locked &&
      ((previous < 1 && f.blend === 1) ||
        (f.state === 'EXPLORE' && f.hover >= 0 && f.clock - lastHit > 0.12))
    ) {
      lastHit = f.clock;
      hover(hit(stationary));
    }
    previous = f.blend;
  };
}

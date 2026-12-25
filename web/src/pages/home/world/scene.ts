import * as T from 'three';
import { EffectComposer } from 'three/examples/jsm/postprocessing/EffectComposer.js';
import { RenderPass } from 'three/examples/jsm/postprocessing/RenderPass.js';
import { UnrealBloomPass } from 'three/examples/jsm/postprocessing/UnrealBloomPass.js';
import { OutputPass } from 'three/examples/jsm/postprocessing/OutputPass.js';
import { settings } from './config';
import { cameraRig } from './camera';
import { planet } from './planet';
import { staircase } from './rocks';
import { space } from './space';
import { Flight } from './stateMachine';
import { interactions } from './interaction';
import { layout } from './staircase';
import { lighting } from './lighting';
import { loadAssets } from './assets';
import { quality } from './performance';

export async function createScene(
  canvas: HTMLCanvasElement,
  signal: AbortSignal,
  reduced: boolean,
  labels: (HTMLElement | null)[],
  folders: boolean[],
  highlight: (index: number) => void,
  navigate: (index: number) => void,
) {
  const host = canvas.parentElement;
  if (!host || signal.aborted) return undefined;
  const renderer = new T.WebGLRenderer({ canvas, alpha: false });
  renderer.toneMapping = T.ACESFilmicToneMapping;
  renderer.toneMappingExposure = settings.light.exposure;
  const hdr =
    renderer.extensions.has('EXT_color_buffer_float') ||
    renderer.extensions.has('EXT_color_buffer_half_float');
  const compact =
    !hdr ||
    canvas.clientWidth < 640 ||
    navigator.hardwareConcurrency <= 4 ||
    renderer.capabilities.maxTextureSize < 4096;
  const assets = await loadAssets(renderer, compact, folders.length).catch((error: unknown) => {
    renderer.dispose();
    throw error;
  });
  if (signal.aborted) {
    renderer.dispose();
    return undefined;
  }
  const { day, night, normal, sea, clouds, map, normalMap, arm, panorama, stars, models } = assets;
  const scene = new T.Scene();
  const rig = cameraRig(reduced);
  const flight = new Flight();
  flight.playing = !reduced;
  if (reduced) {
    flight.activity();
    flight.tick(0);
  }
  const { sun, lights } = lighting();
  const earth = planet(day, night, normal, sea, clouds, sun);
  const rocks = staircase(models, map, normalMap, arm);
  const position = layout(rig, earth.frame, rocks, labels);
  const sky = space(panorama, stars);
  scene.add(earth.frame, rocks.group, sky.group, ...lights);
  const composer = new EffectComposer(
    renderer,
    hdr ? undefined : new T.WebGLRenderTarget(1, 1, { type: T.UnsignedByteType }),
  );
  const bloom = new UnrealBloomPass(new T.Vector2(1, 1), ...settings.light.bloom);
  const pass = new RenderPass(scene, rig.camera);
  const output = new OutputPass();
  composer.addPass(pass);
  if (!compact) composer.addPass(bloom);
  composer.addPass(output);
  const qualityLevel = quality(compact);
  let frame = 0,
    last = 0,
    visible = true,
    done = false;
  const resize = () => {
    const w = Math.max(1, canvas.clientWidth),
      h = Math.max(1, canvas.clientHeight);
    const ratio = qualityLevel.ratio(w, h);
    sky.pixelRatio.value = ratio;
    renderer.setPixelRatio(ratio);
    renderer.setSize(w, h, false);
    composer.setPixelRatio(ratio);
    composer.setSize(w, h);
    bloom.enabled = qualityLevel.bloom();
    rig.resize(w, h);
  };
  function schedule() {
    if (done || signal.aborted || document.hidden || !visible || frame) return;
    last = performance.now();
    frame = requestAnimationFrame(draw);
  }
  function enter(index: number) {
    const model = models[index];
    if (flight.locked || flight.dragging || !model) return;
    if (folders[index]) {
      // Opening a directory keeps the camera and its controls alive.
      flight.activity();
      navigate(index);
      schedule();
      return;
    }
    rig.capture(model.position);
    flight.enter(index);
    schedule();
  }
  const refresh = interactions(
    canvas,
    rig,
    flight,
    earth.globe,
    models,
    labels,
    enter,
    schedule,
    signal,
  );
  let highlighted = -1;
  function draw(now: number) {
    frame = 0;
    if (signal.aborted || document.hidden || !visible || done) return;
    const dt = Math.max(0, Math.min(0.1, (now - last) * 0.001));
    last = now;
    flight.tick(dt);
    earth.spin(flight.clock);
    sky.update(flight.phase, flight.blend);
    rig.update(dt, flight);
    position(flight, dt);
    refresh();
    if (highlighted !== flight.highlighted) {
      highlighted = flight.highlighted;
      highlight(highlighted);
    }
    if (flight.locked) {
      rig.advance(flight.approach);
      canvas.style.opacity = String(1 - T.MathUtils.smoothstep(flight.approach, 0.42, 1));
    }
    if (host && host.dataset.phase !== flight.state) host.dataset.phase = flight.state;
    if (qualityLevel.sample(dt)) resize();
    composer.render(dt);
    if (flight.arrived) {
      done = true;
      navigate(flight.selected);
      return;
    }
    if (flight.playing || flight.locked) frame = requestAnimationFrame(draw);
  }
  function sync() {
    cancelAnimationFrame(frame);
    frame = 0;
    schedule();
  }
  const sizeObserver = new ResizeObserver(() => {
    resize();
    schedule();
  });
  sizeObserver.observe(canvas);
  const viewport = new IntersectionObserver(
    (entries) => {
      visible = !!entries[0]?.isIntersecting;
      sync();
    },
    { rootMargin: '-1px 0px' },
  );
  viewport.observe(canvas);
  document.addEventListener('visibilitychange', sync, { signal });
  signal.addEventListener(
    'abort',
    () => {
      cancelAnimationFrame(frame);
      sizeObserver.disconnect();
      viewport.disconnect();
      const resources = new Set<T.BufferGeometry | T.Material>();
      scene.traverse((o) => {
        if (o instanceof T.Mesh || o instanceof T.Points || o instanceof T.Line) {
          if (o.geometry instanceof T.BufferGeometry) resources.add(o.geometry);
          if (o.material instanceof T.Material) resources.add(o.material);
        }
      });
      resources.forEach((r) => r.dispose());
      for (const tex of [day, night, normal, sea, clouds, map, normalMap, arm, panorama])
        tex.dispose();
      bloom.dispose();
      output.dispose();
      composer.dispose();
      renderer.dispose();
    },
    { once: true },
  );
  resize();
  draw(performance.now());
  return {
    enter,
    activity() {
      flight.activity();
      schedule();
    },
    focus(index: number) {
      flight.focus = index;
      if (index >= 0) flight.activity();
      schedule();
    },
    hover(index: number) {
      flight.hover = index;
      if (index >= 0 && flight.state !== 'EXPLORE') flight.activity();
      schedule();
    },
    reset() {
      if (!flight.locked) {
        flight.reset();
        schedule();
      }
    },
    play(next: boolean) {
      if (flight.locked) return;
      flight.playing = next;
      if (!next && flight.state !== 'EXPLORE') flight.activity();
      schedule();
    },
  };
}

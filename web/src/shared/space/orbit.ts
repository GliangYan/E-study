import * as T from 'three';
import { settings } from '@/pages/home/world/config';
import { planet } from '@/pages/home/world/planet';
import { backgroundRenderer } from './render';

export async function mount(canvas: HTMLCanvasElement, signal: AbortSignal) {
  const loader = new T.TextureLoader();
  const load = async (path: string) => {
    const texture = await loader.loadAsync(import.meta.env.BASE_URL + 'world/' + path + '.jpg');
    if (signal.aborted) texture.dispose();
    else signal.addEventListener('abort', () => texture.dispose());
    return texture;
  };
  const maps = await Promise.all([
    load('mobile/daymap'),
    load('mobile/nightmap'),
    load('normal'),
    load('specular'),
    load('mobile/clouds'),
  ] as const);
  if (signal.aborted) return;
  const { renderer, start } = backgroundRenderer(canvas, signal, 15);
  renderer.toneMapping = T.ACESFilmicToneMapping;
  renderer.toneMappingExposure = settings.light.exposure;
  const camera = new T.PerspectiveCamera(38, 1, 0.1, 10);
  camera.position.z = 3.65;
  const scene = new T.Scene();
  const earth = planet(...maps, new T.Vector3(...settings.light.sun).normalize(), true);
  scene.add(earth.frame);
  signal.addEventListener('abort', () => {
    earth.globe.geometry.dispose();
    earth.frame.children.forEach((child) => {
      if (child instanceof T.Mesh && child.material instanceof T.Material) child.material.dispose();
    });
  });
  start((time) => {
    earth.spin(114 + time * 0.38);
    renderer.render(scene, camera);
  });
}

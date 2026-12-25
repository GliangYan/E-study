import * as T from 'three';
import { expect, it } from 'vitest';
import { galaxy } from './galaxy';
import { settings } from './config';

function field(data: ArrayBuffer) {
  const image = new T.Texture();
  const { group } = galaxy(image, data);
  const points = group.getObjectByProperty('isPoints', true);
  if (!(points instanceof T.Points) || !(points.geometry instanceof T.BufferGeometry))
    throw new Error('Missing star field');
  expect(image.colorSpace).toBe(T.SRGBColorSpace);
  expect(image.wrapS).toBe(T.RepeatWrapping);
  const position: unknown = points.geometry.getAttribute('position');
  if (!(position instanceof T.BufferAttribute)) throw new Error('Missing star positions');
  return position;
}
it('projects the panorama centre and its wrap seam onto opposite directions', () => {
  const data = new ArrayBuffer(60);
  const view = new DataView(data);
  for (let i = 0; i < 10; i++) {
    view.setUint16(6 * i, i === 0 ? 2048 : 0, true);
    view.setUint16(6 * i + 2, 1024, true);
  }
  const positions = field(data);
  expect(positions.getX(0)).toBeCloseTo(80, 2);
  expect(positions.getX(1)).toBeCloseTo(-80, 2);
  expect(positions.count).toBe(settings.sky.particles + Math.floor(10 * settings.sky.starDensity));
});
it('keeps dust beyond the zoom range and inside the far clip if the peak file is unavailable', () => {
  const positions = field(new ArrayBuffer(0));
  expect(positions.count).toBe(settings.sky.particles);
  const radii = Array.from({ length: positions.count }, (_, i) =>
    new T.Vector3().fromBufferAttribute(positions, i).length(),
  );
  expect(Math.min(...radii)).toBeGreaterThan(settings.camera.max + settings.camera.pan);
  expect(Math.max(...radii)).toBeLessThan(140 - settings.camera.max - settings.camera.pan);
});

import * as T from 'three';
import { expect, it } from 'vitest';
import { cameraRig } from './camera';
import { orbitPoint } from './orbit';
import { planet } from './planet';
import { Flight } from './stateMachine';
import { staircase } from './rocks';
import { layout } from './staircase';

it('continues orbit phase and spin when a return is interrupted', () => {
  const f = new Flight();
  f.tick(1);
  f.activity();
  f.tick(0.7);
  f.activity();
  f.tick(1.2);
  expect(f.state).toBe('NAVIGATION');
  const phase = f.phase;
  for (const flag of ['hover', 'focus', 'dragging'] as const) {
    if (flag === 'dragging') f.dragging = true;
    else f[flag] = 0;
    f.tick(9);
    expect(f.phase).toBe(phase);
    expect(f.state).toBe('NAVIGATION');
    f.dragging = false;
    f.hover = f.focus = -1;
  }
  f.tick(10.1);
  f.tick(0.65);
  expect(f.state).toBe('TRANSITION_TO_IDLE');
  const halfway = f.blend,
    angle = f.phase;
  f.activity();
  expect(f.blend).toBe(halfway);
  expect(f.phase).toBe(angle);
  f.tick(0.15);
  expect(f.blend).toBeGreaterThan(halfway);
  f.tick(2);
  f.tick(10);
  f.tick(2.6);
  expect(f.state).toBe('IDLE');
  expect(f.clock).toBeGreaterThan(40);
});
it('locks the selected module and finishes exactly one transition', () => {
  const f = new Flight();
  f.enter(2);
  f.activity();
  f.enter(1);
  f.tick(0.4);
  expect(f.selected).toBe(2);
  expect(f.approach).toBeCloseTo(0.5);
  f.tick(0.4);
  expect(f.arrived).toBe(true);
});
it('keeps reduced motion stationary and switches without delay', () => {
  const f = new Flight();
  f.playing = false;
  f.activity();
  f.tick(0);
  f.tick(20);
  expect(f.blend).toBe(1);
  expect(f.clock).toBe(0);
  f.enter(1);
  f.tick(0);
  expect(f.arrived).toBe(true);
});
it('pushes in, then orbits the globe in perspective', () => {
  const f = new Flight(),
    rig = cameraRig(false);
  rig.resize(1040, 656);
  rig.update(0, f);
  const distance = rig.camera.position.length();
  rig.update(3, f);
  const start = rig.camera.position.clone();
  expect(start.length()).toBeLessThan(distance);
  f.explore();
  rig.camera.position.applyAxisAngle(new T.Vector3(0, 1, 0), Math.PI);
  rig.update(0, f);
  expect(rig.camera.position.z).toBeCloseTo(-start.z);
  f.explore();
  rig.camera.position.applyAxisAngle(new T.Vector3(0, 1, 0), Math.PI);
  rig.update(0, f);
  expect(rig.camera.position.distanceTo(start)).toBeLessThan(0.0001);
});
it.each([1, 2, 3, 4, 6])(
  'projects %i menu entries on ascending treads toward the offset Earth',
  (count) => {
    for (const w of [390, 720, 1040]) {
      const rig = cameraRig(false),
        f = new Flight(),
        earth = new T.Group(),
        tex = new T.Texture();
      const models = Array.from({ length: count }, () => new T.Group());
      const stones = staircase(models, tex, tex, tex);
      const position = layout(rig, earth, stones, []);
      rig.resize(w, 656);
      f.activity();
      f.tick(3);
      rig.update(3, f);
      position(f, 3);
      let y = -1,
        depth = 0;
      for (const [i, model] of models.entries()) {
        const p = model.position.clone().project(rig.camera);
        expect(Math.sign(p.x)).toBe(i % 2 === 0 ? -1 : 1);
        expect(p.y).toBeGreaterThan(y);
        expect(p.z).toBeGreaterThan(depth);
        y = p.y;
        depth = p.z;
      }
      const globe = earth.position.project(rig.camera);
      expect(globe.x).toBeGreaterThan(0.06);
      expect(globe.x).toBeLessThan(0.24);
      expect(rig.camera.position.x).toBeGreaterThan(1);
      expect(models.length).toBe(count);
      expect(globe.y).toBeGreaterThan(y);
      expect(globe.z).toBeGreaterThan(depth);
    }
  },
);
it('separates the cloud shell and occludes far rocks with the solid globe', () => {
  const tex = new T.Texture(),
    earth = planet(tex, tex, tex, tex, tex, new T.Vector3(1, 0, 0));
  earth.spin(120);
  earth.frame.updateMatrixWorld();
  expect(earth.globe.rotation.y).toBeCloseTo(2 * Math.PI);
  expect(earth.frame.children[1]?.rotation.y).not.toEqual(earth.globe.rotation.y);
  const point = orbitPoint(0, 0.52);
  for (const side of [-1, 1]) {
    const eye = point
      .clone()
      .normalize()
      .multiplyScalar(5 * side);
    const ray = new T.Raycaster(eye, point.clone().sub(eye).normalize(), 0, eye.distanceTo(point));
    expect(ray.intersectObject(earth.globe).length > 0).toBe(side === -1);
  }
});

it('keeps the rocks outside the moving Earth throughout flight from either hemisphere', () => {
  for (const width of [390, 1040]) {
    const rig = cameraRig(false),
      earth = new T.Group(),
      tex = new T.Texture();
    const models = Array.from({ length: 4 }, () => new T.Group());
    const position = layout(rig, earth, staircase(models, tex, tex, tex), []);
    rig.resize(width, 710);
    let clearance = Infinity;
    for (let i = 0; i < 16; i++) {
      const f = new Flight();
      f.phase = (i * Math.PI) / 8;
      f.explore();
      rig.camera.position.setFromSphericalCoords(4, 0.1 + i * 0.18, i * 0.7);
      rig.update(0, f);
      f.activity();
      for (let j = 0; j <= 36; j++) {
        rig.update(0.05, f);
        position(f, 0.05);
        for (const rock of models) {
          clearance = Math.min(
            clearance,
            rock.position.distanceTo(earth.position) - rock.scale.x * 1.25,
          );
        }
        f.tick(0.05);
      }
    }
    expect(clearance).toBeGreaterThan(1);
  }
});

it('keeps manual orbit and pan until idle, then eases home without changing the orbit clock', () => {
  const f = new Flight(),
    rig = cameraRig(false);
  rig.resize(1200, 660);
  rig.update(3, f);
  const idle = rig.camera.position.clone();
  rig.update(1, f);
  expect(rig.camera.position.distanceTo(idle)).toBeGreaterThan(0.01);
  f.explore();
  const target = rig.controls.target.set(0.4, 0.2, 0.1);
  rig.camera.position.set(0.4, 5, 0.1);
  f.dragging = true;
  f.tick(12);
  rig.update(1, f);
  expect(f.state).toBe('EXPLORE');
  expect(rig.camera.position.y).toBeCloseTo(5);
  f.dragging = false;
  f.tick(9.99);
  expect(f.state).toBe('EXPLORE');
  const eye = rig.camera.position.clone();
  f.tick(0.01);
  rig.update(0.01, f);
  expect(f.state).toBe('TRANSITION_TO_IDLE');
  expect(eye.distanceTo(rig.camera.position)).toBeLessThan(0.001);
  f.tick(2.6);
  rig.update(0.02, f);
  expect(target.length()).toBe(0);
  expect(f.state).toBe('IDLE');
  expect(f.phase).toBeGreaterThan(0);
});
it('returns stairs to orbit while dragging and keeps the current view on an interrupted approach', () => {
  const f = new Flight(),
    rig = cameraRig(false);
  f.activity();
  f.tick(2);
  rig.update(2, f);
  f.dragging = true;
  f.explore();
  f.activity();
  f.enter(0);
  expect(f.state).toBe('EXPLORE');
  expect(f.blend).toBe(1);
  f.tick(1);
  expect(f.blend).toBe(0);
  f.dragging = false;
  rig.camera.position.set(0, -0.1, -4);
  rig.controls.target.set(0.2, 0.1, 0);
  rig.update(0.1, f);
  const eye = rig.camera.position.clone();
  const pose = rig.camera.quaternion.clone();
  f.activity();
  rig.update(0, f);
  expect(eye.distanceTo(rig.camera.position)).toBeLessThan(0.00001);
  expect(pose.angleTo(rig.camera.quaternion)).toBeLessThan(0.00001);
  f.tick(1.81);
  rig.update(0.1, f);
  expect(f.state).toBe('NAVIGATION');
  expect(rig.camera.position.z).toBeGreaterThan(4);
  expect(rig.controls.target.length()).toBe(0);
});

it('does not mistake pointer motion during exploration for a request for stairs', () => {
  const f = new Flight();
  f.explore();
  f.tick(9);
  f.move();
  f.tick(8);
  expect(f.state).toBe('EXPLORE');
  expect(f.blend).toBe(0);
  f.hover = 3;
  f.tick(12);
  expect(f.state).toBe('EXPLORE');
  f.hover = -1;
  f.activity();
  f.tick(1.81);
  expect(f.state).toBe('NAVIGATION');
});
it('does not reverse its path when parallax crosses the antipode', () => {
  const f = new Flight(),
    rig = cameraRig(false);
  f.explore();
  rig.camera.position.set(0, 0, -4);
  rig.update(0.016, f);
  f.activity();
  f.tick(0.9);
  rig.update(0.016, f);
  const atHalf = rig.camera.position.clone();
  rig.pointer.x = -1;
  f.tick(0.016);
  rig.update(0.016, f);
  expect(atHalf.distanceTo(rig.camera.position)).toBeLessThan(0.3);
});

it('spaces all visible entries evenly in orbit and can select a fifth one', () => {
  const count = 5;
  const points = Array.from({ length: count }, (_, i) => orbitPoint(i, 0, new T.Vector3(), count));
  const gaps = points.map((p, i) => p.distanceTo(points[(i + 1) % count] ?? p));
  expect(Math.min(...gaps)).toBeGreaterThan(1.9);
  expect(Math.max(...gaps) - Math.min(...gaps)).toBeLessThan(0.02);
  const flight = new Flight();
  flight.enter(4);
  expect(flight.selected).toBe(4);
});

import { Euler, Vector3 } from 'three';
import { settings } from './config';

const tilt = new Euler(settings.orbit.incline, 0, settings.orbit.bank);
// The orbital plane remains in world space, independent of the view direction.
export function orbitPoint(index: number, phase: number, out = new Vector3(), count = 1) {
  const a = phase + (index * Math.PI * 2) / count - 1.18;
  const radius = settings.orbit.radius;
  return out
    .set(radius * Math.sin(a), 0.058 * Math.sin(2 * a), radius * Math.cos(a))
    .applyEuler(tilt);
}

// Interpolate directions on a sphere via stereographic projection. The north
// pole is outside both the inclined orbit and the stairs. Even opposite
// endpoints travel around the lower limb without a shortest-arc flip.
export function flyAround(
  start: Vector3,
  target: Vector3,
  planetTarget: Vector3,
  planetNow: Vector3,
  t: number,
  out: Vector3,
) {
  if (t === 0) return out.copy(start);
  if (t === 1) return out.copy(target);
  out.subVectors(target, planetTarget);
  const a = start.length(),
    b = out.length();
  const p = (1 - t) / (a - start.y),
    q = t / (b - out.y);
  const x = start.x * p + out.x * q,
    z = start.z * p + out.z * q;
  const r2 = x * x + z * z;
  const radius = a + (b - a) * t * t;
  return out
    .set(2 * x, r2 - 1, 2 * z)
    .multiplyScalar(radius / (1 + r2))
    .add(planetNow);
}

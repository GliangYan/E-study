import { DirectionalLight, HemisphereLight, Vector3 } from 'three';
import { settings } from './config';
export function lighting() {
  const { light } = settings;
  const sun = new Vector3(...light.sun).normalize();
  const key = new DirectionalLight(0xffdfba, light.key);
  key.position.copy(sun);
  const rim = new DirectionalLight(0x99bbef, light.rim);
  rim.position.set(2, 2, -2.5);
  // Soft, fixed bounce reveals the scanned undersides in a polar view.
  const bounce = new DirectionalLight(0xb6d0ef, light.bounce);
  bounce.position.set(1, -3, 1.5);
  return { sun, lights: [key, rim, bounce, new HemisphereLight(0xe4eeff, 0x69788c, light.fill)] };
}

import * as T from 'three';
import { OrbitControls } from 'three/examples/jsm/controls/OrbitControls.js';
import { gsap } from 'gsap';
import { settings } from './config';
import type { Flight } from './stateMachine';

const intro = gsap.parseEase('power2.out');
const { camera: cfg, timing } = settings;
const lerp = T.MathUtils.lerp;
export function cameraRig(reduced: boolean) {
  const camera = new T.PerspectiveCamera(cfg.fov, 1, 0.035, 140);
  camera.position.z = cfg.far;
  const controls = new OrbitControls(camera);
  controls.enableDamping = !reduced;
  controls.dampingFactor = cfg.damping;
  controls.minDistance = cfg.min;
  controls.maxDistance = cfg.max;
  controls.maxTargetRadius = cfg.pan;
  controls.zoomSpeed = cfg.zoomSpeed;
  controls.zoomToCursor = true;
  controls.screenSpacePanning = true;
  const { target } = controls;
  // Only the final navigation shot defines the stair anchors. They never
  // inherit the viewer's pan, zoom or rotation during exploration.
  const base = new T.Quaternion().setFromEuler(new T.Euler(-cfg.navTilt, cfg.navYaw, 0, 'YXZ'));
  const origin = new T.Vector3(0, 0, cfg.nav).applyQuaternion(base);
  const start = new T.Spherical(),
    offset = new T.Vector3(),
    startTarget = new T.Vector3();
  const exitEye = new T.Vector3(),
    exitLook = new T.Vector3(),
    exitTarget = new T.Vector3();
  // OrbitControls applies wheel deltas synchronously. Retain its cursor-relative
  // destination and damp the translation only while the wheel owns the shot.
  const goalEye = new T.Vector3(),
    goalTarget = new T.Vector3();
  const beforeEye = new T.Vector3(),
    beforeTarget = new T.Vector3();
  let dolly = false;
  function wheelStart() {
    beforeEye.copy(camera.position);
    beforeTarget.copy(target);
    if (dolly) {
      camera.position.copy(goalEye);
      target.copy(goalTarget);
      camera.lookAt(target);
      camera.updateMatrixWorld();
    }
  }
  function wheelEnd() {
    if (!controls.enableDamping) return;
    goalTarget.copy(target).clampLength(0, cfg.pan);
    goalEye.copy(camera.position).sub(target).add(goalTarget);
    camera.position.copy(beforeEye);
    target.copy(beforeTarget);
    camera.lookAt(target);
    camera.updateMatrixWorld();
    dolly = true;
  }
  const pointer = new T.Vector2(),
    parallax = new T.Vector2();
  let revision = 0,
    elapsed = reduced ? timing.intro : 0,
    azimuth = 0;
  function update(dt: number, flight: Flight) {
    if (flight.locked) return;
    controls.enableDamping = flight.playing;
    if (flight.state === 'EXPLORE') {
      revision = flight.revision;
      controls.dampingFactor = 1 - Math.pow(1 - cfg.damping, Math.max(0.25, dt * 60));
      if (dolly) {
        const step = flight.playing ? 1 - Math.exp(-dt * cfg.zoomResponse) : 1;
        camera.position.lerp(goalEye, step);
        target.lerp(goalTarget, step);
        if (camera.position.distanceToSquared(goalEye) < 1e-7) dolly = false;
      }
      controls.update(dt);
      // Right-drag moves the pivot. Keep a near-side orbit outside the rocks.
      offset.subVectors(camera.position, target).normalize();
      const along = target.dot(offset);
      const min = Math.sqrt(cfg.min ** 2 - target.lengthSq() + along ** 2) - along;
      if (camera.position.distanceTo(target) < min) {
        camera.position.copy(target).addScaledVector(offset, min);
        dolly = false;
      }
      camera.updateMatrixWorld();
      return;
    }
    dolly = false;
    if (flight.dragging) return;
    if (revision !== flight.revision) {
      startTarget.copy(target);
      start.setFromVector3(offset.subVectors(camera.position, target));
      // Flush any remaining damped deltas without presenting the settling frame.
      controls.enableDamping = false;
      controls.update();
      controls.enableDamping = flight.playing;
      revision = flight.revision;
      elapsed = timing.intro;
      azimuth = 0;
      pointer.set(0, 0);
      parallax.set(0, 0);
    }
    if (flight.playing) elapsed += dt;
    const entry = intro(Math.min(1, elapsed / timing.intro));
    const wide = Math.max(1, Math.min(1.56, 1.25 + camera.aspect * 0.21) / camera.aspect);
    const nav = flight.state === 'NAVIGATION' || flight.state === 'TRANSITION_TO_NAV';
    if (flight.state === 'IDLE' && flight.playing && flight.journey === 1)
      azimuth += (dt * 2 * Math.PI) / timing.cameraOrbit;
    parallax.lerp(pointer, 1 - Math.exp(-dt * 4.5));
    const jitter = flight.playing ? settings.interaction.parallax * (nav ? 0.24 : 1) : 0;
    const yaw = nav ? cfg.navYaw : azimuth - 0.18 * (1 - entry);
    const pitch = (nav ? cfg.navTilt : cfg.tilt) + parallax.y * jitter;
    const radius = nav ? cfg.nav : lerp(cfg.far, cfg.idle, entry) * wide;
    const k = flight.journey;
    const arc = Math.atan2(Math.sin(yaw - start.theta), Math.cos(yaw - start.theta));
    target.copy(startTarget).multiplyScalar(1 - k);
    camera.position
      .setFromSphericalCoords(
        lerp(start.radius, radius, k),
        lerp(start.phi, Math.PI / 2 - pitch, k),
        start.theta + (arc + parallax.x * jitter) * k,
      )
      .add(target);
    camera.lookAt(target);
    camera.updateMatrixWorld();
  }
  let width = 0;
  return {
    get width() {
      return width;
    },
    camera,
    controls,
    wheelStart,
    wheelEnd,
    stopDolly() {
      dolly = false;
    },
    pointer,
    update,
    resize(w: number, h: number) {
      width = w;
      camera.aspect = w / h;
      camera.updateProjectionMatrix();
    },
    world(x: number, y: number, depth: number, out: T.Vector3) {
      const half = depth * Math.tan((cfg.fov * Math.PI) / 360);
      return out
        .set(x * half, y * half, -depth)
        .applyQuaternion(base)
        .add(origin);
    },
    capture(point: T.Vector3) {
      controls.enabled = false;
      exitEye.copy(camera.position);
      exitTarget.copy(target);
      exitLook.copy(point);
    },
    advance(amount: number) {
      camera.position.lerpVectors(exitEye, exitLook, amount * 0.77);
      target.lerpVectors(exitTarget, exitLook, amount);
      camera.lookAt(target);
      camera.updateMatrixWorld();
    },
  };
}
export type Rig = ReturnType<typeof cameraRig>;

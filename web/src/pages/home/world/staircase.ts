import * as T from 'three';
import { flyAround } from './orbit';
import { settings } from './config';
import type { Flight } from './stateMachine';
import type { Rig } from './camera';
import type { staircase } from './rocks';
const { stairs } = settings;

export function layout(
  rig: Rig,
  earth: T.Group,
  stones: ReturnType<typeof staircase>,
  labels: (HTMLElement | null)[],
) {
  const target = new T.Vector3(),
    planetTarget = new T.Vector3(),
    projection = new T.Vector3();
  const camera = rig.camera;
  return (f: Flight, dt: number) => {
    const cameraWidth = rig.width;
    const k = f.blend;
    const aspect = camera.aspect;
    const narrow = aspect < 1.12 || cameraWidth < 860;
    const frame = narrow ? stairs.portrait : stairs;
    const count = stones.rocks.length;
    const scale = Math.min(1, (narrow ? 3.5 : 4.6) / Math.max(1, count));
    const squeeze = narrow ? Math.min(1, aspect * 1.48) : 1;
    const earthDepth = Math.max(stairs.earthDepth, narrow ? 8.3 : 0, 3.96 / aspect);
    const span = Math.min(1.82, aspect);
    if (!f.locked) {
      rig.world((frame.earthX - 0.5) * 2 * span, 1 - 2 * frame.earthY, earthDepth, planetTarget);
      earth.position.copy(planetTarget).multiplyScalar(k);
      stones.orbit(f.phase);
    }
    for (const item of stones.rocks) {
      const { rock, index: i, light, material } = item;
      const side = i % 2 === 0 ? -1 : 1;
      const hot = f.highlighted === i;
      const lift = hot ? 1 : 0;
      item.lift = f.playing ? T.MathUtils.damp(item.lift, lift, 12, dt) : lift;
      light.value = item.lift * 0.14;
      if (!f.locked) {
        // A rising diagonal centreline with alternating lateral offsets. The
        // eye also travels around the Earth (navYaw), independently of this path.
        const t = count < 2 ? 0.28 : i / (count - 1);
        const depth = T.MathUtils.lerp(stairs.near, stairs.far, t);
        const axis = narrow ? 0.485 + 0.03 * t : T.MathUtils.lerp(stairs.startX, stairs.endX, t);
        const x = (axis - 0.5 + side * frame.stagger) * 2 * span;
        const top = count === 2 ? frame.top + 0.062 : frame.top;
        const y = T.MathUtils.lerp(frame.bottom, top, t);
        rig.world(x, 1 - 2 * y, depth, target);
        const size = T.MathUtils.lerp(settings.orbit.scale, stairs.width * squeeze, k) * scale;
        flyAround(item.center, target, planetTarget, earth.position, k, rock.position);
        rock.position.y +=
          size *
          (Math.sin(f.clock * 0.95 + i * 1.67) * settings.interaction.bob +
            item.lift * settings.interaction.lift);
        rock.scale.setScalar(size);
        const spin = 0.6 * Math.sin(f.phase + i) + 0.13 * side;
        const yaw = settings.camera.navYaw + (side < 0 ? 0.06 + t * 0.31 : -0.46);
        const gap = yaw - spin;
        rock.rotation.set(
          0.07 + 0.035 * Math.sin(f.clock * 0.43 + i),
          spin + k * gap,
          0.04 * Math.cos(f.clock * 0.5 + i),
        );
      } else if (i !== f.selected) {
        material.transparent = true;
        material.opacity = 1 - f.approach;
      }
      const label = labels[i];
      if (!label) continue;
      const opacity = T.MathUtils.smoothstep(k, 0.91, 1) * (1 - f.approach);
      label.style.opacity = String(opacity);
      label.classList.toggle('is-hot', hot);
      if (opacity > 0) {
        const depth = projection.copy(rock.position).applyMatrix4(camera.matrixWorldInverse).z;
        projection.applyMatrix4(camera.projectionMatrix);
        const offset = rock.scale.x / (-depth * Math.tan((camera.fov * Math.PI) / 360) * aspect);
        const direction = narrow ? -side : side;
        // Provide both projected anchors so the label can clear the report
        // without moving its stone or changing the camera.
        const shift = offset * (narrow ? 1.06 : 0.9);
        label.style.setProperty('--left-anchor', 50 + 50 * (projection.x - shift) + '%');
        const dense = count > (narrow ? 3 : 6);
        label.classList.toggle('compact', narrow || dense);
        label.classList.toggle('dense', dense);
        label.style.setProperty('--anchor', 50 + 50 * (projection.x + direction * shift) + '%');
        label.style.top = 50 - 50 * projection.y - 0.8 + '%';
        label.classList.toggle('on-left', direction < 0);
      }
    }
  };
}

import * as T from 'three';
import { settings } from './config';
import { orbitPoint } from './orbit';
import { galaxy } from './galaxy';

export function space(panorama: T.Texture, stars: ArrayBuffer) {
  const { group, pixelRatio } = galaxy(panorama, stars);
  const line = new T.LineLoop(
    new T.BufferGeometry().setFromPoints(
      Array.from({ length: 384 }, (_, i) => orbitPoint(0, (2 * Math.PI * i) / 384)),
    ),
    new T.LineBasicMaterial({ color: 0xacc5e4, transparent: true, depthWrite: false }),
  );
  const count = settings.sky.sparks;
  const points = new T.BufferGeometry();
  const buffer = new T.BufferAttribute(new Float32Array(count * 3), 3);
  points.setAttribute('position', buffer);
  const lights = new T.Points(
    points,
    new T.PointsMaterial({ color: 0xe2efff, size: 0.033, transparent: true, depthWrite: false }),
  );
  lights.material.onBeforeCompile = (shader) => {
    shader.fragmentShader = shader.fragmentShader.replace(
      '#include <opaque_fragment>',
      `
      diffuseColor.a *= 1.0-smoothstep(.12,.5,length(gl_PointCoord-.5));
      #include <opaque_fragment>`,
    );
  };
  lights.frustumCulled = false;
  group.add(line, lights);
  const v = new T.Vector3();
  return {
    group,
    pixelRatio,
    update(phase: number, blend: number) {
      const fade = 1 - T.MathUtils.smoothstep(blend, 0, 0.65);
      line.visible = lights.visible = fade > 0;
      if (!fade) return;
      line.material.opacity = settings.sky.line * fade;
      lights.material.opacity = 0.62 * fade;
      for (let i = 0; i < count; i++) {
        orbitPoint(0, (2 * Math.PI * i) / count + phase * 2.2 + 0.4, v);
        buffer.setXYZ(i, v.x, v.y, v.z);
      }
      buffer.needsUpdate = true;
    },
  };
}

import * as T from 'three';

import { orbitPoint } from './orbit';

export function staircase(models: T.Group[], map: T.Texture, normalMap: T.Texture, arm: T.Texture) {
  for (const tex of [map, normalMap, arm]) {
    tex.flipY = false;
    tex.anisotropy = 4;
  }
  map.colorSpace = T.SRGBColorSpace;
  const group = new T.Group();
  const rocks = models.map((rock, i) => {
    const material = new T.MeshStandardMaterial({
      map,
      normalMap,
      roughnessMap: arm,
      roughness: 0.9,
      aoMap: arm,
      color: 0xabbcd2,
      normalScale: new T.Vector2(1.08, 1.08),
    });
    const light = { value: 0 };
    material.onBeforeCompile = (shader) => {
      shader.uniforms.rimPower = light;
      shader.fragmentShader =
        'uniform float rimPower;\n' +
        shader.fragmentShader
          .replace(
            '#include <map_fragment>',
            `
 #include <map_fragment>
 diffuseColor.rgb=mix(vec3(dot(diffuseColor.rgb,vec3(.2126,.7152,.0722))),diffuseColor.rgb,.18);`,
          )
          .replace(
            '#include <opaque_fragment>',
            `
 outgoingLight+=vec3(.52,.71,.95)*rimPower*pow(1.-max(0.,dot(normal,normalize(vViewPosition))),3.);
 #include <opaque_fragment>`,
          );
    };
    rock.traverse((o) => {
      if (o instanceof T.Mesh) {
        if (o.material instanceof T.Material) o.material.dispose();
        o.material = material;
      }
    });
    group.add(rock);
    return { rock, material, light, index: i, lift: 0, center: new T.Vector3() };
  });
  return {
    group,
    rocks,
    orbit(phase: number) {
      for (const { index, center } of rocks) orbitPoint(index, phase, center, rocks.length);
    },
  };
}

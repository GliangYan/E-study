import { settings } from './config';
import * as T from 'three';
import { vertex, ground, atmosphere, cloudLayer } from './shaders';

export function planet(
  day: T.Texture,
  night: T.Texture,
  relief: T.Texture,
  sea: T.Texture,
  clouds: T.Texture,
  sun: T.Vector3,
  distant = false,
) {
  for (const texture of [day, night, relief, sea, clouds]) texture.wrapS = T.RepeatWrapping;
  day.colorSpace = night.colorSpace = T.SRGBColorSpace;
  const frame = new T.Group();
  frame.rotation.z = settings.planet.axialTilt;
  const geometry = new T.SphereGeometry(1, distant ? 64 : 160, distant ? 40 : 96);
  const drift = { value: 0 };
  const uniforms = { sun: { value: sun }, cloudMap: { value: clouds } };
  const globe = new T.Mesh(
    geometry,
    new T.ShaderMaterial({
      vertexShader: vertex,
      fragmentShader: ground,
      uniforms: {
        ...uniforms,
        drift,
        day: { value: day },
        night: { value: night },
        relief: { value: relief },
        sea: { value: sea },
      },
    }),
  );
  const weather = new T.Mesh(
    geometry,
    new T.ShaderMaterial({
      uniforms,
      vertexShader: vertex,
      fragmentShader: cloudLayer,
      transparent: true,
      depthWrite: false,
    }),
  );
  weather.scale.setScalar(settings.planet.cloudRadius);
  weather.renderOrder = 1;
  const air = new T.Mesh(
    geometry,
    new T.ShaderMaterial({
      uniforms,
      vertexShader: vertex,
      fragmentShader: atmosphere,
      transparent: true,
      depthWrite: false,
      blending: T.AdditiveBlending,
    }),
  );
  air.scale.setScalar(settings.planet.atmosphereRadius);
  air.renderOrder = 2;
  // The small background canvas renders directly, without the homepage OutputPass.
  if (distant) {
    // Add the scattered light without drawing a solid disc outside the limb.
    air.material.blending = T.CustomBlending;
    air.material.blendSrc = T.OneFactor;
    air.material.blendDst = T.OneFactor;
    air.material.blendSrcAlpha = T.ZeroFactor;
    air.material.blendDstAlpha = T.OneFactor;
    for (const mesh of [globe, weather, air]) {
      mesh.material.fragmentShader = `
        #define main shadePlanet
        ${mesh.material.fragmentShader}
        #undef main
        void main() {
          shadePlanet();
          #include <tonemapping_fragment>
          #include <colorspace_fragment>
        }`;
    }
  }
  frame.add(globe, weather, air);
  return {
    frame,
    globe,
    spin(seconds: number) {
      globe.rotation.y = (seconds * Math.PI * 2) / settings.timing.earth;
      weather.rotation.y = (seconds * Math.PI * 2) / settings.timing.clouds;
      drift.value = (globe.rotation.y - weather.rotation.y) / (Math.PI * 2);
    },
  };
}

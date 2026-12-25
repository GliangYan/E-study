import * as T from 'three';
import { settings } from './config';

const sky = settings.sky;
// Source texture is sRGB. Work in linear radiance until the existing OutputPass.
// Different mip levels of the photograph isolate dark lanes, haze and pinpoints.
const fragment = `
varying vec3 direction;
uniform sampler2D panorama;
uniform float brightness,exposure,saturation,nebula;
const vec3 Y=vec3(.2126,.7152,.0722);
void main(){
  vec3 d=normalize(direction);
  // Sample a periodic longitude, avoiding a derivative discontinuity at the seam.
  vec2 coord=vec2(atan(-d.z,-d.x)*.159154943, .5+asin(clamp(d.y,-1.,1.))*.318309886);
  float cosLat=length(d.xz);
  float size=float(textureSize(panorama,0).x);
  float lod=max(0.,log2(size*length(fwidth(d))*.09));
  vec3 source=textureLod(panorama,coord,lod).rgb;
  float value=dot(source,Y);
  vec3 cloud=textureLod(panorama,coord,2.55).rgb;
  float local=dot(cloud,Y);
  float region=dot(textureLod(panorama,coord,5.2).rgb,Y);
  float ev=exp2(exposure);
  float band=smoothstep(.008,.24,region);
  float filaments=max(0.,min(local,region*2.+.03)-.48*region);
  float lanes=clamp((local+.005)/(region+.005),.1,1.35);
  float detail=clamp(value-local,-.13,.19);
  // Resolve the photographic pinpoints separately from their broad haloes.
  float structure=smoothstep(.009,.13,region);
  float polar=smoothstep(.19,.69,cosLat);
  float flux=max(0.,min(local,region*2.2+.012)+detail*mix(.34,.94,structure));
  flux=mix(.003,flux,polar)*mix(.63,1.,structure);
  float light=ev*flux/(1.+ev*flux*2.65);
  vec3 tint=mix(vec3(.28,.61,1.),vec3(.52,.85,1.),smoothstep(.04,.28,local));
  float amber=smoothstep(.006,.081,cloud.r-cloud.b)*smoothstep(.028,.16,local);
  tint=mix(tint,vec3(1.26,.84,.46),amber);

  vec3 gas=vec3(.007,.075,.147)*sqrt(filaments)*lanes+
    vec3(.003,.032,.082)*band*(.4+.6*lanes);
  vec3 floorLight=vec3(.003,.006,.014)+vec3(.003,.008,.015)*smoothstep(.003,.04,region)*polar;
  vec3 radiance=light*tint+nebula*gas*ev*polar*mix(1.,.54,amber);
  gl_FragColor=vec4(brightness*(floorLight+mix(vec3(dot(radiance,Y)),radiance,saturation)),1.);
}`;

// Photo peaks stay registered with the dome. Dust uses full camera translation.
function starField(data: ArrayBuffer, pixelRatio: T.IUniform<number>) {
  const view = new DataView(data.byteLength % 6 === 0 ? data : new ArrayBuffer(0));
  const peaks = Math.floor((view.byteLength / 6) * T.MathUtils.clamp(sky.starDensity, 0, 1));
  const total = peaks + sky.particles;
  const vertices = new Float32Array(total * 3);
  const light = new Float32Array(total * 3);
  const p = new T.Vector3();
  for (let i = 0; i < peaks; i++) {
    const x = (view.getUint16(i * 6, true) + 0.5) / 4096;
    const y = (view.getUint16(i * 6 + 2, true) + 0.5) / 2048;
    const intensity = view.getUint8(i * 6 + 4) / 255;
    const tint = view.getUint8(i * 6 + 5) / 255;
    const r = 80 + 20 * intensity;
    const a = 2 * Math.PI * x,
      b = Math.PI * y;
    p.set(-Math.cos(a) * Math.sin(b), Math.cos(b), -Math.sin(a) * Math.sin(b)).multiplyScalar(r);
    p.toArray(vertices, 3 * i);
    light.set([intensity, tint, 0], 3 * i);
  }
  // Stratified directions at 32–68 world units, outside the camera's zoom range.
  for (let j = 0; j < sky.particles; j++) {
    const t = (j + 0.5) / sky.particles;
    const radius = 32 + 36 * ((j * 0.754877666) % 1);
    p.setFromSphericalCoords(radius, Math.acos(1 - 2 * t), j * 2.39996323);
    p.toArray(vertices, (peaks + j) * 3);
    light.set(
      [0.4 + 0.54 * ((j * 0.43858) % 1), 0.36 + 0.5 * ((j * 0.34525) % 1), 1],
      (peaks + j) * 3,
    );
  }
  const geometry = new T.BufferGeometry();
  geometry.setAttribute('position', new T.BufferAttribute(vertices, 3));
  geometry.setAttribute('photometry', new T.BufferAttribute(light, 3));
  const material = new T.ShaderMaterial({
    uniforms: { pixelRatio, brightness: { value: sky.brightness } },
    transparent: true,
    depthWrite: false,
    blending: T.AdditiveBlending,
    vertexShader: `
    attribute vec3 photometry;
    uniform float pixelRatio;
    varying vec3 energy;
    void main(){
      float dust=photometry.z;
      vec3 pos=mat3(modelViewMatrix)*position+modelViewMatrix[3].xyz*dust;
      gl_Position=projectionMatrix*vec4(pos,1.);
      float strength=photometry.x*photometry.x;
      float scale=mix(1.,clamp(44./length(pos),.65,1.45),dust);
      gl_PointSize=max(2.,pixelRatio*(2.7+4.7*strength)*scale);
      vec3 tint=mix(vec3(.58,.79,1.),vec3(1.,.8,.55),smoothstep(.48,.67,photometry.y));
      energy=tint*(.12+1.25*strength)*mix(1.,.32,dust)*scale;
    }`,
    fragmentShader: `
    uniform float brightness;
    varying vec3 energy;
    void main(){
      vec2 q=gl_PointCoord-.5;
      float r2=dot(q,q);
      float core=exp(-54.*r2)+.085*exp(-16.*r2);
      gl_FragColor=vec4(min(vec3(.81),energy*brightness*core),1.);
    }`,
  });
  const field = new T.Points(geometry, material);
  field.frustumCulled = false;
  return field;
}

export function galaxy(panorama: T.Texture, stars: ArrayBuffer) {
  panorama.colorSpace = T.SRGBColorSpace;
  panorama.wrapS = T.RepeatWrapping;
  panorama.needsUpdate = true;
  const material = new T.ShaderMaterial({
    uniforms: {
      panorama: { value: panorama },
      brightness: { value: sky.brightness },
      exposure: { value: sky.exposure },
      saturation: { value: sky.saturation },
      nebula: { value: sky.nebula },
    },
    side: T.BackSide,
    depthWrite: false,
    vertexShader: `varying vec3 direction;
    void main(){
      direction=position;
      gl_Position=projectionMatrix*vec4(mat3(modelViewMatrix)*position,1.);
    }`,
    fragmentShader: fragment,
  });
  const pixelRatio = { value: 1 };
  const backdrop = new T.Group();
  backdrop.rotation.set(...sky.rotation, 'ZXY');
  backdrop.add(
    new T.Mesh(new T.SphereGeometry(112, 48, 32), material),
    starField(stars, pixelRatio),
  );
  const group = new T.Group();
  group.add(backdrop);
  return { group, pixelRatio };
}

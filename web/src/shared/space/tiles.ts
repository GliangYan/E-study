import * as T from 'three';
import { RoundedBoxGeometry } from 'three/examples/jsm/geometries/RoundedBoxGeometry.js';
import { backgroundRenderer } from './render';

// Local implementation. Lengths are in world units, including the radius of
// the illuminated area. The public Grid Rise controls use the same proportions.
const grid = {
  cell: 0.06,
  rounding: 0.1,
  lift: 0.06,
  radius: 0.6,
  amplitude: 0.05,
  speed: 0.6,
  zoom: 4,
  orbit: 45,
  altitude: 0.87,
  distance: 1.59,
  drift: 0.28,
  ease: 0.1,
};

const vertexShader = `
  uniform float time, lift, amplitude, radius;
  uniform vec2 cursor;
  varying float influence, shade;
  void main(){
    vec3 center=(modelMatrix*instanceMatrix[3]).xyz;
    vec2 cell=center.xz;
    float r=distance(cell,cursor)/radius;
    influence=max(0.,1.-pow(r,1.65));
    // Each column keeps its own phase when the focus crosses a cell boundary.
    float phase=fract(sin(dot(floor(cell*100.+.5),vec2(2.17,1.81)))*4237.27);
    float ripple=sin(14.*r-time*3.);
    float bob=sin(6.2831853*phase + time*(2.+phase));
    float rise=influence*(lift+amplitude*influence*(.81*bob+.19*ripple));
    vec3 p=(modelMatrix*instanceMatrix*vec4(position,1.)).xyz;
    p.y=max(-.001,p.y+rise);
    vec4 eye=viewMatrix*vec4(p,1.);
    // Soft bevel highlight and different values on the two visible walls.
    float bevel=max(0.,normal.y*(1.-normal.y));
    shade=.72+.26*max(normal.y,0.)+.17*max(normal.z,0.)+.53*bevel;
    shade*=clamp(1.04+(1.8+eye.z)*.13,.8,1.05);
    gl_Position=projectionMatrix*eye;
  }
`;

const fragmentShader = `
  uniform vec3 base, star;
  varying float influence, shade;
  void main(){
    if(influence<=0.) discard;
    vec3 color=mix(base,star*vec3(.58,.87,1.28),.94);
    gl_FragColor=vec4(color*shade*shade,pow(influence,1.12));
    #include <colorspace_fragment>
    gl_FragColor.rgb*=gl_FragColor.a;
  }
`;

export function mount(canvas: HTMLCanvasElement, signal: AbortSignal) {
  const { renderer, start } = backgroundRenderer(canvas, signal, 60);
  const scene = new T.Scene();
  const camera = new T.PerspectiveCamera(
    2 * T.MathUtils.radToDeg(Math.atan(1 / grid.zoom)),
    1,
    0.05,
    12,
  );
  camera.position.set(0, grid.altitude, grid.distance);
  camera.lookAt(0, 0, 0);
  camera.updateMatrixWorld();
  const style = getComputedStyle(canvas);
  const color = (name: string) => ({ value: new T.Color(style.getPropertyValue(name).trim()) });
  const focus = new T.Vector2();
  const uniforms = {
    base: color('--galaxy'),
    star: color('--starlight'),
    time: { value: 0 },
    lift: { value: grid.lift },
    amplitude: { value: grid.amplitude },
    radius: { value: grid.radius },
    cursor: { value: focus },
  };
  const material = new T.ShaderMaterial({
    uniforms,
    vertexShader,
    fragmentShader,
    // Keep only the closest surface. CSS composites the faded patch over the sky.
    blending: T.NoBlending,
  });
  const { cell, radius } = grid;
  const depth = 2 * (grid.lift + grid.amplitude);
  const geometry = new RoundedBoxGeometry(
    cell,
    depth,
    cell,
    1,
    cell * grid.rounding * 0.5,
  ).translate(0, -depth / 2, 0);
  // Only draw the local patch in one draw call. Its origin follows the pointer
  // in whole grid cells, so the individual tiles never slide across the floor.
  const half = Math.ceil(radius / cell) + 1;
  const count = 2 * half + 1;
  const tiles = new T.InstancedMesh(geometry, material, count * count);
  const matrix = new T.Matrix4();
  for (let i = 0; i < count * count; i++) {
    matrix.makeTranslation(((i % count) - half) * cell, 0, (Math.floor(i / count) - half) * cell);
    tiles.setMatrixAt(i, matrix);
  }
  const angle = T.MathUtils.degToRad(grid.orbit);
  tiles.rotation.y = angle;
  scene.add(tiles);
  const plane = new T.Plane(new T.Vector3(0, 1, 0), 0);
  const ray = new T.Raycaster();
  const pointer = new T.Vector2();
  const hit = new T.Vector3();
  const target = new T.Vector2();
  const origin = new T.Vector3();
  const up = new T.Vector3(0, 1, 0);
  let active = false;
  function track(event: PointerEvent) {
    pointer.set(
      (event.clientX / window.innerWidth) * 2 - 1,
      1 - (event.clientY / window.innerHeight) * 2,
    );
    active = true;
  }
  const leave = () => {
    active = false;
  };
  window.addEventListener('pointerdown', track, { passive: true, signal });
  window.addEventListener('pointermove', track, { passive: true, signal });
  document.documentElement.addEventListener('pointerleave', leave, { signal });
  window.addEventListener(
    'pointerup',
    (e) => {
      if (e.pointerType !== 'mouse') leave();
    },
    { signal },
  );
  window.addEventListener('pointercancel', leave, { signal });
  window.addEventListener('blur', leave, { signal });
  start((time, dt, reduced) => {
    const aspect = canvas.clientWidth / canvas.clientHeight;
    camera.aspect = aspect;
    // Keep enough cells in view on a narrow, portrait screen.
    camera.zoom = Math.min(1, Math.max(0.52, aspect));
    camera.updateProjectionMatrix();
    uniforms.time.value = time * grid.speed;
    if (!active || reduced) {
      const phase = time * 0.37;
      pointer.set(
        aspect < 1 ? 0.1 : -0.42 + grid.drift * Math.sin(phase),
        (aspect < 1 ? -0.56 : -0.38) + grid.drift * 0.34 * Math.cos(phase),
      );
    }
    ray.setFromCamera(pointer, camera);
    if (ray.ray.intersectPlane(plane, hit)) target.set(hit.x, hit.z);
    focus.lerp(target, dt && !reduced ? 1 - Math.pow(1 - grid.ease, dt * 60) : 1);
    origin
      .set(focus.x, 0, focus.y)
      .applyAxisAngle(up, -angle)
      .divideScalar(cell)
      .round()
      .multiplyScalar(cell);
    tiles.position.copy(origin.applyAxisAngle(up, angle));
    renderer.render(scene, camera);
  });
  signal.addEventListener('abort', () => {
    tiles.dispose();
    geometry.dispose();
    material.dispose();
  });
}

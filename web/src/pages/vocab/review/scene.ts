import * as T from 'three';
import { cat, props, studio } from './model';
import { idle, SHOO_MS, type Pose } from './reactions';

function monitorScreen(monitor: T.Group) {
  const canvas = document.createElement('canvas');
  canvas.width = 960;
  canvas.height = 570;
  const ctx = canvas.getContext('2d');
  if (!ctx) throw Error('Canvas unavailable');
  const texture = new T.CanvasTexture(canvas);
  texture.colorSpace = T.SRGBColorSpace;
  const screen = new T.Mesh(
    new T.PlaneGeometry(2.981, 1.83),
    new T.MeshBasicMaterial({ map: texture }),
  );
  monitor.add(screen);
  screen.position.set(0, 0.1, 0.745);
  let last = '';
  function draw(value: string, broken: boolean, error: boolean) {
    const id = JSON.stringify([value, broken, error]);
    if (!ctx || id === last) return;
    last = id;
    ctx.fillStyle = '#112336';
    ctx.fillRect(0, 0, 960, 570);
    ctx.fillStyle = '#2e4760';
    ctx.fillRect(0, 0, 960, 74);
    for (let i = 0; i < 3; i++) {
      ctx.fillStyle = ['#ff956c', '#ffd07b', '#a4e3bb'][i] ?? 'white';
      ctx.beginPath();
      ctx.arc(46 + i * 41, 36, 11, 0, Math.PI * 2);
      ctx.fill();
    }
    ctx.textAlign = 'right';
    ctx.font = 'bold 32px monospace';
    ctx.fillStyle = '#c7e1d5';
    ctx.fillText('E study', 916, 49);
    ctx.textAlign = 'center';
    ctx.textBaseline = 'middle';
    const size = Math.min(168, Math.floor(1310 / (value.length + 1)));
    ctx.fillStyle = error ? '#ffad85' : '#fff1ca';
    ctx.font = '600 ' + size + 'px monospace';
    ctx.fillText(value || '>', 455, 308, 854);
    const w = ctx.measureText(value || '>').width;
    ctx.fillStyle = '#ecc69c';
    ctx.fillRect(
      467 + Math.min(428, w / 2),
      308 - size * 0.41,
      Math.max(5, size * 0.079),
      size * 0.82,
    );
    ctx.textBaseline = 'alphabetic';
    for (let i = 80; i < 570; i += 7) {
      ctx.fillStyle = 'rgba(0,0,0,.065)';
      ctx.fillRect(0, i, 960, 2);
    }
    if (broken) {
      ctx.strokeStyle = '#d5f1df';
      ctx.lineWidth = 4;
      for (let i = 0; i < 14; i++) {
        const a = i * 2.399;
        ctx.beginPath();
        ctx.moveTo(243, 263);
        for (let j = 1; j <= 10; j++) {
          const t = a + Math.sin(i * 7 + j * 14) * 0.103;
          ctx.lineTo(243 + Math.cos(t) * j * 88, 263 + Math.sin(t) * j * 88);
          if (j === 1 || j === 2) {
            ctx.lineTo(243 + Math.cos(t + 0.19) * j * 90, 263 + Math.sin(t + 0.19) * j * 90);
          }
        }
        ctx.stroke();
      }
      ctx.fillStyle = '#081c1f';
      ctx.beginPath();
      for (let i = 0; i < 19; i++) {
        const a = (2 * Math.PI * i) / 19,
          r = i % 2 ? 96 : 54;
        ctx.lineTo(243 + Math.cos(a) * r, 263 + Math.sin(a) * r);
      }
      ctx.fill();
    }
    texture.needsUpdate = true;
  }
  return { draw, texture };
}

const forward = new T.Vector3(0, 0, 1);
const clamp = (n: number) => Math.max(0, Math.min(1, n));
export function mount(
  canvas: HTMLCanvasElement,
  onTouch: (event: PointerEvent, moving: boolean) => void,
) {
  const renderer = new T.WebGLRenderer({ canvas, antialias: true, alpha: true });
  const world = studio();
  const { scene } = world;
  const camera = new T.OrthographicCamera(-5, 5, 2.5, -2.5, 0.1, 60);
  camera.position.set(0, 5.47, 16);
  camera.lookAt(0, 1.87, 0);
  const kitty = cat(world),
    desk = props(world);
  const crt = monitorScreen(desk.monitor);
  const splinters = world.group(desk.monitor, -0.74, 0.15, 0.82);
  for (let i = 0; i < 16; i++)
    world.mesh(
      splinters,
      new T.TetrahedronGeometry(0.059 + (i % 3) * 0.034),
      i % 2 ? '#8fd3c1' : '#274954',
      0,
      0,
      0,
    );
  const sun = new T.DirectionalLight('#fff4e7', 1.92);
  sun.position.set(-4, 8, 6);
  sun.castShadow = true;
  Object.assign(sun.shadow.camera, { left: -6, right: 6, top: 6, bottom: -6, near: 0.1, far: 22 });
  sun.shadow.mapSize.set(1024, 1024);
  sun.shadow.normalBias = 0.018;
  sun.shadow.bias = -0.00025;
  const rim = new T.DirectionalLight('#b2d8ff', 1.66);
  rim.position.set(4, 5, -6);
  scene.add(new T.HemisphereLight('#e4efff', '#d1c4c5', 1.53), sun, rim);
  renderer.shadowMap.enabled = true;
  renderer.shadowMap.type = T.PCFSoftShadowMap;
  renderer.setPixelRatio(Math.min(2, window.devicePixelRatio || 1));
  const reduced = window.matchMedia('(prefers-reduced-motion: reduce)');
  let pose = idle,
    screen = '',
    key = '',
    strike = 0,
    started = 0,
    serial = 0,
    frame = 0,
    shooId = 0,
    shooStarted = 0,
    lift = 0,
    initialLift = 0,
    hover = false;
  const armVector = new T.Vector3(),
    shoulder = new T.Vector3();
  function render() {
    frame = 0;
    const now = performance.now(),
      t = reduced.matches ? 0.84 : Math.max(0, (now - started) / 1000);
    const tap = reduced.matches ? 0 : Math.sin(Math.PI * clamp((now - strike) / 185));
    const mood = pose.mood;
    const smash = mood === 'smash',
      hot = mood === 'fire' || smash,
      angry = hot || mood === 'angry';
    const praise = mood === 'praise';
    const elapsed = now - shooStarted;
    const wave = shooId !== 0 && elapsed < SHOO_MS;
    // Keep the paw's phase and height continuous when a second tap extends the wave.
    const waveTime = reduced.matches ? 0.4 : now / 1000;
    const blend = reduced.matches ? 1 : T.MathUtils.smoothstep(elapsed, 0, 160);
    const targetLift = wave
      ? reduced.matches
        ? 1
        : T.MathUtils.smoothstep(SHOO_MS - elapsed, 0, 330)
      : 0;
    lift = T.MathUtils.lerp(initialLift, targetLift, blend);
    const broken = smash && t >= 0.38;
    const active = clamp(t * 8) * clamp((1.6 - t) * 3);
    const anger = angry ? Math.max(active, hot ? 0.36 : 0) : 0;
    const punch = smash ? clamp((t - 0.184) * 5) * clamp((0.94 - t) * 2.7) : 0;
    const shake = broken ? Math.sin((t - 0.38) * 46) * Math.exp(-7 * (t - 0.38)) : 0;
    const bob = Math.sin(t * 14) * active;
    const { head, body } = kitty;
    body.position.x = -1.53 + punch * 0.43;
    head.rotation.y = 0.117 + 0.37 * punch - 0.5 * lift;
    head.rotation.x = -0.044 + tap * 0.044 + (praise ? 0.17 * bob : anger * 0.13);
    head.rotation.z = T.MathUtils.lerp(praise ? -0.156 * active : anger * bob * 0.08, 0.23, lift);
    head.position.y =
      2.13 + tap * 0.031 + anger * Math.abs(bob) * 0.13 + (praise ? 0.11 * active : 0);
    kitty.smile.visible = !angry && !wave;
    kitty.mouth.visible = angry || wave;
    kitty.tongue.visible = angry;
    kitty.mouth.scale.y = hot ? 0.185 : wave ? 0.037 : 0.111;
    kitty.fire.visible = hot;
    kitty.fire.children.forEach((flame, i) => {
      flame.scale.y = 0.67 + active * (0.55 + 0.23 * Math.sin(i * 15 + t * 18));
      flame.rotation.z = 0.14 * Math.sin(i + t * 8) * active;
    });
    kitty.eyes.forEach((eye, i) => {
      eye.scale.y = T.MathUtils.lerp(praise ? 0.6 : 1, 0.34, lift);
      eye.position.y = 0.076 - (angry ? 0.055 : 0);
      const brow = kitty.eyebrows[i],
        ear = kitty.ears[i];
      const side = i === 0 ? -1 : 1;
      if (brow) {
        brow.visible = angry || wave;
        brow.rotation.z = side * (angry ? 0.64 : wave ? -0.24 : 0.07);
        brow.position.y = angry ? 0.266 : 0.401;
        brow.position.z = angry ? 0.974 : 0.918;
      }
      if (ear) ear.rotation.z = -side * (0.4 + anger * 0.37 + tap * 0.043);
    });
    const letter = desk.keys.get(key);
    for (const button of desk.keys.values())
      button.position.y = 0.139 - (letter === button ? tap * 0.068 : 0);
    const sideOfKey = letter ? (letter.position.x > 0 ? 1 : -1) : serial % 2 ? 1 : -1;
    for (const { arm, paw, thumb, side } of kitty.paws) {
      const pressing = side === sideOfKey ? tap : 0;
      const shoo = side === -1 ? lift : 0;
      const good = praise && side === 1 ? active : 0;
      const hit = side === 1 ? punch : 0;
      const windup = side === 1 && smash ? Math.sin(Math.PI * clamp(t / 0.38)) : 0;
      const base = 0.64 * side;
      paw.position.set(
        base +
          pressing * ((letter?.position.x ?? base) - base) -
          shoo * (0.58 + 0.32 * Math.sin(waveTime * 19)) +
          good * 0.39 +
          hit * 1.21 -
          windup * 0.43,
        0.686 -
          0.19 * pressing +
          shoo * (1.09 + 0.1 * Math.sin(waveTime * 14)) +
          good * 1.02 +
          hit * 1.36 +
          windup * 1.28 +
          anger * 0.13 * Math.abs(bob),
        1.57 + pressing * (letter?.position.z ?? 0) - hit * 0.36,
      );
      paw.rotation.z = shoo * Math.sin(18 * waveTime) * 0.63 - good * 0.1;
      paw.rotation.x = shoo * 0.59;
      thumb.visible = good > 0.32;
      shoulder.set(side * 0.695, 0.973, 0.31);
      armVector.subVectors(paw.position, shoulder);
      arm.position.copy(shoulder).addScaledVector(armVector, 0.5);
      arm.scale.z = armVector.length() * 0.546;
      arm.quaternion.setFromUnitVectors(forward, armVector.normalize());
    }
    desk.monitor.rotation.z = -0.142 * shake - (broken ? 0.042 : 0);
    desk.monitor.position.x = 1.66 + 0.15 * shake;
    splinters.visible = broken && t < 1.17;
    splinters.children.forEach((bit, i) => {
      const a = i * 2.4,
        dt = t - 0.38;
      bit.position.set(
        Math.cos(a) * dt * 2.5,
        dt * (2.54 + Math.sin(a) * 3) - 8 * dt * dt,
        dt * (2 + (i % 3)),
      );
      bit.rotation.set(dt * 12, dt * 4, i * 0.75);
      bit.scale.setScalar(clamp((1.17 - t) * 4));
    });
    crt.draw(screen, broken, angry);
    renderer.render(scene, camera);
    if (!reduced.matches && (wave || lift > 0 || t < 1.68 || now - strike < 198))
      frame = requestAnimationFrame(render);
  }
  function invalidate() {
    if (!frame) frame = requestAnimationFrame(render);
  }
  const resize = () => {
    const w = canvas.clientWidth,
      h = canvas.clientHeight;
    if (!w || !h) return;
    const width = Math.max(9.78, (5.17 * w) / h);
    camera.right = width / 2;
    camera.left = -width / 2;
    camera.top = (width * h) / w / 2;
    camera.bottom = -camera.top;
    camera.updateProjectionMatrix();
    renderer.setSize(w, h, false);
    invalidate();
  };
  const observer = new ResizeObserver(resize);
  observer.observe(canvas);
  resize();
  const ray = new T.Raycaster();
  const pointer = new T.Vector2();
  const torso = kitty.body.children.filter((c) => c instanceof T.Mesh);
  function point(event: PointerEvent) {
    const rect = canvas.getBoundingClientRect();
    ray.setFromCamera(
      pointer.set(
        ((event.clientX - rect.left) * 2) / rect.width - 1,
        1 - ((event.clientY - rect.top) * 2) / rect.height,
      ),
      camera,
    );
    const hit =
      ray.intersectObject(kitty.head, true).length > 0 ||
      kitty.paws.some((p) => ray.intersectObject(p.paw, true).length > 0) ||
      ray.intersectObjects(torso, false).length > 0;
    if (hit) onTouch(event, hover && event.type === 'pointermove');
    if (hit !== hover) canvas.style.cursor = hit ? 'pointer' : 'default';
    hover = hit;
  }
  function leave() {
    hover = false;
    canvas.style.cursor = 'default';
  }
  canvas.addEventListener('pointermove', point);
  canvas.addEventListener('pointerdown', point);
  canvas.addEventListener('pointerleave', leave);
  canvas.addEventListener('pointercancel', leave);
  return {
    update(next: Pose, value: string, stroke: { serial: number; letter: string }, shoo: number) {
      if (next.serial !== pose.serial || next.mood !== pose.mood) started = performance.now();
      if (shoo !== shooId) {
        initialLift = lift;
        shooId = shoo;
        shooStarted = performance.now();
      }
      if (stroke.serial !== serial) {
        serial = stroke.serial;
        strike = performance.now();
        key = stroke.letter.toLowerCase();
      }
      pose = next;
      screen = value;
      invalidate();
    },
    dispose() {
      cancelAnimationFrame(frame);
      observer.disconnect();
      canvas.removeEventListener('pointermove', point);
      canvas.removeEventListener('pointerdown', point);
      canvas.removeEventListener('pointerleave', leave);
      canvas.removeEventListener('pointercancel', leave);
      const resources = new Set<T.BufferGeometry | T.Material>();
      scene.traverse((o) => {
        if (o instanceof T.Mesh) {
          if (o.geometry instanceof T.BufferGeometry) resources.add(o.geometry);
          if (o.material instanceof T.Material) resources.add(o.material);
        }
      });
      resources.forEach((r) => r.dispose());
      sun.shadow.dispose();
      crt.texture.dispose();
      renderer.dispose();
    },
  };
}

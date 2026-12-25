import * as T from 'three';
import { RoundedBoxGeometry } from 'three/examples/jsm/geometries/RoundedBoxGeometry.js';

export function studio() {
  const scene = new T.Scene();
  const palette = new Map<string, T.MeshStandardMaterial>();
  const sphere = new T.SphereGeometry(1, 32, 20);
  const boxes = new Map<string, RoundedBoxGeometry>();
  function place<O extends T.Object3D>(parent: T.Object3D, o: O, x: number, y: number, z: number) {
    o.position.set(x, y, z);
    parent.add(o);
    return o;
  }
  function group(parent: T.Object3D, x = 0, y = 0, z = 0) {
    return place(parent, new T.Group(), x, y, z);
  }
  function mesh(
    parent: T.Object3D,
    geo: T.BufferGeometry,
    color: string,
    x: number,
    y: number,
    z: number,
  ) {
    let mat = palette.get(color);
    if (!mat) {
      mat = new T.MeshStandardMaterial({ color, roughness: 0.72 });
      palette.set(color, mat);
    }
    const m = place(parent, new T.Mesh(geo, mat), x, y, z);
    m.castShadow = true;
    m.receiveShadow = true;
    return m;
  }
  function ball(
    p: T.Object3D,
    c: string,
    x: number,
    y: number,
    z: number,
    w: number,
    h = w,
    d = w,
  ) {
    const b = mesh(p, sphere, c, x, y, z);
    b.scale.set(w, h, d);
    return b;
  }
  function box(
    p: T.Object3D,
    c: string,
    x: number,
    y: number,
    z: number,
    w: number,
    h: number,
    d: number,
    r = 0.05,
  ) {
    const key = [w, h, d, r].join('/');
    let g = boxes.get(key);
    if (!g) {
      g = new RoundedBoxGeometry(w, h, d, 3, r);
      boxes.set(key, g);
    }
    return mesh(p, g, c, x, y, z);
  }
  function tube(p: T.Object3D, c: string, r: number, ...pts: number[][]) {
    const path = new T.CatmullRomCurve3(pts.map((v) => new T.Vector3(...v)));
    return mesh(p, new T.TubeGeometry(path, 24, r, 10, false), c, 0, 0, 0);
  }
  function cylinder(
    p: T.Object3D,
    c: string,
    x: number,
    y: number,
    z: number,
    r: number,
    h: number,
    base = r,
  ) {
    return mesh(p, new T.CylinderGeometry(r, base, h, 40), c, x, y, z);
  }
  return { scene, group, ball, box, tube, cylinder, mesh };
}
export type Studio = ReturnType<typeof studio>;
const fur = '#d5d1ca',
  milk = '#f4efe4',
  brown = '#29272e',
  point = '#59545b',
  navy = '#304764',
  pad = '#192339';

// Pearl undercoat with a continuous smoke-coloured mask. Use local coordinates
// so the markings turn with the head, including during a head tilt or nod.
function faceCoat() {
  const geometry = new T.SphereGeometry(1, 112, 72);
  const vertex = geometry.getAttribute('position');
  const colors = new Float32Array(vertex.count * 3);
  const base = new T.Color(fur),
    tip = new T.Color('#726f72'),
    chin = new T.Color(milk);
  const color = new T.Color();
  for (let i = 0; i < vertex.count; i++) {
    const x = vertex.getX(i),
      y = vertex.getY(i),
      z = vertex.getZ(i);
    const spot = (cx: number, cy: number, w: number, h: number) =>
      Math.exp(-(((Math.abs(x) - cx) / w) ** 2 + ((y - cy) / h) ** 2));
    const eye = spot(0.37, 0.11, 0.37, 0.44);
    const bridge = spot(0, 0.08, 0.34, 0.7);
    const mask = Math.min(1, eye * 0.68 + bridge * 0.65 + spot(0.28, 0.57, 0.58, 0.41) * 0.29);
    color
      .copy(base)
      .lerp(chin, T.MathUtils.smoothstep(-y, 0.28, 0.8))
      .lerp(tip, mask * T.MathUtils.smoothstep(z, 0.24, 0.78));
    color.toArray(colors, i * 3);
    vertex.setX(i, x * (1 + 0.083 * spot(0.68, -0.21, 0.55, 0.4)));
  }
  geometry.computeVertexNormals();
  geometry.setAttribute('color', new T.BufferAttribute(colors, 3));
  return geometry;
}

export function cat(s: Studio) {
  const { group, ball, box, tube, mesh } = s;
  const body = group(s.scene, -1.53, 0, -0.53);
  const head = group(body, 0, 2.13, 0);
  box(body, navy, 0, 0.93, -0.66, 2.05, 1.98, 0.48, 0.23);
  ball(body, fur, 0, 0.76, 0, 0.94, 1.09, 0.74);
  ball(body, milk, 0, 0.87, 0.38, 0.76, 0.84, 0.49);
  tube(
    body,
    point,
    0.14,
    [-0.8, 0.45, -0.6],
    [-1.43, 0.6, -0.53],
    [-1.78, 1.11, -0.6],
    [-1.74, 1.43, -0.57],
  );
  ball(body, point, -1.74, 1.43, -0.57, 0.14);
  const face = mesh(head, faceCoat(), '#ffffff', 0, 0, 0);
  face.material.vertexColors = true;
  face.scale.set(1.24, 1.1, 1.02);
  const eyebrows = [],
    eyes = [],
    ears = [],
    paws = [];
  for (const side of [-1, 1]) {
    const ear = group(head, side * 0.75, 0.81, 0);
    ear.rotation.z = -side * 0.48;
    ears.push(ear);
    const shape = new T.Shape();
    shape.moveTo(-0.54, -0.3);
    shape.quadraticCurveTo(-0.22, 0.84, 0, 0.79);
    shape.quadraticCurveTo(0.22, 0.84, 0.54, -0.3);
    shape.lineTo(-0.54, -0.3);
    const triangle = new T.ExtrudeGeometry(shape, {
      depth: 0.15,
      bevelEnabled: true,
      bevelSize: 0.09,
      bevelThickness: 0.1,
      bevelSegments: 5,
    });
    mesh(ear, triangle, point, 0, 0, -0.16);
    mesh(ear, triangle, '#998483', 0, 0.04, 0.061).scale.set(0.67, 0.69, 0.41);
    ball(head, '#b8b5b3', side * 0.224, -0.296, 0.89, 0.347, 0.236, 0.166);
    const eye = group(head, side * 0.458, 0.076, 0.958);
    eye.rotation.y = side * 0.31;
    eye.rotation.z = side * 0.135;
    eye.scale.x = 1.095;
    eyes.push(eye);
    ball(eye, brown, 0, 0, 0, 0.211, 0.163, 0.085);
    ball(eye, '#90abbf', 0, -0.008, 0.026, 0.195, 0.148, 0.088);
    ball(eye, '#16171f', -0.008, 0.021, 0.063, 0.156, 0.133, 0.074);
    ball(eye, '#fffef4', -0.063, 0.078, 0.131, 0.037);
    ball(eye, '#aacce2', 0.065, -0.046, 0.129, 0.017);
    // Broad lids keep the characteristic slightly unimpressed expression.
    tube(
      eye,
      point,
      0.036,
      [-0.203, 0.043, 0.052],
      [-0.09, 0.128, 0.087],
      [0.06, 0.148, 0.083],
      [0.208, 0.076, 0.03],
    );
    const brow = ball(head, brown, side * 0.46, 0.35, 0.914, 0.192, 0.037, 0.042);
    eyebrows.push(brow);
    for (let i = 0; i < 3; i++) {
      ball(
        head,
        '#7b7679',
        side * (0.32 + (i % 2) * 0.095),
        -0.233 - i * 0.062,
        1.039 - (i % 2) * 0.025,
        0.016,
      );
      tube(
        head,
        '#e8e4dc',
        0.007,
        [side * 0.51, -0.26 - i * 0.074, 0.955],
        [side * 1, -0.24 - i * 0.108, 0.954],
        [side * 1.35, -0.24 - i * 0.19, 0.891],
      );
    }
    const cup = group(head, side * 1.18, 0.05, -0.035);
    ball(cup, pad, 0, 0, 0, 0.27, 0.55, 0.54);
    ball(cup, navy, side * 0.134, 0.013, 0, 0.245, 0.48, 0.46);
    box(cup, '#e4b35f', side * 0.31, 0.02, 0.15, 0.07, 0.19, 0.18, 0.03);
    const paw = group(body, side * 0.6, 0.5, 1.56);
    const arm = ball(body, fur, 0, 0, 0, 0.255, 0.255, 0.65);
    const hand = group(paw);
    ball(hand, milk, 0, 0, 0, 0.337, 0.269, 0.32);
    for (let i = -1; i <= 1; i++) ball(hand, milk, i * 0.176, -0.08, 0.172, 0.145, 0.146, 0.16);
    const thumb = group(hand, -side * 0.19, 0.094, 0.045);
    ball(thumb, milk, 0, 0.15, 0, 0.131, 0.28, 0.139).rotation.z = side * 0.14;
    thumb.visible = false;
    paws.push({ arm, paw, thumb, side });
  }
  tube(
    head,
    pad,
    0.096,
    [-1.26, 0.16, -0.18],
    [-1.1, 0.92, -0.18],
    [-0.64, 1.23, -0.18],
    [0, 1.33, -0.18],
    [0.64, 1.23, -0.18],
    [1.1, 0.92, -0.18],
    [1.26, 0.16, -0.18],
  );
  const nose = new T.Shape();
  nose.moveTo(-0.116, 0.042);
  nose.quadraticCurveTo(0, 0.076, 0.116, 0.042);
  nose.quadraticCurveTo(0.068, -0.049, 0, -0.085);
  nose.quadraticCurveTo(-0.068, -0.049, -0.116, 0.042);
  mesh(
    head,
    new T.ExtrudeGeometry(nose, {
      depth: 0.044,
      bevelSize: 0.015,
      bevelThickness: 0.012,
      bevelSegments: 4,
    }),
    brown,
    0,
    -0.197,
    1.042,
  );
  const smile = group(head, 0, -0.27, 1.064);
  for (const side of [-1, 1])
    tube(
      smile,
      brown,
      0.016,
      [0, 0, 0],
      [side * 0.05, -0.078, 0],
      [side * 0.142, -0.084, 0],
      [side * 0.19, -0.065, 0],
    );
  const mouth = ball(head, brown, 0, -0.421, 1.035, 0.198, 0.136, 0.061);
  const tongue = ball(head, '#f78278', 0, -0.47, 1.096, 0.112, 0.048, 0.025);
  const fire = group(body);
  for (let i = 0; i < 9; i++) {
    const x = i * 0.345 - 1.38;
    const flame = group(fire, x, 3.07 - 0.26 * Math.abs(x), -0.5);
    for (const [c, r, h, z] of [
      ['#ec4924', 0.415, 1.3, 0],
      ['#ffb620', 0.258, 0.96, 0.27],
    ] as const) {
      const tip = mesh(flame, new T.ConeGeometry(r, h, 9), c, 0, 0.25, z);
      tip.rotation.z = 0.12 * Math.sin(i * 9);
      ball(flame, c, 0, 0.25 - h * 0.44, z, r, 0.34, r);
    }
  }
  return { body, head, ears, eyes, eyebrows, paws, mouth, tongue, smile, fire };
}
export function props(s: Studio) {
  const { scene, box, group, ball, cylinder, tube } = s;
  const cream = '#c6d0da',
    edge = '#798ca4',
    dark = '#192438',
    green = '#467c56';
  box(scene, '#392e30', 0, -0.19, 0.26, 9.34, 0.39, 3.38, 0.18);
  box(scene, '#a5704c', 0, -0.065, 0.26, 9.36, 0.25, 3.38, 0.12);
  box(scene, '#273a4d', -0.07, 0.086, 0.97, 5.97, 0.047, 1.61, 0.023);
  const board = group(scene, -1.436, 0.157, 1.01);
  board.rotation.x = 0.14;
  box(board, cream, 0, 0, 0, 2.96, 0.185, 1.04, 0.082);
  const keys = new Map<string, T.Mesh>();
  ['qwertyuiop', 'asdfghjkl', 'zxcvbnm'].forEach((row, j) => {
    Array.from(row).forEach((k, i) => {
      const key = box(
        board,
        i === 0 && j === 0 ? '#d39c62' : '#fff9e8',
        (i - (row.length - 1) / 2) * 0.277,
        0.139,
        -0.353 + j * 0.223,
        0.251,
        0.126,
        0.192,
        0.031,
      );
      keys.set(k, key);
    });
  });
  keys.set(' ', box(board, '#8ca7c1', 0, 0.144, 0.326, 1.4, 0.122, 0.19, 0.04));
  for (const d of [-1, 1]) box(board, edge, d * 1.21, 0.14, 0.258, 0.32, 0.13, 0.3, 0.04);
  const monitor = group(scene, 1.66, 1.84, -0.48);
  monitor.rotation.y = -0.21;
  box(monitor, edge, 0, -1.63, 0, 2.58, 0.24, 1.05, 0.105);
  box(monitor, cream, 0, -1.43, 0, 1.48, 0.516, 0.86, 0.16);
  box(monitor, cream, 0, 0, 0, 3.54, 2.72, 1.25, 0.235);
  box(monitor, edge, 0, 0.1, 0.584, 3.241, 2.115, 0.175, 0.083);
  box(monitor, dark, 0, 0.1, 0.669, 3.146, 2.015, 0.139, 0.067);
  for (let i = 0; i < 6; i++)
    box(monitor, edge, -1.411 + i * 0.09, -1.145, 0.626, 0.052, 0.155, 0.036, 0.018);
  box(monitor, '#dd7041', 1.34, -1.138, 0.642, 0.292, 0.161, 0.087, 0.037);
  ball(monitor, '#56aa75', 1.02, -1.14, 0.647, 0.048);
  box(monitor, '#d3bd9b', -0.11, -1.146, 0.64, 0.853, 0.071, 0.04, 0.018);
  const pot = group(scene, -3.77, 0.096, 0.29);
  cylinder(pot, '#a96146', 0, 0.327, 0, 0.38, 0.628, 0.294);
  cylinder(pot, '#ca8964', 0, 0.66, 0, 0.415, 0.136);
  cylinder(pot, brown, 0, 0.733, 0, 0.355, 0.035);
  for (let i = 0; i < 9; i++) {
    const a = i * 2.4;
    const leaf = ball(
      pot,
      i % 2 ? green : '#72a263',
      Math.cos(a) * 0.224,
      0.99 + i * 0.028,
      Math.sin(a) * 0.22,
      0.157,
      0.492,
      0.113,
    );
    leaf.rotation.z = -Math.cos(a) * 0.84;
    leaf.rotation.x = Math.sin(a) * 0.76;
  }
  const mug = group(scene, 3.825, 0.075, 1.12);
  cylinder(mug, '#e7b575', 0, 0.428, 0, 0.376, 0.737, 0.336);
  cylinder(mug, brown, 0, 0.804, 0, 0.33, 0.012);
  tube(
    mug,
    '#e7b575',
    0.072,
    [0.28, 0.67, 0],
    [0.57, 0.598, 0],
    [0.561, 0.32, 0],
    [0.287, 0.217, 0],
  );
  const mouse = ball(scene, cream, 0.824, 0.239, 1.173, 0.275, 0.155, 0.378);
  mouse.rotation.y = -0.32;
  box(scene, edge, 0.87, 0.382, 1.09, 0.041, 0.057, 0.122, 0.02);
  tube(
    scene,
    pad,
    0.024,
    [0.824, 0.25, 0.94],
    [0.98, 0.2, 0.6],
    [1.2, 0.17, 0.74],
    [1.5, 0.121, 0.46],
    [1.71, 0.2, 0.12],
  );
  const books = group(scene, 2.31, 0.106, 1.047);
  for (let i = 0; i < 2; i++) {
    const book = group(books, 0, i * 0.209, 0);
    book.rotation.y = i ? 0.05 : -0.13;
    box(book, i ? '#a96848' : '#244d6d', 0, 0.103, 0, 1.301, 0.202, 0.874);
    box(book, cream, 0.012, 0.104, 0.034, 1.247, 0.122, 0.847, 0.021);
  }
  return { monitor, keys };
}

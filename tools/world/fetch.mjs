import { createHash } from "node:crypto";
import { mkdirSync, readFileSync, existsSync, writeFileSync } from "node:fs";
import { execFileSync } from "node:child_process";
const dir = new URL("./.cache/boulder_01/", import.meta.url);
mkdirSync(new URL("textures/", dir), { recursive: true });
const sha = (buf) => createHash("sha256").update(buf).digest("hex");
const source = [
  [
    "source.gltf",
    "gltf/1k/boulder_01/boulder_01_1k.gltf",
    "51487934db898b4c24072780a451e34eca5c02e3ada24a62bbc600bbc4019e92",
  ],
  [
    "textures/boulder_01_arm_1k.jpg",
    "jpg/1k/boulder_01/boulder_01_arm_1k.jpg",
    "c57187c5746b6be913fa53846cb44ff78743e7ca5000f131c9627b99563c2b87",
  ],
  [
    "textures/boulder_01_diff_1k.jpg",
    "jpg/1k/boulder_01/boulder_01_diff_1k.jpg",
    "c38f0e918f6dc16b8d386ba3cdd89805c78320c119a1ceec85856f82b09a65b8",
  ],
  [
    "boulder_01.bin",
    "gltf/8k/boulder_01/boulder_01.bin",
    "7f5b06503d62bd95bfe9c6b8a354a5cc8ff04a4d271a8cf87a3e3125db4232d7",
  ],
  [
    "textures/boulder_01_nor_gl_1k.jpg",
    "jpg/1k/boulder_01/boulder_01_nor_gl_1k.jpg",
    "0810cf6e89d89bb6eb065b4d2e2855288f5dcbd2c15c6e40ab90d462021b50aa",
  ],
];
for (const [file, path, expected] of source) {
  const local = new URL(file, dir);
  if (existsSync(local) && sha(readFileSync(local)) === expected) continue;
  const data = execFileSync(
    "curl",
    [
      "-fsSL",
      "--retry",
      "2",
      "--max-time",
      "240",
      "https://dl.polyhaven.org/file/ph-assets/Models/" + path,
    ],
    { maxBuffer: 8 * 1024 * 1024 },
  );
  if (sha(data) !== expected) throw new Error("Source changed: " + path);
  writeFileSync(local, data);
}
console.log("Boulder 01 verified", dir.pathname);

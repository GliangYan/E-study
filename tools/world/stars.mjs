// Extract compact light peaks from the same ESO/S. Brunier panorama as the sky.
// This is a rendering aid, not an astronomical star catalogue.
import { writeFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import sharp from "sharp";

const root = new URL("../../web/public/world/", import.meta.url);
const {
  data,
  info: { width: w, height: h },
} = await sharp(fileURLToPath(new URL("milky-way.jpg", root)))
  .removeAlpha()
  .raw()
  .toBuffer({ resolveWithObject: true });
if (w !== 4096 || h !== 2048)
  throw new Error("Expected ESO 4096 x 2048 panorama");
const l = Uint8Array.from(
  { length: w * h },
  (_, i) => (data[3 * i] + data[3 * i + 1] * 2 + data[3 * i + 2]) / 4,
);
const peaks = [];
for (let y = 4; y < h - 4; y++) {
  const cosine = Math.sin((Math.PI * (y + 0.5)) / h);
  for (let x = 4; x < w - 4; x++) {
    const i = y * w + x,
      v = l[i];
    if (
      v < 70 ||
      v <= l[i - 1] ||
      v < l[i + 1] ||
      v <= l[i - w] ||
      v < l[i + w]
    )
      continue;
    if (v < Math.max(l[i - w - 1], l[i - w + 1], l[i + w - 1], l[i + w + 1]))
      continue;
    // Local contrast rejects broad bright knots in the galactic bulge.
    const floor =
      (l[i - 4] +
        l[i + 4] +
        l[i - 4 * w] +
        l[i + 4 * w] +
        l[i - 3 * w - 3] +
        l[i + 3 * w + 3] +
        l[i - 3 * w + 3] +
        l[i + 3 * w - 3]) /
      8;
    const score = (v - floor) * Math.min(1, cosine * 3);
    if (score < 58) continue;
    peaks.push({
      x,
      y,
      score,
      tint: Math.max(
        0,
        Math.min(255, 128 + (data[i * 3] - data[i * 3 + 2]) * 3),
      ),
    });
  }
}
// A single star may have multiple highlights within its photographic halo.
const used = new Uint8Array(w * h);
const selected = [];
for (const peak of peaks.sort((a, b) => b.score - a.score)) {
  const { x, y } = peak;
  if (used[y * w + x]) continue;
  selected.push(peak);
  if (selected.length === 8000) break;
  const rx = Math.ceil(5 / Math.sin((Math.PI * (y + 0.5)) / h));
  for (let j = Math.max(0, y - 5); j <= Math.min(h - 1, y + 5); j++) {
    for (let i = x - rx; i <= x + rx; i++) used[j * w + ((i + w) % w)] = 1;
  }
}
const bin = Buffer.alloc(selected.length * 6);
selected.forEach(({ x, y, score, tint }, i) => {
  bin.writeUInt16LE(x, i * 6);
  bin.writeUInt16LE(y, i * 6 + 2);
  bin[i * 6 + 4] = score;
  bin[i * 6 + 5] = tint;
});
await writeFile(new URL("stars.bin", root), bin);
console.log(
  selected.length,
  "peaks",
  selected[0],
  selected[500],
  selected.at(-1),
);

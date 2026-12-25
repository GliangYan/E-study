import { NodeIO } from "@gltf-transform/core";
import {
  EXTMeshoptCompression,
  KHRMeshQuantization,
} from "@gltf-transform/extensions";
import { meshopt } from "@gltf-transform/functions";
import { MeshoptEncoder, MeshoptDecoder } from "meshoptimizer";
import { join } from "node:path";
await Promise.all([MeshoptEncoder.ready, MeshoptDecoder.ready]);
const io = new NodeIO()
  .registerExtensions([EXTMeshoptCompression, KHRMeshQuantization])
  .registerDependencies({
    "meshopt.encoder": MeshoptEncoder,
    "meshopt.decoder": MeshoptDecoder,
  });
const [src, out, ...indices] = process.argv.slice(2);
for (const i of indices) {
  const name = "step-" + i + ".glb";
  const doc = await io.read(join(src, name));
  await doc.transform(meshopt({ encoder: MeshoptEncoder, level: "high" }));
  await io.write(join(out, name), doc);
  const decoded = await io.read(join(out, name));
  const mesh = decoded.getRoot().listMeshes()[0].listPrimitives()[0];
  console.log(name, mesh.getIndices().getCount() / 3, mesh.listSemantics());
}

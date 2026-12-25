import * as T from 'three';
import { GLTFLoader } from 'three/examples/jsm/loaders/GLTFLoader.js';
import { MeshoptDecoder } from 'three/examples/jsm/libs/meshopt_decoder.module.js';
import { KTX2Loader } from 'three/examples/jsm/loaders/KTX2Loader.js';
import basisJS from 'three/examples/jsm/libs/basis/basis_transcoder.js?url';
import basisWasm from 'three/examples/jsm/libs/basis/basis_transcoder.wasm?url';

export async function loadAssets(renderer: T.WebGLRenderer, compact: boolean, count: number) {
  const image = new T.TextureLoader();
  const gltf = new GLTFLoader().setMeshoptDecoder(MeshoptDecoder);
  const url = import.meta.env.BASE_URL + 'world/';
  const jpeg = (name: string, small = false) =>
    image.loadAsync(url + (compact && small ? 'mobile/' : '') + name + '.jpg');
  const manager = new T.LoadingManager();
  manager.setURLModifier((path) =>
    path === 'basis_transcoder.js' ? basisJS : path === 'basis_transcoder.wasm' ? basisWasm : path,
  );
  const ktx = new KTX2Loader(manager).setWorkerLimit(2).detectSupport(renderer);
  const material = async (name: string) => {
    if (compact) return jpeg(name);
    try {
      return await ktx.loadAsync(url + name + '.ktx2');
    } catch {
      return jpeg(name);
    }
  };
  try {
    const [day, night, normal, sea, clouds, map, normalMap, arm, panorama, stars, templates] =
      await Promise.all([
        jpeg('daymap', true),
        jpeg('nightmap', true),
        jpeg('normal'),
        jpeg('specular'),
        jpeg('clouds', true),
        material('diff'),
        material('nor_gl'),
        material('arm'),
        jpeg('milky-way', renderer.capabilities.maxTextureSize < 4096).catch(
          () => new T.DataTexture(new Uint8Array([0, 0, 0, 255]), 1, 1),
        ),
        new T.FileLoader()
          .setResponseType('arraybuffer')
          .loadAsync(url + 'stars.bin')
          .then((data) => (data instanceof ArrayBuffer ? data : new ArrayBuffer(0)))
          .catch(() => new ArrayBuffer(0)),
        Promise.all(
          Array.from(
            { length: Math.min(count, 4) },
            async (_, i) => (await gltf.loadAsync(url + 'step-' + i + '.glb')).scene,
          ),
        ),
      ]);
    // More menu entries reuse geometry and textures, never duplicate downloads.
    const models = Array.from({ length: count }, (_, i) => {
      const model = templates[i % templates.length];
      if (!model) throw new Error('Rock asset missing');
      return i < templates.length ? model : model.clone();
    });
    return { day, night, normal, sea, clouds, map, normalMap, arm, panorama, stars, models };
  } finally {
    ktx.dispose();
  }
}

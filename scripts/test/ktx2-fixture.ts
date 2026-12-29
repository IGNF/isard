/**
 * Writes the KTX2 contract test's fixture, `crates/technique/graphic-engine/data/ktx2.json`, from the reference
 * transcoder: Basis Universal's own (C++ compiled to WebAssembly), as three.js publishes it. Never edited by hand: run
 * this again when an image or the list of formats changes.
 *
 *   bun scripts/test/ktx2-fixture.ts
 *
 * Three images: the Lille tile's (`lille_ktx2.glb`), opaque, compressed as ETC1S; `alpha_etc1s.ktx2`, ETC1S with alpha
 * (KTX-Software's `tests/resources/ktx2/alpha_simple_blze.ktx2`, The Khronos Group, Apache-2.0); `uastc.ktx2`, UASTC
 * (three.js's `examples/textures/ktx2/2d_uastc.ktx2`, MIT). For each format isard transcodes them to, each mip level's
 * size and the fingerprint (FNV-1a, 32 bits) of the bytes the reference gives, uncompressed pixels included. Read by the
 * Rust test `crates/technique/graphic-engine/tests/ktx2.rs`.
 */

import { readFileSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join } from 'node:path';

/** What this script calls of the transcoder's module */
interface BasisFile {
  startTranscoding(): number;
  getLevels(): number;
  getImageLevelInfo(level: number, layer: number, face: number): { origWidth: number; origHeight: number };
  getImageTranscodedSizeInBytes(level: number, layer: number, face: number, format: number): number;
  transcodeImage(
    out: Uint8Array,
    level: number,
    layer: number,
    face: number,
    format: number,
    alphaForOpaqueFormats: number,
    channel0: number,
    channel1: number,
  ): number;
}

interface BasisModule {
  initializeBasis(): void;
  KTX2File: new (bytes: Uint8Array) => BasisFile;
}

const root = join(import.meta.dirname, '../..');
const data = join(root, 'crates/technique/graphic-engine/data');
const three = join(root, 'packages/typescript/node_modules/three');
const basis = join(three, 'examples/jsm/libs/basis');

/** Basis Universal's number of each format (`transcoder_texture_format`) */
const FORMATS = { etc1: 0, etc2: 1, bc1: 2, bc3: 3, bc7: 6, astc: 10, uncompressed: 13 };

/** FNV-1a of `bytes`, 32 bits */
const fingerprint = (bytes: Uint8Array): number =>
  bytes.reduce((hash, byte) => Math.imul(hash ^ byte, 0x01000193) >>> 0, 0x811c9dc5);

/** The first KTX2 image of a glTF binary (a JPEG one stands beside it for other readers): its bytes in the binary chunk */
const ktx2Image = (glb: Buffer): Uint8Array => {
  const jsonLength = glb.readUInt32LE(12);
  const json = JSON.parse(glb.toString('utf8', 20, 20 + jsonLength));
  const image = json.images.find(({ mimeType }: { mimeType: string }) => mimeType === 'image/ktx2');
  const { byteOffset = 0, byteLength } = json.bufferViews[image.bufferView];
  const start = 20 + jsonLength + 8 + byteOffset;

  return new Uint8Array(glb.subarray(start, start + byteLength));
};

// Emscripten's script, a CommonJS one in a package of ES modules: run as a function, given what it takes from Node
const script = readFileSync(join(basis, 'basis_transcoder.js'), 'utf8');
const makeTranscoder = new Function('require', '__dirname', `${script}; return BASIS;`)(
  createRequire(import.meta.url),
  basis,
);
const transcoder: BasisModule = await makeTranscoder({
  wasmBinary: readFileSync(join(basis, 'basis_transcoder.wasm')),
});

transcoder.initializeBasis();

/** An image as the reference transcodes it to each of `names` */
const transcoded = (name: string, bytes: Uint8Array, names: readonly (keyof typeof FORMATS)[]) => {
  const file = new transcoder.KTX2File(bytes);

  if (!file.startTranscoding()) throw new Error(`the reference does not read ${name}`);

  return Object.fromEntries(
    names.map((format) => [
      format,
      Array.from({ length: file.getLevels() }, (_, level) => {
        const { origWidth: width, origHeight: height } = file.getImageLevelInfo(level, 0, 0);
        const out = new Uint8Array(file.getImageTranscodedSizeInBytes(level, 0, 0, FORMATS[format]));

        if (!file.transcodeImage(out, level, 0, 0, FORMATS[format], 0, -1, -1)) {
          throw new Error(`the reference does not transcode level ${level} of ${name} to ${format}`);
        }

        return { width, height, fingerprint: fingerprint(out) };
      }),
    ]),
  );
};

const lille = ktx2Image(readFileSync(join(data, 'lille_ktx2.glb')));
const alpha = new Uint8Array(readFileSync(join(data, 'alpha_etc1s.ktx2')));
const uastc = new Uint8Array(readFileSync(join(data, 'uastc.ktx2')));
const { version } = JSON.parse(readFileSync(join(three, 'package.json'), 'utf8'));
const fixture = {
  $comment:
    'Made by `bun scripts/test/ktx2-fixture.ts`; never edited by hand. For each image and each format, the size of each mip level and the FNV-1a fingerprint of its bytes as the reference transcodes them',
  reference: `Basis Universal's transcoder, as three ${version} publishes it (examples/jsm/libs/basis)`,
  lille: transcoded('the Lille tile', lille, ['etc1', 'bc1', 'uncompressed']),
  alpha: transcoded('alpha_etc1s.ktx2', alpha, ['etc2', 'bc3', 'uncompressed']),
  uastc: transcoded('uastc.ktx2', uastc, ['astc', 'bc7', 'uncompressed']),
};

writeFileSync(join(data, 'ktx2.json'), `${JSON.stringify(fixture, null, 2)}\n`);
console.log('crates/technique/graphic-engine/data/ktx2.json: 3 images');

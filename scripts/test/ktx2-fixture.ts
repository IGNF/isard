/**
 * Writes the KTX2 contract test's fixture, `crates/technique/graphic-engine/data/ktx2.json`, from the reference
 * transcoder: Basis Universal's own (C++ compiled to WebAssembly), as three.js publishes it. Never edited by hand: run
 * this again when the image or the list of formats changes.
 *
 *   bun scripts/test/ktx2-fixture.ts
 *
 * The image is the one of the Lille tile (`lille_ktx2.glb`). For each format a GPU may read, each mip level's size and
 * the fingerprint (FNV-1a, 32 bits) of the bytes the reference transcodes it to, uncompressed pixels included. Read by
 * the Rust test `crates/technique/graphic-engine/tests/ktx2.rs`.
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
const FORMATS = { astc: 10, bptc: 6, etc: 0, s3tc: 2, uncompressed: 13 };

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

const file = new transcoder.KTX2File(ktx2Image(readFileSync(join(data, 'lille_ktx2.glb'))));

if (!file.startTranscoding()) {
  throw new Error('the reference does not read the image');
}

const formats = Object.entries(FORMATS).map(([name, format]) => {
  const levels = Array.from({ length: file.getLevels() }, (_, level) => {
    const { origWidth: width, origHeight: height } = file.getImageLevelInfo(level, 0, 0);
    const bytes = new Uint8Array(file.getImageTranscodedSizeInBytes(level, 0, 0, format));

    if (!file.transcodeImage(bytes, level, 0, 0, format, 0, -1, -1)) {
      throw new Error(`the reference does not transcode level ${level} to ${name}`);
    }

    return { width, height, fingerprint: fingerprint(bytes) };
  });

  return [name, levels];
});
const { version } = JSON.parse(readFileSync(join(three, 'package.json'), 'utf8'));
const fixture = {
  $comment:
    'Made by `bun scripts/test/ktx2-fixture.ts`; never edited by hand. For each format, the size of each mip level and the FNV-1a fingerprint of its bytes as the reference transcodes them',
  reference: `Basis Universal's transcoder, as three ${version} publishes it (examples/jsm/libs/basis)`,
  formats: Object.fromEntries(formats),
};

writeFileSync(join(data, 'ktx2.json'), `${JSON.stringify(fixture, null, 2)}\n`);
console.log(`crates/technique/graphic-engine/data/ktx2.json: ${formats.length} formats of ${file.getLevels()} levels`);

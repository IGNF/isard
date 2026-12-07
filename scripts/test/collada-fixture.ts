/**
 * Writes the COLLADA characterization fixture, `crates/technique/graphic-engine/data/collada.json`, from the page's
 * former reader (`parseCollada` of `packages/typescript/src/city/collada.ts`, before it was ported to Rust): what it
 * made of each document of `crates/technique/graphic-engine/data/collada/` and its textures. The Rust reader
 * (`formats::collada`, test `crates/technique/graphic-engine/tests/collada.rs`) must read the same. Never edited by
 * hand.
 *
 *   bun scripts/test/collada-fixture.ts
 *
 * Per document, each primitive of the glTF binary it made, in its order: its vertices, triangles, the bounds of its
 * positions (glTF's axes, metres), of its texture coordinates (none without a texture), the sums of its positions and
 * of its indices (the vertices' order), its color, the path of its image; and the images, by path.
 */

import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { colladaImages, parseCollada } from '../../packages/typescript/src/city/collada.ts';

const root = join(import.meta.dir, '../..');
const data = join(root, 'crates/technique/graphic-engine/data');
const DOCUMENTS = ['building.dae', 'textured.dae'];

/** glTF's JSON and an accessor's values */
const read = (glb: Uint8Array) => {
  const view = new DataView(glb.buffer, glb.byteOffset);
  const length = view.getUint32(12, true);
  const gltf = JSON.parse(new TextDecoder().decode(glb.subarray(20, 20 + length)));
  const bin = glb.byteOffset + 28 + length;
  const values = (index: number): number[] => {
    const accessor = gltf.accessors[index];
    const bufferView = gltf.bufferViews[accessor.bufferView];
    const size = { SCALAR: 1, VEC2: 2, VEC3: 3 }[accessor.type as string] ?? 1;
    const start = bin + (bufferView.byteOffset ?? 0);
    const bytes = glb.buffer.slice(start, start + accessor.count * size * 4);

    return [...(accessor.componentType === 5125 ? new Uint32Array(bytes) : new Float32Array(bytes))];
  };

  return { gltf, values };
};

/** The bounds of values `size` a vertex */
const bounds = (values: number[], size: number): number[][] => {
  const min = Array.from({ length: size }, () => Number.POSITIVE_INFINITY);
  const max = Array.from({ length: size }, () => Number.NEGATIVE_INFINITY);

  values.forEach((v, i) => {
    min[i % size] = Math.min(min[i % size] ?? v, v);
    max[i % size] = Math.max(max[i % size] ?? v, v);
  });

  return [min, max];
};

const sum = (values: number[]) => values.reduce((a, b) => a + b, 0);

const documents = Object.fromEntries(
  DOCUMENTS.map((name) => {
    const source = readFileSync(join(data, 'collada', name), 'utf8');
    const paths = colladaImages(source);
    const images = Object.fromEntries(
      paths.flatMap((path) => {
        try {
          return [[path, new Uint8Array(readFileSync(join(data, 'collada', path)))]];
        } catch {
          return [];
        }
      }),
    );
    const { gltf, values } = read(parseCollada(source, images));
    type Primitive = { attributes: { POSITION: number; TEXCOORD_0?: number }; indices: number; material: number };
    const primitives = (gltf.meshes[0].primitives as Primitive[]).map(({ attributes, indices, material }) => {
      const positions = values(attributes.POSITION);
      const corners = values(indices);
      const pbr = gltf.materials[material].pbrMetallicRoughness;
      const texture = pbr.baseColorTexture?.index as number | undefined;
      const image = texture === undefined ? null : gltf.images[gltf.textures[texture].source];

      return {
        vertices: positions.length / 3,
        triangles: corners.length / 3,
        bounds: bounds(positions, 3),
        uvBounds: attributes.TEXCOORD_0 === undefined ? null : bounds(values(attributes.TEXCOORD_0), 2),
        positionSum: sum(positions),
        indexSum: sum(corners),
        color: pbr.baseColorFactor,
        image: image && paths.find((path) => images[path]?.byteLength === gltf.bufferViews[image.bufferView].byteLength),
      };
    });

    return [
      name,
      {
        imagePaths: paths,
        images: Object.entries(images).map(([path, bytes]) => ({ path, bytes: bytes.byteLength })),
        primitives,
      },
    ];
  }),
);

writeFileSync(
  join(data, 'collada.json'),
  `${JSON.stringify(
    {
      $comment:
        'Made by `bun scripts/test/collada-fixture.ts` from the former page reader `parseCollada` (TypeScript, before its port to Rust); never edited by hand. Per document of `collada/`: the paths of its images, those found, and each primitive in order (positions in glTF axes, metres)',
      tolerance: {
        position: 0.00001,
        sum: 0.001,
        $comment: 'Positions within 0.01 mm (both in f32), sums of positions within 1 mm; counts, indices and colors exact',
      },
      documents,
    },
    undefined,
    2,
  )}\n`,
);

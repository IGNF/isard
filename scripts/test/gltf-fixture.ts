/**
 * Writes the glTF contract test's fixture, `tests/fixtures/gltf.json`, from the reference reader: glTF Transform
 * (`@gltf-transform/core`, its extensions, Draco through `draco3dgltf`, meshopt through `meshoptimizer`). Never edited
 * by hand: run this again when a model or a summary changes.
 *
 *   bun scripts/test/gltf-fixture.ts              # the fixture, from the models in the repository
 *   bun scripts/test/gltf-fixture.ts --download   # first the Khronos models again, then the fixture
 *
 * The models, in `crates/technique/graphic-engine/data/` (read by the Rust test `crates/technique/graphic-engine/tests/
 * gltf.rs`):
 *
 * - Khronos glTF-Sample-Assets at a fixed commit (`KHRONOS`), written as glTF binaries (`--download`): interleaved and
 *   sparse accessors, every primitive mode, `KHR_texture_transform`, a skin, morph targets, a textured box; and that
 *   box compressed here with Draco and with meshopt (and its quantization);
 * - tiles of the repository: the Lille photomesh in its forms (quantized, Draco, KTX2) and points compressed with
 *   meshopt.
 *
 * Per model, the scene walked as the glTF specification says (the default scene's nodes, depth first, each node's
 * world matrix): for each triangle primitive (modes 4, 5 and 6) its vertices, triangles, bounds in the scene (its
 * morph targets at their weights at rest), the bounds of the texture coordinates of its base color texture (through
 * `KHR_texture_transform`), its base color factor and its morph targets; for each point primitive (mode 0) its count
 * and bounds; the images its base color textures use; its animations' names. Lines are not drawn by isard: left out.
 */

import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { type Document, type Material, type Node, NodeIO, type Primitive } from '@gltf-transform/core';
import { ALL_EXTENSIONS, type Transform } from '@gltf-transform/extensions';
import { draco, meshopt } from '@gltf-transform/functions';
import { $ } from 'bun';
import draco3d from 'draco3dgltf';
import { MeshoptDecoder, MeshoptEncoder } from 'meshoptimizer';

const root = join(import.meta.dir, '../..');
const data = 'crates/technique/graphic-engine/data';
const version = (name: string) =>
  (JSON.parse(readFileSync(join(root, 'node_modules', name, 'package.json'), 'utf8')) as { version: string }).version;

/** glTF-Sample-Assets' commit the models are taken from */
const KHRONOS = 'e124e8d8d7330a5372bc2b4d00d39a4a9d7997ea';
const khronos = (path: string) =>
  `https://raw.githubusercontent.com/KhronosGroup/glTF-Sample-Assets/${KHRONOS}/Models/${path}`;

/** The Khronos models: their file here and where they were taken */
const DOWNLOADED = [
  ['Box.glb', 'Box/glTF-Binary/Box.glb'],
  ['BoxInterleaved.glb', 'BoxInterleaved/glTF-Binary/BoxInterleaved.glb'],
  ['SimpleSparseAccessor.glb', 'SimpleSparseAccessor/glTF/SimpleSparseAccessor.gltf'],
  ['MeshPrimitiveModes.glb', 'MeshPrimitiveModes/glTF/MeshPrimitiveModes.gltf'],
  ['TextureTransformTest.glb', 'TextureTransformTest/glTF/TextureTransformTest.gltf'],
  ['RiggedSimple.glb', 'RiggedSimple/glTF-Binary/RiggedSimple.glb'],
  ['AnimatedMorphCube.glb', 'AnimatedMorphCube/glTF-Binary/AnimatedMorphCube.glb'],
  ['BoxTextured.glb', 'BoxTextured/glTF-Binary/BoxTextured.glb'],
] as const;

/** The models of the fixture: their file (in `data` unless a path is given) and where they come from */
const MODELS: [file: string, source: string][] = [
  ...DOWNLOADED.map(([file, path]): [string, string] => [file, khronos(path)]),
  ['BoxTextured_draco.glb', 'BoxTextured.glb compressed by glTF Transform draco()'],
  ['BoxTextured_meshopt.glb', 'BoxTextured.glb compressed by glTF Transform meshopt()'],
  [
    'legacy/crates/tiles3d/data/lille_q.glb',
    'a tile of the Lille photomesh (Métropole Européenne de Lille, 2020), quantized',
  ],
  ['legacy/crates/tiles3d/data/lille_draco.glb', 'the same tile, Draco'],
  [
    'legacy/crates/tiles3d/data/lille_ktx2.glb',
    'the same tile, its image in KTX2 (with the 3D Tiles tests until they move)',
  ],
  ['helix_points_meshopt.glb', 'points along a helix, meshopt'],
];

const io = new NodeIO(fetch)
  .setAllowNetwork(true)
  .registerExtensions(ALL_EXTENSIONS)
  .registerDependencies({
    'draco3d.decoder': await draco3d.createDecoderModule(),
    'draco3d.encoder': await draco3d.createEncoderModule(),
    'meshopt.decoder': MeshoptDecoder,
    'meshopt.encoder': MeshoptEncoder,
  });

/** The Khronos models written again as glTF binaries, and the textured box compressed */
const download = async () => {
  mkdirSync(join(root, data), { recursive: true });
  for (const [file, path] of DOWNLOADED) {
    writeFileSync(join(root, data, file), await io.writeBinary(await io.read(khronos(path))));
  }

  await MeshoptEncoder.ready;

  const box = () => io.read(join(root, data, 'BoxTextured.glb'));

  writeFileSync(
    join(root, data, 'BoxTextured_draco.glb'),
    await io.writeBinary(await (await box()).transform(draco())),
  );
  writeFileSync(
    join(root, data, 'BoxTextured_meshopt.glb'),
    await io.writeBinary(await (await box()).transform(meshopt({ encoder: MeshoptEncoder }))),
  );
};

type Vec3 = [number, number, number];
type Bounds = [number[], number[]];

/** The bounds of points given flat, `width` numbers each */
const boundsOf = (values: number[], width: number): Bounds => {
  const min = new Array(width).fill(Infinity);
  const max = new Array(width).fill(-Infinity);

  values.forEach((v, i) => {
    min[i % width] = Math.min(min[i % width], v);
    max[i % width] = Math.max(max[i % width], v);
  });

  return [min, max];
};

/** A value of an array, an error when it is missing */
const at = (values: ArrayLike<number>, index: number): number => {
  const value = values[index];

  if (value === undefined) {
    throw new Error(`Missing value at index ${index} of ${values.length}`);
  }

  return value;
};

/** The first three numbers of an array as a point */
const vec3 = (values: ArrayLike<number>): Vec3 => [at(values, 0), at(values, 1), at(values, 2)];

/** A point through a column-major 4×4 matrix */
const transformPoint = (m: ArrayLike<number>, [x, y, z]: Vec3): Vec3 => [
  at(m, 0) * x + at(m, 4) * y + at(m, 8) * z + at(m, 12),
  at(m, 1) * x + at(m, 5) * y + at(m, 9) * z + at(m, 13),
  at(m, 2) * x + at(m, 6) * y + at(m, 10) * z + at(m, 14),
];

/** A primitive's positions in the scene: its morph targets at their weights at rest, then its node's world matrix */
const scenePositions = (node: Node, primitive: Primitive): number[] => {
  const position = primitive.getAttribute('POSITION');

  if (!position) {
    return [];
  }

  const weights = node.getWeights().length > 0 ? node.getWeights() : (node.getMesh()?.getWeights() ?? []);
  const targets = primitive.listTargets();
  const world = node.getWorldMatrix();

  return Array.from({ length: position.getCount() }, (_, i) => {
    const moved = targets.reduce<Vec3>(
      (p, target, t) => {
        const offset = target.getAttribute('POSITION')?.getElement(i, []);
        const weight = weights[t];

        if (!offset || !weight) {
          return p;
        }

        const [ox, oy, oz] = vec3(offset);

        return [p[0] + ox * weight, p[1] + oy * weight, p[2] + oz * weight];
      },
      vec3(position.getElement(i, [])),
    );

    return transformPoint(world, moved);
  }).flat();
};

/** The base color texture of a material: its uv set and its `KHR_texture_transform` */
const baseColorTexture = (material: Material | null) => {
  const info = material?.getBaseColorTextureInfo();
  const transform = info?.getExtension<Transform>('KHR_texture_transform') ?? null;

  return { info, transform, set: transform?.getTexCoord() ?? info?.getTexCoord() ?? 0 };
};

/** Texture coordinates through `KHR_texture_transform`: offset + rotation · (scale · uv) */
const transformedUvs = (uvs: number[], transform: Transform | null): number[] => {
  if (!transform) {
    return uvs;
  }

  const [ox, oy] = transform.getOffset();
  const [sx, sy] = transform.getScale();
  const [sin, cos] = [Math.sin(transform.getRotation()), Math.cos(transform.getRotation())];

  return uvs.flatMap((_, i) => {
    if (i % 2 === 1) {
      return [];
    }

    const [u, v] = [at(uvs, i) * sx, at(uvs, i + 1) * sy];

    return [cos * u + sin * v + ox, -sin * u + cos * v + oy];
  });
};

/** What the reference reads of a model */
const summary = (document: Document) => {
  const rootObject = document.getRoot();
  const scene = rootObject.getDefaultScene() ?? rootObject.listScenes()[0];
  const triangles: object[] = [];
  const points: object[] = [];
  const images = new Set<unknown>();
  const visit = (node: Node) => {
    for (const primitive of node.getMesh()?.listPrimitives() ?? []) {
      const mode = primitive.getMode();
      const positions = scenePositions(node, primitive);
      const vertices = positions.length / 3;

      if (vertices === 0) {
        continue;
      }
      if (mode === 0) {
        points.push({ count: vertices, bounds: boundsOf(positions, 3) });
      } else if (mode >= 4) {
        const material = primitive.getMaterial();
        const { info, transform, set } = baseColorTexture(material);
        const uv = primitive.getAttribute(`TEXCOORD_${set}`);
        const uvs = uv ? Array.from({ length: vertices }, (_, i) => uv.getElement(i, [])).flat() : [];
        const indices = primitive.getIndices()?.getCount() ?? vertices;
        const texture = material?.getBaseColorTexture() ?? null;

        if (texture) {
          images.add(texture);
        }
        triangles.push({
          vertices,
          triangles: mode === 4 ? indices / 3 : indices - 2,
          bounds: boundsOf(positions, 3),
          uvBounds:
            uvs.length > 0
              ? boundsOf(transformedUvs(uvs, info ? transform : null), 2)
              : [
                  [0, 0],
                  [0, 0],
                ],
          color: (material?.getBaseColorFactor() ?? [1, 1, 1, 1]).map((c) => Math.min(Math.max(c, 0), 1)),
          textured: texture !== null,
          targets: primitive.listTargets().length,
        });
      }
    }
    node.listChildren().forEach(visit);
  };

  scene?.listChildren().forEach(visit);

  return {
    triangles,
    points,
    images: images.size,
    clips: rootObject.listAnimations().map((a, n) => a.getName() || `Animation ${n}`),
  };
};

if (process.argv.includes('--download')) {
  await download();
}

const models = [];

for (const [file, source] of MODELS) {
  const path = file.includes('/') ? file : `${data}/${file}`;

  models.push({ file: path, source, ...summary(await io.read(join(root, path))) });
}

const fixture = {
  $comment:
    'Made by `bun scripts/test/gltf-fixture.ts` from the reference reader; never edited by hand. Each model: its triangle primitives and point primitives in the order of the scene walked depth first, each node once a use',
  reference: `@gltf-transform/core ${version('@gltf-transform/core')}, draco3dgltf ${version('draco3dgltf')}, meshoptimizer ${version('meshoptimizer')}`,
  khronos: `KhronosGroup/glTF-Sample-Assets ${KHRONOS}`,
  tolerance: {
    position: 1e-4,
    relative: 1e-6,
    uv: 1e-5,
    color: 1e-6,
    $comment:
      'Positions within 0.1 mm plus a part in a million of their size (isard keeps them in f32 about an anchor), texture coordinates within 1e-5, colors within 1e-6; every count exactly',
  },
  models,
};

const out = join(root, 'tests/fixtures/gltf.json');

writeFileSync(out, `${JSON.stringify(fixture, null, 2)}\n`);
await $`${join(root, 'node_modules/.bin/biome')} format --write ${out}`.quiet();
console.log(`tests/fixtures/gltf.json: ${models.length} models`);

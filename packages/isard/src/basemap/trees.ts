/**
 * The trees of a vector map (`VectorTiles.trees`): a low-poly tree made here as a glTF binary (no file to download),
 * its trunk and its crown flat-shaded in their colors, and the style layers they grow on by default.
 */

import type { StyleLayer } from './vectorstyle.ts';

/** Numbers of a tree in the workers' answer: longitude, latitude, scale, heading, rank */
export const TREE_NUMBERS = 5;

/** A point or a vector: x, y, z */
type Vec3 = [number, number, number];

/** Sides of the trunk and of the crown */
const SIDES = 7;

/** Colors of the trunk and of the crown (linear RGBA, as glTF's `baseColorFactor`) */
export interface TreeColors {
  trunk: [number, number, number, number];
  crown: [number, number, number, number];
}

const DEFAULT_COLORS: TreeColors = {
  trunk: [0.2, 0.12, 0.07, 1],
  crown: [0.12, 0.27, 0.08, 1],
};

/** A solid of revolution around the vertical (glTF +Y up), flat-shaded: rings of (height, radius), a point at the
 * top when its radius is 0; the triangles' positions and normals, one normal per face */
const revolve = (rings: [height: number, radius: number][]): { positions: number[]; normals: number[] } => {
  const at = (k: number, [h, r]: [number, number]): Vec3 => {
    const a = (k / SIDES) * Math.PI * 2;

    return [Math.cos(a) * r, h, Math.sin(a) * r];
  };
  const positions: number[] = [];
  const normals: number[] = [];
  const face = (a: Vec3, b: Vec3, c: Vec3) => {
    const u: Vec3 = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    const v: Vec3 = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    const n: Vec3 = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
    const length = Math.hypot(...n);

    // A degenerate face (two points at the apex) is left out
    if (length === 0) return;
    positions.push(...a, ...b, ...c);
    [0, 1, 2].forEach(() => {
      normals.push(n[0] / length, n[1] / length, n[2] / length);
    });
  };

  rings.slice(1).forEach((ring, i) => {
    const below = rings[i] ?? ring;

    Array.from({ length: SIDES }, (_, k) => k).forEach((k) => {
      const [a, b] = [at(k, below), at(k + 1, below)];
      const [c, d] = [at(k, ring), at(k + 1, ring)];

      // Counter-clockwise seen from outside
      face(a, c, b);
      face(b, c, d);
    });
  });
  // The bottom closed: seen from below
  const base = rings[0];

  if (base && base[1] > 0) {
    Array.from({ length: SIDES }, (_, k) => k).forEach((k) => {
      face([0, base[0], 0], at(k, base), at(k + 1, base));
    });
  }

  return { positions, normals };
};

/** Lowest and highest of interleaved x, y, z (glTF needs them on positions) */
const bounds = (xyz: number[]): { min: number[]; max: number[] } => {
  const axes = [0, 1, 2].map((a) => xyz.filter((_, i) => i % 3 === a));

  return { min: axes.map((v) => Math.min(...v)), max: axes.map((v) => Math.max(...v)) };
};

/**
 * A tree as a glTF binary, about 10 metres high: a trunk and a rounded crown in `colors`, one mesh of two primitives,
 * its front +Z (`ModelInstance.heading` turns it), standing on its origin
 */
export const treeModel = (colors: Partial<TreeColors> = {}): Uint8Array<ArrayBuffer> => {
  const { trunk, crown } = { ...DEFAULT_COLORS, ...colors };
  const parts = [
    revolve([
      [0, 0.28],
      [3.2, 0.2],
    ]),
    revolve([
      [2.4, 0.6],
      [3.6, 2.4],
      [5.6, 2.9],
      [7.8, 2.3],
      [9.4, 1.1],
      [10.2, 0],
    ]),
  ];
  // The buffer: each part's positions then normals, 4-byte floats
  const floats = parts.flatMap((p) => [...p.positions, ...p.normals]);
  const bin = new Float32Array(floats);
  const views = parts.flatMap((p, i) => {
    const before = parts.slice(0, i).reduce((n, q) => n + (q.positions.length + q.normals.length) * 4, 0);

    return [
      { buffer: 0, byteOffset: before, byteLength: p.positions.length * 4, target: 34962 },
      { buffer: 0, byteOffset: before + p.positions.length * 4, byteLength: p.normals.length * 4, target: 34962 },
    ];
  });
  const accessors = parts.flatMap((p, i) => [
    { bufferView: i * 2, componentType: 5126, count: p.positions.length / 3, type: 'VEC3', ...bounds(p.positions) },
    { bufferView: i * 2 + 1, componentType: 5126, count: p.normals.length / 3, type: 'VEC3' },
  ]);
  const gltf = {
    asset: { version: '2.0', generator: 'isard' },
    scene: 0,
    scenes: [{ nodes: [0] }],
    nodes: [{ mesh: 0 }],
    meshes: [
      {
        primitives: parts.map((_, i) => ({ attributes: { POSITION: i * 2, NORMAL: i * 2 + 1 }, material: i })),
      },
    ],
    materials: [trunk, crown].map((color) => ({
      pbrMetallicRoughness: { baseColorFactor: color, metallicFactor: 0, roughnessFactor: 1 },
    })),
    accessors,
    bufferViews: views,
    buffers: [{ byteLength: bin.byteLength }],
  };
  // The chunks padded to 4 bytes: the JSON with spaces, the binary with zeros
  const json = new TextEncoder().encode(JSON.stringify(gltf));
  const jsonLength = Math.ceil(json.length / 4) * 4;
  const binLength = Math.ceil(bin.byteLength / 4) * 4;
  const out = new Uint8Array(12 + 8 + jsonLength + 8 + binLength);
  const view = new DataView(out.buffer);

  view.setUint32(0, 0x46546c67, true);
  view.setUint32(4, 2, true);
  view.setUint32(8, out.length, true);
  view.setUint32(12, jsonLength, true);
  view.setUint32(16, 0x4e4f534a, true);
  out.fill(0x20, 20, 20 + jsonLength);
  out.set(json, 20);
  view.setUint32(20 + jsonLength, binLength, true);
  view.setUint32(24 + jsonLength, 0x004e4942, true);
  out.set(new Uint8Array(bin.buffer), 28 + jsonLength);

  return out;
};

/** Whether a style layer is OpenMapTiles' grass (the lawns of parks and gardens among it) */
const isGrass = (layer: StyleLayer): boolean => layer['source-layer'] === 'landcover' && /grass/i.test(layer.id);

/**
 * Whether trees grow on a style layer by default: the woods and forests of the style's fills (OpenMapTiles'
 * `landcover` wood, PLAN IGN's forests) and the grass of its parks and gardens; not the wooded relief of PLAN IGN,
 * which repeats its forests, nor OpenMapTiles' `park` layer (protected areas and historic sites: a river's banks
 * among them)
 */
export const isWoodland = (layer: StyleLayer): boolean =>
  layer.type === 'fill' &&
  layer['source-layer'] !== 'oro_relief' &&
  (/wood|forest|for[eê]t/i.test(layer.id) || isGrass(layer));

/** Default spacing of the trees of a layer (metres): close in woods and forests, apart on grass */
export const treeSpacing = (layer: StyleLayer): number => (isGrass(layer) ? 25 : 9);

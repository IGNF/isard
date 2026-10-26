/**
 * The trees of a vector map (`VectorTiles.trees`): low-poly trees made here as glTF binaries (no file to download), a
 * broadleaved one and a conifer, their trunk and crown flat-shaded in their colors; the style layers they grow on by
 * default, and the share of conifers in a wood from its data.
 */

import type { Value } from './mvt.ts';
import type { StyleLayer } from './vectorstyle.ts';

/** Numbers of a tree in the workers' answer: longitude, latitude, scale, heading, rank, kind (0 broadleaved, 1
 * conifer) */
export const TREE_NUMBERS = 6;

/** A point or a vector: x, y, z */
type Vec3 = [number, number, number];

/** Sides of the trunk and of the crown near the view; of the crown far away (a pyramid), of the trunk there */
const SIDES = 7;
const FAR_SIDES = 4;
const FAR_TRUNK_SIDES = 3;

/** Colors of the trunk, of the broadleaved crown and of the conifers' (linear RGBA, as glTF's `baseColorFactor`) */
export interface TreeColors {
  trunk: [number, number, number, number];
  crown: [number, number, number, number];
  conifer: [number, number, number, number];
}

const DEFAULT_COLORS: TreeColors = {
  trunk: [0.2, 0.12, 0.07, 1],
  crown: [0.12, 0.27, 0.08, 1],
  conifer: [0.05, 0.16, 0.08, 1],
};

/** A solid of revolution around the vertical (glTF +Y up), flat-shaded: rings of (height, radius), a point at the
 * top when its radius is 0; the triangles' positions and normals, one normal per face */
export const revolve = (
  rings: [height: number, radius: number][],
  sides = SIDES,
): { positions: number[]; normals: number[] } => {
  const at = (k: number, [h, r]: [number, number]): Vec3 => {
    const a = (k / sides) * Math.PI * 2;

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

    Array.from({ length: sides }, (_, k) => k).forEach((k) => {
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
    Array.from({ length: sides }, (_, k) => k).forEach((k) => {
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

/** Parts flat-shaded in their colors as a glTF binary: one mesh of a primitive each, its front +Z
 * (`ModelInstance.heading` turns it), standing on its origin */
export const glb = (
  parts: { positions: number[]; normals: number[] }[],
  colors: TreeColors[keyof TreeColors][],
): Uint8Array<ArrayBuffer> => {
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
    materials: colors.map((color) => ({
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

/**
 * A broadleaved tree as a glTF binary, about 10 metres high: a trunk and a rounded crown in `colors`; `far`: the
 * same simplified for far away, a few faces (some 30 triangles instead of 100)
 */
export const treeModel = (colors: Partial<TreeColors> = {}, far = false): Uint8Array<ArrayBuffer> => {
  const { trunk, crown } = { ...DEFAULT_COLORS, ...colors };

  if (far) {
    const stem = revolve(
      [
        [0, 0.3],
        [3, 0.22],
      ],
      FAR_TRUNK_SIDES,
    );
    const top = revolve(
      [
        [2.4, 0.8],
        [5.6, 2.9],
        [10.2, 0],
      ],
      FAR_SIDES,
    );

    return glb([stem, top], [trunk, crown]);
  }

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

  return glb(parts, [trunk, crown]);
};

/** A cone of the conifers' crown: from `base` metres up, `radius` wide, to its point at `top` */
const cone = (base: number, radius: number, top: number) =>
  revolve([
    [base, radius],
    [top, 0],
  ]);

/**
 * A conifer as a glTF binary, about 11 metres high: a trunk and three cones one over the other in `colors`; `far`: one
 * pyramid on a trunk of three faces for far away (some 17 triangles instead of 63)
 */
export const coniferModel = (colors: Partial<TreeColors> = {}, far = false): Uint8Array<ArrayBuffer> => {
  const { trunk, conifer } = { ...DEFAULT_COLORS, ...colors };

  if (far) {
    const stem = revolve(
      [
        [0, 0.24],
        [2, 0.18],
      ],
      FAR_TRUNK_SIDES,
    );
    const top = revolve(
      [
        [1.4, 2.3],
        [11, 0],
      ],
      FAR_SIDES,
    );

    return glb([stem, top], [trunk, conifer]);
  }
  const tiers = [cone(1.4, 2.4, 5.4), cone(3.6, 1.9, 8), cone(6, 1.3, 11)];
  const crown = {
    positions: tiers.flatMap((t) => t.positions),
    normals: tiers.flatMap((t) => t.normals),
  };
  const stem = revolve([
    [0, 0.24],
    [2, 0.18],
  ]);

  return glb([stem, crown], [trunk, conifer]);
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

/**
 * The share of conifers in a wood from its properties: OpenStreetMap's `leaf_type` (needleleaved, broadleaved,
 * mixed), PLAN IGN's `nature` (« conifères », « feuillus », « mixte »); without them, OpenMapTiles' forests a third
 * conifers and its other woods some, the grass of parks none
 */
export const coniferShare = (properties: Record<string, Value>): number => {
  const leaf = properties.leaf_type;
  const nature = typeof properties.nature === 'string' ? properties.nature : '';

  if (leaf === 'needleleaved' || /conif/i.test(nature)) return 1;
  if (leaf === 'broadleaved' || /feuillu/i.test(nature)) return 0;
  if (leaf === 'mixed' || /mixte/i.test(nature)) return 0.5;
  if (properties.class === 'wood') return properties.subclass === 'forest' ? 0.35 : 0.15;

  return 0;
};

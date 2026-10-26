/**
 * Small flat-shaded meshes made in the page (the trees, the street furniture) and their glTF binaries: solids of
 * revolution, boxes, parts joined.
 */

import { bounds, glbOf } from '../../util/gltf.ts';

/** A point or a vector: x, y, z */
type Vec3 = [number, number, number];

/** A color: linear RGBA, as glTF's `baseColorFactor` */
export type Color = [number, number, number, number];

/** A mesh's triangles: their positions and normals (x, y, z each; one normal per face) */
export interface Mesh {
  positions: number[];
  normals: number[];
}

/** A solid of revolution around the vertical (glTF +Y up), flat-shaded: rings of (height, radius), a point at the
 * top when its radius is 0; the triangles' positions and normals, one normal per face */
export const revolve = (rings: [height: number, radius: number][], sides: number): Mesh => {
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

/** A box from (x0, y0, z0) to (x1, y1, z1) (glTF axes: y up, z the model's front, x its left), its faces outward */
export const box = (x0: number, y0: number, z0: number, x1: number, y1: number, z1: number): Mesh => {
  const positions: number[] = [];
  const normals: number[] = [];
  // Each face: its normal and its four corners, counter-clockwise seen from outside
  const faces: [Vec3, Vec3[]][] = [
    [
      [1, 0, 0],
      [
        [x1, y0, z0],
        [x1, y1, z0],
        [x1, y1, z1],
        [x1, y0, z1],
      ],
    ],
    [
      [-1, 0, 0],
      [
        [x0, y0, z1],
        [x0, y1, z1],
        [x0, y1, z0],
        [x0, y0, z0],
      ],
    ],
    [
      [0, 1, 0],
      [
        [x0, y1, z0],
        [x0, y1, z1],
        [x1, y1, z1],
        [x1, y1, z0],
      ],
    ],
    [
      [0, -1, 0],
      [
        [x0, y0, z0],
        [x1, y0, z0],
        [x1, y0, z1],
        [x0, y0, z1],
      ],
    ],
    [
      [0, 0, 1],
      [
        [x0, y0, z1],
        [x1, y0, z1],
        [x1, y1, z1],
        [x0, y1, z1],
      ],
    ],
    [
      [0, 0, -1],
      [
        [x1, y0, z0],
        [x0, y0, z0],
        [x0, y1, z0],
        [x1, y1, z0],
      ],
    ],
  ];

  faces.forEach(([n, [a, b, c, d]]) => {
    [a, b, c, a, c, d].forEach((p) => {
      positions.push(...(p ?? [0, 0, 0]));
      normals.push(...n);
    });
  });

  return { positions, normals };
};

/** Parts of one color joined into one */
export const join = (...parts: Mesh[]): Mesh => ({
  positions: parts.flatMap((p) => p.positions),
  normals: parts.flatMap((p) => p.normals),
});

/** Parts flat-shaded in their colors as a glTF binary: one mesh of a primitive each, its front +Z
 * (`ModelInstance.heading` turns it), standing on its origin */
export const glb = (parts: Mesh[], colors: Color[]): Uint8Array<ArrayBuffer> => {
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
      // Translucent (a shelter's glass): blended, seen from both sides
      ...(color[3] < 1 && { alphaMode: 'BLEND', doubleSided: true }),
    })),
    accessors,
    bufferViews: views,
    buffers: [{ byteLength: bin.byteLength }],
  };

  return glbOf(gltf, new Uint8Array(bin.buffer));
};

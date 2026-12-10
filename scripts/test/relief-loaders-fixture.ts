/**
 * Writes `tests/fixtures/relief-loaders.json`: what the relief's loaders give, recorded from the TypeScript ones
 * (`packages/typescript/src/relief/`: `terrain.ts`, `dted.ts`, `dted-relief.ts`, `composed.ts`) before their port into
 * isard-layers' `relief` (slice 14.2). It is read by `packages/typescript/test/relief/relief-loaders.test.ts`, then by
 * the Rust tests of isard-layers, which must give the same values.
 *
 * - `encodings`: PNG pixels decoded as Terrarium and Terrain-RGB, with and without a floor;
 * - `dted`: cells (their bytes and what is read of them), files that are not cells (the error), heights between the
 *   posts, the tiles sampled from a cell, the URLs recognised as DTED;
 * - `grids`: analytic tiles standing for the sources' loaders (`a + b * col + c * row + d * z`, NaN in the first
 *   `nanCols` columns, none at the tiles of `missing`);
 * - `coverage`: the pixels of a tile a source's bounds and mask apply to;
 * - `composed`: the relief composed of sources over a tile, with the calls made to their loaders. Consecutive cases
 *   with the same sources are made with one loader, so the second one finds the ancestor tile the first kept.
 *
 *   bun scripts/test/relief-loaders-fixture.ts
 */

import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { type ComposedSource, composedTerrainLoader, coverage } from '../../packages/typescript/src/relief/composed.ts';
import { dtedHeight, parseDted } from '../../packages/typescript/src/relief/dted.ts';
import { dtedMaxZoom, dtedTile, isDted } from '../../packages/typescript/src/relief/dted-relief.ts';
import { decodeHeights, type PngEncoding } from '../../packages/typescript/src/relief/terrain.ts';
import { latitude, longitude, mercatorX, mercatorY } from '../../packages/typescript/src/util/geo.ts';

const SIZE = 256;
const SAMPLES = Array.from({ length: 16 }, (_, i) => i * 17);

type Mode = 'replace' | 'add' | 'subtract';
type Mask = NonNullable<ComposedSource['mask']>;
type Bounds = [number, number, number, number];
type Loader = (z: number, x: number, y: number, signal: AbortSignal) => Promise<Float32Array | null>;

export interface GridSpec {
  a: number;
  b: number;
  c: number;
  d: number;
  nanCols: number;
  missing: string[];
}

export interface SourceSpec {
  grid?: string;
  height?: number;
  maxZoom: number;
  bounds?: Bounds;
  mask?: Mask;
  mode: Mode;
}

export interface TileSummary {
  samples: (number | null)[][];
  nan: number;
  sum: number;
}

/** A tile in a few of its pixels, the count of its NaN and the sum of the others; null for no tile */
export const summarize = (tile: Float32Array | null): TileSummary | null =>
  tile && {
    samples: SAMPLES.map((row) =>
      SAMPLES.map((col) => {
        const h = tile[row * SIZE + col] as number;

        return Number.isNaN(h) ? null : h;
      }),
    ),
    nan: tile.filter(Number.isNaN).length,
    sum: tile.reduce((total, h) => (Number.isNaN(h) ? total : total + h), 0),
  };

/** The loader an analytic grid stands for */
export const gridLoader =
  (spec: GridSpec): Loader =>
  async (z, x, y) => {
    if (spec.missing.includes(`${z}/${x}/${y}`)) return null;

    return Float32Array.from({ length: SIZE * SIZE }, (_, i) => {
      const [row, col] = [Math.floor(i / SIZE), i % SIZE];

      return col < spec.nanCols ? Number.NaN : spec.a + spec.b * col + spec.c * row + spec.d * z;
    });
  };

/** The sources of the composition, their loaders noting each call as `<source index> <z>/<x>/<y>` */
export const composedSources = (
  specs: SourceSpec[],
  grids: Record<string, GridSpec>,
  loaded: string[],
): ComposedSource[] =>
  specs.map(({ grid, height, maxZoom, bounds, mask, mode }, k) => {
    const spec = grid === undefined ? undefined : grids[grid];
    const inner = spec && gridLoader(spec);

    return {
      ...(inner && {
        load: async (z: number, x: number, y: number, signal: AbortSignal) => {
          loaded.push(`${k} ${z}/${x}/${y}`);

          return inner(z, x, y, signal);
        },
      }),
      ...(height !== undefined && { height }),
      maxZoom,
      ...(bounds && { bounds }),
      ...(mask && { mask }),
      mode,
    };
  });

/** The runs of 1 of a coverage: `[start, length]` in the order of the pixels */
export const runs = (cover: boolean | Uint8Array): boolean | [number, number][] => {
  if (typeof cover === 'boolean') return cover;

  const found: [number, number][] = [];

  cover.forEach((v, i) => {
    const last = found[found.length - 1];

    if (v === 0) return;
    if (last && last[0] + last[1] === i) last[1] += 1;
    else found.push([i, 1]);
  });

  return found;
};

export const fromBase64 = (text: string): ArrayBuffer => {
  const bytes = Buffer.from(text, 'base64');

  return bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength) as ArrayBuffer;
};

// ---------------------------------------------------------------------------------------------------------------------
// Encodings

/** Pixels: black, white, sea, Mont Blanc, fractions (blue not 0), the ends of each channel */
const PIXELS: [number, number, number, number][] = [
  [0, 0, 0, 255],
  [255, 255, 255, 255],
  // Sea level in Terrarium, in Terrain-RGB
  [128, 0, 0, 255],
  [1, 134, 160, 255],
  // Mont Blanc (4 808 m) in Terrarium, in Terrain-RGB
  [146, 200, 0, 255],
  [2, 66, 112, 0],
  [146, 200, 128, 255],
  [127, 255, 255, 255],
  [128, 0, 1, 128],
  [0, 0, 255, 255],
  [0, 255, 0, 255],
  [255, 0, 0, 255],
  [1, 0, 0, 255],
  [0, 1, 0, 255],
  [0, 0, 1, 255],
  [120, 17, 93, 200],
  [3, 200, 15, 255],
  [64, 128, 192, 10],
];

const encodings = (['terrarium', 'mapbox'] as PngEncoding[]).flatMap((encoding) =>
  [undefined, 0, 0.5, -100].map((floor) => {
    const rgba = Uint8Array.from(PIXELS.flat());

    return {
      encoding,
      floor: floor ?? null,
      rgba: Array.from(rgba),
      heights: Array.from(decodeHeights(rgba, encoding, floor)),
    };
  }),
);

// ---------------------------------------------------------------------------------------------------------------------
// DTED

const ascii = (s: string, length: number) => Array.from(s.padEnd(length, ' ').slice(0, length), (c) => c.charCodeAt(0));

interface CellSpec {
  name: string;
  west: string;
  south: string;
  /** Tenths of a second */
  lonInterval: number;
  latInterval: number;
  columns: number;
  rows: number;
  /** Metres, null for none */
  height: (c: number, r: number) => number | null;
}

/** The bytes of a cell: UHL, DSI and ACC, then a record per column; posts from south to north */
const cellBytes = (spec: CellSpec, { sentinel = 0xaa, record = Number.POSITIVE_INFINITY } = {}): Uint8Array => {
  const pad = (n: number, length = 4) => String(n).padStart(length, '0');
  const uhl = ascii(
    `UHL1${spec.west}${spec.south}${pad(spec.lonInterval)}${pad(spec.latInterval)}NA  U  ${' '.repeat(12)}${pad(spec.columns)}${pad(spec.rows)}0`,
    80,
  );
  const records = Array.from({ length: spec.columns }, (_, c) => [
    c === record ? 0 : sentinel,
    0,
    0,
    c >> 8,
    c & 255,
    0,
    0,
    0,
    ...Array.from({ length: spec.rows }, (_, r) => {
      const h = spec.height(c, r);
      const magnitude = h !== null && h < 0 ? 0x8000 | -h : h;
      const raw = magnitude ?? 0xffff;

      return [raw >> 8, raw & 255];
    }).flat(),
    0,
    0,
    0,
    0,
  ]).flat();

  return Uint8Array.from([...uhl, ...ascii('DSI', 648), ...ascii('ACC', 2700), ...records]);
};

const CELLS: CellSpec[] = [
  {
    name: 'east-north',
    west: '0060000E',
    south: '0450000N',
    lonInterval: 1800,
    latInterval: 1800,
    columns: 21,
    rows: 21,
    height: (c, r) =>
      (c === 10 && (r === 10 || r === 11)) || (c === 5 && r === 5) || (c === 20 && r === 0)
        ? null
        : Math.round(900 * Math.sin(c / 3) * Math.cos(r / 4) + 50 * (c - r)),
  },
  {
    name: 'west-south',
    west: '0100000W',
    south: '0300000S',
    lonInterval: 3600,
    latInterval: 3600,
    columns: 11,
    rows: 11,
    height: (c, r) => (c === 3 && r === 3 ? null : 3000 - 20 * c * r * (c % 2 === 0 ? 1 : 3) - 400 * r),
  },
  {
    name: 'high-latitude',
    west: '0020000E',
    south: '0700000N',
    lonInterval: 9000,
    latInterval: 4500,
    columns: 5,
    rows: 9,
    height: (c, r) => (c === 2 && r === 4 ? null : 100 * c - 40 * r),
  },
];

const readCell = (spec: CellSpec) => {
  const bytes = cellBytes(spec);
  const read = parseDted(bytes.buffer as ArrayBuffer);

  return {
    spec,
    bytes,
    read,
    entry: {
      name: spec.name,
      bytes: Buffer.from(bytes).toString('base64'),
      read: {
        west: read.west,
        south: read.south,
        lonInterval: read.lonInterval,
        latInterval: read.latInterval,
        columns: read.columns,
        rows: read.rows,
        heights: Array.from(read.heights, (h) => (Number.isNaN(h) ? null : h)),
      },
    },
  };
};

const cells = CELLS.map(readCell);

const cellByName = (name: string) => cells.find(({ spec }) => spec.name === name) as (typeof cells)[number];

const dtedError = (name: string, bytes: Uint8Array) => {
  try {
    parseDted(bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength) as ArrayBuffer);
  } catch (error) {
    return { name, bytes: Buffer.from(bytes).toString('base64'), error: (error as Error).message };
  }

  throw new Error(`${name}: parsed without an error`);
};

const small: CellSpec = { ...(CELLS[2] as CellSpec), name: 'small', columns: 3, rows: 3, height: (c, r) => c + r };
const oneColumn: CellSpec = { ...small, name: 'one-column', columns: 1 };
const valid = cellBytes(small);

const dtedErrors = [
  dtedError('no UHL', Uint8Array.from(ascii('XYZ1 not a DTED file', 4000))),
  dtedError('header without its grid (one column)', cellBytes(oneColumn)),
  dtedError(
    'header without its grid (no number)',
    Uint8Array.from([...valid.subarray(0, 47), ...ascii('abcd', 4), ...valid.subarray(51)]),
  ),
  dtedError('file cut short', valid.subarray(0, valid.length - 3)),
  dtedError('record without its sentinel', cellBytes(small, { record: 2 })),
  dtedError('first record without its sentinel', cellBytes(small, { record: 0 })),
];

/** Points of a cell: the corners, the center, the edges, off the cell, around its voids */
const heightPoints = (name: string) => {
  const { spec, read } = cellByName(name);
  const [west, south] = [read.west, read.south];
  const [east, north] = [west + (read.columns - 1) * read.lonInterval, south + (read.rows - 1) * read.latInterval];
  const [midLon, midLat] = [(west + east) / 2, (south + north) / 2];
  const voids = Array.from({ length: read.columns * read.rows }, (_, i) => i)
    .filter((i) => Number.isNaN(read.heights[i] as number))
    .map((i) => [Math.floor(i / read.rows), i % read.rows] as const);
  const lon = (c: number) => west + c * read.lonInterval;
  const lat = (r: number) => south + r * read.latInterval;
  const near = voids.flatMap(([c, r]) => [
    [lon(c), lat(r)],
    [lon(c) + 0.3 * read.lonInterval, lat(r) + 0.3 * read.latInterval],
    [lon(c) - 0.5 * read.lonInterval, lat(r)],
    [lon(c) + 0.5 * read.lonInterval, lat(r) + 0.5 * read.latInterval],
    [lon(c) - 1.2 * read.lonInterval, lat(r) - 0.9 * read.latInterval],
  ]);
  const spacing = [0.37 * read.lonInterval, 0.61 * read.latInterval];

  return [
    [west, south],
    [east, south],
    [west, north],
    [east, north],
    [midLon, midLat],
    [west, midLat],
    [east, midLat],
    [midLon, south],
    [midLon, north],
    [west + (spacing[0] as number), south + (spacing[1] as number)],
    [east - (spacing[0] as number), north - (spacing[1] as number)],
    [lon(2) + 0.5 * read.lonInterval, lat(1) + 0.25 * read.latInterval],
    [west - 0.01, midLat],
    [east + 0.01, midLat],
    [midLon, south - 0.01],
    [midLon, north + 0.01],
    [west - 1, south - 1],
    [east + 1, north + 1],
    ...near,
  ].map(([plon, plat]) => ({
    cell: spec.name,
    lon: plon as number,
    lat: plat as number,
    height: nanToNull(dtedHeight(read, plon as number, plat as number)),
  }));
};

const nanToNull = (h: number) => (Number.isNaN(h) ? null : h);

/** The tile of level `z` holding a point */
const tileAt = (z: number, lon: number, lat: number): [number, number, number] => [
  z,
  Math.floor(mercatorX(lon) * 2 ** z),
  Math.floor(mercatorY(lat) * 2 ** z),
];

const dtedTiles = (
  [
    ['east-north', 14, 6.5, 45.5],
    ['east-north', 12, 6.51, 45.52],
    ['east-north', 11, 6.5, 45.5],
    ['east-north', 10, 6, 45.5],
    ['east-north', 10, 7, 45.5],
    ['east-north', 10, 6.5, 46],
    ['east-north', 10, 6.5, 45],
    ['east-north', 10, 20, 45],
    ['east-north', 10, 6.5, 40],
    ['east-north', 5, 6.5, 45.5],
    ['east-north', 3, 6.5, 45.5],
    ['east-north', 0, 6.5, 45.5],
    ['west-south', 11, -9.5, -29.5],
    ['west-south', 9, -10, -30],
    ['west-south', 9, -10, -29.6],
    ['west-south', 12, -9.8, -29.9],
    ['west-south', 4, -9.5, -29.5],
    ['west-south', 9, 10, 30],
    ['high-latitude', 10, 2.5, 70.5],
    ['high-latitude', 9, 3, 70.5],
    ['high-latitude', 9, 2, 71],
    ['high-latitude', 7, 2.5, 70.5],
    ['high-latitude', 8, 2.2, 70.1],
    ['high-latitude', 8, 30, 70.5],
  ] as [string, number, number, number][]
).map(([cell, z, lon, lat]) => {
  const [tz, x, y] = tileAt(z, lon, lat);

  return { cell, z: tz, x, y, tile: summarize(dtedTile(cellByName(cell).read, tz, x, y)) };
});

const urls = [
  'https://example.org/dted/n45_e006.dt0',
  'https://example.org/dted/n45_e006.dt1',
  'https://example.org/dted/n45_e006.dt2',
  'https://example.org/dted/N45_E006.DT0',
  'https://example.org/dted/N45_E006.DT1',
  'https://example.org/dted/N45_E006.DT2',
  'https://example.org/dted/N45_E006.Dt1',
  'https://example.org/dted/n45_e006.dt1?token=abc&x=1',
  'https://example.org/dted/n45_e006.dt0#frag',
  'https://example.org/dted/n45_e006.dt2?a=b#frag',
  'n45_e006.dt1',
  'https://example.org/dted/n45_e006.dt3',
  'https://example.org/dted/n45_e006.dt',
  'https://example.org/dted/n45_e006.dt11',
  'https://example.org/dted/n45_e006.dt1x',
  'https://example.org/dted.dt1/file.tif',
  'https://example.org/n45_e006.hgt',
  'https://example.org/terrain/{z}/{x}/{y}.png',
  '',
].map((url) => ({ url, isDted: isDted(url), maxZoom: dtedMaxZoom(url) }));

// ---------------------------------------------------------------------------------------------------------------------
// Coverage

/** The longitude and latitude of a point of tile `z`/`x`/`y`, in (fractional) pixels from its north-west corner */
const atPixel = (z: number, x: number, y: number, px: number, py: number): [number, number] => [
  longitude((x + px / SIZE) / 2 ** z),
  latitude((y + py / SIZE) / 2 ** z),
];

type Tile = [number, number, number];

const rectangle = (tile: Tile, [x0, y0, x1, y1]: Bounds): [number, number][] => {
  const [w, n] = atPixel(...tile, x0, y0);
  const [e, s] = atPixel(...tile, x1, y1);

  return [
    [w, n],
    [e, n],
    [e, s],
    [w, s],
    [w, n],
  ];
};

/** Bounds (west, south, east, north) of a rectangle in a tile's pixels (x0, y0, x1, y1) */
const boundsOf = (tile: Tile, [x0, y0, x1, y1]: Bounds): Bounds => {
  const [w, n] = atPixel(...tile, x0, y0);
  const [e, s] = atPixel(...tile, x1, y1);

  return [w, s, e, n];
};

const polygon = (...rings: [number, number][][]): Mask => ({ type: 'Polygon', coordinates: rings });

const T: Tile = [8, 128, 90];
const T10: Tile = [10, 512, 360];

interface CoverageCase {
  bounds?: Bounds;
  mask?: Mask;
  tile: Tile;
}

const COVERAGES: CoverageCase[] = [
  { tile: [6, 32, 22] },
  { bounds: [100, 0, 110, 10], tile: [6, 32, 22] },
  { bounds: [-180, -85, 180, 85], tile: [6, 32, 22] },
  { bounds: [-180, -85.0511, 180, 85.0511], tile: [0, 0, 0] },
  { bounds: [-180, -85, 180, 85], tile: [0, 0, 0] },
  { bounds: boundsOf(T, [-40, -40, 100.25, 400]), tile: T },
  { bounds: boundsOf(T, [-40, 20.25, 400, 190.75]), tile: T },
  { bounds: boundsOf(T, [30.25, 40.25, 200.75, 220.75]), tile: T },
  { bounds: boundsOf(T, [-10, -10, 266, 266]), tile: T },
  { bounds: boundsOf(T, [256, 0, 300, 256]), tile: T },
  { bounds: boundsOf(T, [255.75, 0, 300, 256]), tile: T },
  { bounds: boundsOf(T, [200.2, 100.2, 200.4, 100.4]), tile: T },
  {
    mask: polygon(rectangle(T10, [20.25, 20.25, 220.75, 220.75]), rectangle(T10, [100.25, 100.25, 150.75, 150.75])),
    tile: T10,
  },
  {
    mask: {
      type: 'MultiPolygon',
      coordinates: [
        [rectangle(T10, [10.25, 10.25, 60.75, 120.75])],
        [rectangle(T10, [100.25, 130.25, 240.75, 250.75]), rectangle(T10, [150.25, 160.25, 200.75, 200.75])],
      ],
    },
    tile: T10,
  },
  {
    mask: polygon([
      ...atPixelRing(T10, [
        [10.25, 10.25],
        [250.5, 40.5],
        [128.5, 250.5],
        [10.25, 10.25],
      ]),
    ]),
    tile: T10,
  },
  {
    mask: polygon(rectangle(T10, [20.25, 20.25, 220.75, 220.75])),
    bounds: boundsOf(T10, [100.25, 0, 300, 100.75]),
    tile: T10,
  },
  { mask: polygon(rectangle(T10, [4.7, 4.7, 5.3, 5.3])), tile: T10 },
  { mask: polygon(rectangle(T10, [255.2, 100.2, 300, 140.7])), tile: T10 },
  { mask: polygon(rectangle(T10, [-30, -30, 0.2, 0.2])), tile: T10 },
  { mask: polygon(rectangle(T10, [256, 10, 300, 50])), tile: T10 },
  { mask: polygon(rectangle(T10, [-50, -50, 300, 300])), tile: T10 },
  // The antimeridian: the world's east edge, a mask on both sides of it
  {
    mask: polygon([
      [170, 10],
      [180, 10],
      [180, 60],
      [170, 60],
      [170, 10],
    ]),
    tile: [3, 7, 3],
  },
  { bounds: [170, 10, 180, 60], tile: [3, 7, 3] },
  { bounds: [170, 10, 190, 60], tile: [3, 7, 3] },
  {
    mask: polygon([
      [-180, 10],
      [-170, 10],
      [-170, 60],
      [-180, 60],
      [-180, 10],
    ]),
    tile: [3, 0, 3],
  },
  { bounds: [-180, -90, -170, 90], tile: [3, 0, 3] },
  // The poles
  { bounds: [-180, 80, 180, 90], tile: [3, 4, 0] },
  { bounds: [-180, 84, 180, 90], tile: [3, 4, 0] },
  { bounds: [-180, -90, 180, -80], tile: [3, 4, 7] },
  { bounds: [-180, -90, 180, 90], tile: [2, 1, 0] },
  {
    mask: polygon([
      [-30, 70],
      [30, 70],
      [30, 89],
      [-30, 89],
      [-30, 70],
    ]),
    tile: [3, 4, 0],
  },
  {
    mask: polygon([
      [-30, 70],
      [30, 70],
      [30, 90],
      [-30, 90],
      [-30, 70],
    ]),
    tile: [3, 4, 0],
  },
];

/** A ring given in the pixels of a tile, in degrees */
function atPixelRing(tile: Tile, ring: [number, number][]): [number, number][][] {
  return [ring.map(([px, py]) => atPixel(...tile, px, py))];
}

const coverageEntries = COVERAGES.map(({ bounds, mask, tile }) => ({
  ...(bounds && { bounds }),
  ...(mask && { mask }),
  z: tile[0],
  x: tile[1],
  y: tile[2],
  cover: runs(coverage({ bounds, mask }, ...tile)),
}));

// ---------------------------------------------------------------------------------------------------------------------
// Composed

const grids: Record<string, GridSpec> = {
  low: { a: 10, b: 0, c: 0, d: 0, nanCols: 0, missing: [] },
  high: { a: 500, b: 0.5, c: 0.25, d: 1, nanCols: 0, missing: [] },
  'high-with-nan': { a: 500, b: 0.5, c: 0.25, d: 1, nanCols: 64, missing: [] },
  'half-nan': { a: 700, b: 0, c: 0, d: 0, nanCols: 128, missing: [] },
  ramp: { a: -10, b: 1, c: 0.5, d: 0, nanCols: 0, missing: [] },
  deep: { a: -3000, b: 0, c: 0, d: 0, nanCols: 0, missing: [] },
  absent: { a: 0, b: 0, c: 0, d: 0, nanCols: 0, missing: ['8/128/90', '8/129/90', '8/132/90'] },
  'ancestor-absent': { a: 50, b: 1, c: 1, d: 0, nanCols: 0, missing: ['5/16/11'] },
  plain: { a: 100, b: 2, c: 3, d: 0.5, nanCols: 0, missing: [] },
  'plain-with-nan': { a: 100, b: 2, c: 3, d: 0.5, nanCols: 130, missing: [] },
  edge: { a: -5, b: 3, c: 1, d: 0, nanCols: 0, missing: [] },
};

const replace = (grid: string, extra: Partial<SourceSpec> = {}): SourceSpec => ({
  grid,
  maxZoom: 15,
  mode: 'replace',
  ...extra,
});

interface ComposedCase {
  name: string;
  below: number;
  sources: SourceSpec[];
  tile: Tile;
}

const BELOW = -1250;
const ring = (tile: Tile, rect: Bounds) => rectangle(tile, rect);

const shared: SourceSpec[] = [replace('plain', { maxZoom: 5 })];

const COMPOSED: ComposedCase[] = [
  {
    name: 'the source above covers everything: the one under is not loaded',
    below: BELOW,
    sources: [replace('low'), replace('high')],
    tile: T,
  },
  {
    name: 'the source above has NaN columns: both loaded, mixed',
    below: BELOW,
    sources: [replace('low'), replace('high-with-nan')],
    tile: T,
  },
  {
    name: 'the source above has half NaN, three sources',
    below: BELOW,
    sources: [replace('low'), replace('high'), replace('half-nan')],
    tile: T,
  },
  {
    name: 'bounds through the tile',
    below: BELOW,
    sources: [replace('low'), replace('high', { bounds: boundsOf(T, [40.25, 60.25, 200.75, 190.75]) })],
    tile: T,
  },
  {
    name: 'a mask with a hole',
    below: BELOW,
    sources: [
      replace('low'),
      replace('high', {
        mask: polygon(ring(T, [20.25, 20.25, 220.75, 220.75]), ring(T, [100.25, 100.25, 150.75, 150.75])),
      }),
    ],
    tile: T,
  },
  {
    name: 'bounds and mask',
    below: BELOW,
    sources: [
      replace('low'),
      replace('high', {
        bounds: boundsOf(T, [50.25, 0, 300, 256]),
        mask: polygon(ring(T, [20.25, 20.25, 220.75, 220.75])),
      }),
    ],
    tile: T,
  },
  {
    name: 'add and subtract a constant',
    below: BELOW,
    sources: [
      replace('high'),
      { height: 30, maxZoom: 15, mode: 'add' },
      { height: 5, maxZoom: 15, bounds: boundsOf(T, [100.25, 0, 300, 100.75]), mode: 'subtract' },
    ],
    tile: T,
  },
  {
    name: 'add and subtract a grid',
    below: BELOW,
    sources: [
      replace('high'),
      { grid: 'low', maxZoom: 15, bounds: boundsOf(T, [0, 0, 128.25, 256]), mode: 'add' },
      { grid: 'ramp', maxZoom: 15, mode: 'subtract' },
    ],
    tile: T,
  },
  {
    name: 'add over a source with NaN columns',
    below: BELOW,
    sources: [replace('half-nan'), { height: 12, maxZoom: 15, mode: 'add' }],
    tile: T,
  },
  {
    name: 'a constant altitude replaces within a mask',
    below: BELOW,
    sources: [
      replace('high'),
      { height: 200, maxZoom: 15, mask: polygon(ring(T, [30.25, 30.25, 160.75, 200.75])), mode: 'replace' },
    ],
    tile: T,
  },
  { name: 'a constant altitude alone', below: BELOW, sources: [{ height: 42, maxZoom: 15, mode: 'replace' }], tile: T },
  { name: 'values under below are ignored (deep)', below: BELOW, sources: [replace('low'), replace('deep')], tile: T },
  {
    name: 'values at or under below are ignored (ramp, below 0)',
    below: 0,
    sources: [replace('high'), replace('ramp')],
    tile: T,
  },
  { name: 'the only source under below: NaN everywhere', below: BELOW, sources: [replace('deep')], tile: T },
  { name: 'a source missing at this tile', below: BELOW, sources: [replace('low'), replace('absent')], tile: T },
  { name: 'no tile anywhere', below: BELOW, sources: [replace('absent'), replace('absent')], tile: T },
  {
    name: 'every source out of its bounds',
    below: BELOW,
    sources: [replace('low', { bounds: [100, 0, 110, 10] })],
    tile: T,
  },
  {
    name: 'a source cut to its level, one level up',
    below: BELOW,
    sources: [replace('low'), replace('plain-with-nan', { maxZoom: 7 })],
    tile: [8, 129, 90],
  },
  {
    name: 'a source cut to its level, three levels up, NaN of the ancestor',
    below: BELOW,
    sources: [replace('low'), replace('plain-with-nan', { maxZoom: 5 })],
    tile: [8, 132, 90],
  },
  {
    name: 'a source cut to its level, two levels up, the NaN edge of the ancestor alone',
    below: BELOW,
    sources: [replace('plain-with-nan', { maxZoom: 6 })],
    tile: [8, 130, 91],
  },
  {
    name: 'a source at its level is loaded as it is',
    below: BELOW,
    sources: [replace('plain-with-nan', { maxZoom: 8 })],
    tile: [8, 132, 90],
  },
  {
    name: 'the ancestor is missing',
    below: BELOW,
    sources: [replace('ancestor-absent', { maxZoom: 5 })],
    tile: [8, 132, 90],
  },
  {
    name: 'the last pixels of an ancestor',
    below: BELOW,
    sources: [replace('edge', { maxZoom: 5 })],
    tile: [8, 135, 95],
  },
  { name: 'first sibling: the ancestor is loaded', below: BELOW, sources: shared, tile: [8, 132, 90] },
  { name: 'second sibling: the ancestor is kept', below: BELOW, sources: shared, tile: [8, 133, 90] },
];

const composedEntries = (() => {
  let previous: { key: string; load: ReturnType<typeof composedTerrainLoader>; loaded: string[] } | undefined;
  const signal = new AbortController().signal;

  return COMPOSED.reduce<Promise<unknown[]>>(async (done, { name, below, sources, tile }) => {
    const entries = await done;
    const key = JSON.stringify([below, sources]);
    const reused = previous?.key === key ? previous : undefined;
    const loaded: string[] = reused?.loaded ?? [];
    const load = reused?.load ?? composedTerrainLoader(composedSources(sources, grids, loaded), below);

    previous = { key, load, loaded };
    loaded.length = 0;

    const out = await load(...tile, signal);

    return [
      ...entries,
      { name, below, sources, z: tile[0], x: tile[1], y: tile[2], loaded: [...loaded], tile: summarize(out) },
    ];
  }, Promise.resolve([]));
})();

// ---------------------------------------------------------------------------------------------------------------------

/** JSON, indented, the arrays of numbers on a line */
const format = (value: unknown): string =>
  `${JSON.stringify(value, null, 2).replace(/\[\n\s+([^[\]{}"]*?)\n\s*\]/g, (_, inner: string) => `[${inner.replace(/\s*\n\s*/g, ' ')}]`)}\n`;

if (import.meta.main) {
  const head = Bun.spawnSync(['git', 'rev-parse', '--short', 'HEAD'], { cwd: join(import.meta.dir, '../..') });
  const commit = head.stdout.toString().trim();
  const fixture = {
    about: `The relief's loaders as the TypeScript ones give them (decodeHeights, parseDted, dtedHeight, dtedTile, isDted, dtedMaxZoom, coverage, composedTerrainLoader), recorded on the TypeScript at ${commit} by scripts/test/relief-loaders-fixture.ts, read by packages/typescript/test/relief/relief-loaders.test.ts and then by the Rust tests of isard-layers`,
    tolerance: 0.001,
    samples: SAMPLES,
    encodings,
    dted: {
      cells: cells.map(({ entry }) => entry),
      errors: dtedErrors,
      heights: CELLS.flatMap(({ name }) => heightPoints(name)),
      tiles: dtedTiles,
      urls,
    },
    grids,
    coverage: coverageEntries,
    composed: await composedEntries,
  };

  writeFileSync(join(import.meta.dir, '../../tests/fixtures/relief-loaders.json'), format(fixture));
}

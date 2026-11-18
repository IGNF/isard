/**
 * GeoArrow tables into the feature layers' columns (#502): an Arrow table as apache-arrow's `Table` holds it, read
 * through its buffers (isard does not depend on apache-arrow: the application brings it, or DuckDB-Wasm, parquet-wasm,
 * GeoArrow's own libraries). The geometry column is found by its GeoArrow extension (`geoarrow.point`, `.linestring`,
 * `.polygon`, `.multipoint`, `.multilinestring`, `.multipolygon`, coordinates interleaved or separated, or `.wkb`), else
 * by a GeoParquet file's `geo` metadata; its coordinates are read once into Mercator (from its CRS when it names a
 * projected one), its offsets kept as they are where they can be. The other columns are the features' attributes:
 * numbers, strings and dictionaries kept in their buffers, the other types read value by value.
 */

import { mercatorX, mercatorY } from '../util/geo.ts';
import { isRecord } from '../util/guards.ts';
import {
  type AttributeColumn,
  FeatureColumns,
  type GeometryColumns,
  type GeometryKind,
  geoJsonGeometry,
} from './columns.ts';
import { type Crs, getCrs, isGeographic, reproject } from './crs.ts';
import type { Properties } from './geojson.ts';
import { parseWkb } from './wkb.ts';

/**
 * An Arrow table with a GeoArrow geometry column, as apache-arrow's `Table` is (version 9 and later): the parts isard
 * reads. A GeoParquet file read into Arrow (parquet-wasm, DuckDB-Wasm) is one: its `geo` metadata names its geometry
 * column
 */
export interface GeoArrowTable {
  readonly numRows: number;
  readonly schema: {
    readonly fields: readonly { readonly name: string; readonly metadata: ReadonlyMap<string, string> }[];
    readonly metadata: ReadonlyMap<string, string>;
  };
  getChild(name: string): { readonly data: readonly unknown[]; get(index: number): unknown } | null;
}

/** Whether data is an Arrow table (not GeoJSON) */
export const isGeoArrowTable = (data: unknown): data is GeoArrowTable =>
  isRecord(data) &&
  typeof data.numRows === 'number' &&
  typeof data.getChild === 'function' &&
  isRecord(data.schema) &&
  Array.isArray(data.schema.fields);

// ── Arrow's chunks ──

/** Arrow's type ids, apache-arrow's `Type` */
const TYPE = {
  int: 2,
  float: 3,
  binary: 4,
  utf8: 5,
  list: 12,
  struct: 13,
  fixedSizeList: 16,
  largeBinary: 19,
  dictionary: -1,
} as const;

/** A chunk's type: its id, a float's precision, a fixed size list's size, a nested type's fields */
interface ChunkType {
  readonly typeId: number;
  readonly precision?: number;
  readonly listSize?: number;
  readonly children?: readonly { readonly name: string }[] | null;
}

/** A chunk of a column, apache-arrow's `Data`: its values, offsets and children already sliced to its rows (but a
 * validity bitmap, read from `offset`) */
interface Chunk {
  readonly type: ChunkType;
  readonly length: number;
  readonly offset: number;
  readonly nullCount: number;
  readonly nullBitmap?: Uint8Array | null;
  readonly values?: unknown;
  readonly valueOffsets?: unknown;
  readonly children: readonly Chunk[];
  readonly dictionary?: { toArray(): ArrayLike<unknown> } | null;
}

const isChunk = (value: unknown): value is Chunk =>
  isRecord(value) &&
  isRecord(value.type) &&
  typeof value.type.typeId === 'number' &&
  typeof value.length === 'number' &&
  typeof value.offset === 'number' &&
  Array.isArray(value.children) &&
  value.children.every(isChunk);

const chunksOf = (column: { readonly data: readonly unknown[] }): Chunk[] => {
  const chunks = column.data.filter(isChunk);

  if (chunks.length !== column.data.length)
    throw new Error("isard: an Arrow column not read (not apache-arrow's Data)");

  return chunks;
};

const isFloat64 = (v: unknown): v is Float64Array => v instanceof Float64Array;
const isInt32 = (v: unknown): v is Int32Array => v instanceof Int32Array;

/** A chunk's list offsets, from row 0 to its length */
const listOffsets = (chunk: Chunk): Int32Array => {
  if (!isInt32(chunk.valueOffsets)) throw new Error('isard: a GeoArrow list without 32-bit offsets (a large list)');

  return chunk.valueOffsets;
};

/** Each row's validity, 0 for a null, from a chunk's bitmap; undefined without nulls */
const validity = (chunk: Chunk): Uint8Array | undefined => {
  const bitmap = chunk.nullBitmap;

  if (chunk.nullCount <= 0 || !bitmap) return undefined;

  return Uint8Array.from({ length: chunk.length }, (_, i) => {
    const bit = chunk.offset + i;

    return ((bitmap[bit >> 3] ?? 0) >> (bit & 7)) & 1;
  });
};

// ── The geometry ──

/** A geometry column's encoding and CRS */
interface Encoding {
  readonly name: 'point' | 'linestring' | 'polygon' | 'multipoint' | 'multilinestring' | 'multipolygon' | 'wkb';
  readonly crs: string | undefined;
}

const ENCODINGS: readonly Encoding['name'][] = [
  'point',
  'linestring',
  'polygon',
  'multipoint',
  'multilinestring',
  'multipolygon',
  'wkb',
];
const isEncoding = (name: string): name is Encoding['name'] => ENCODINGS.some((e) => e === name);

/** A CRS as GeoArrow and GeoParquet give it, as a name `getCrs` knows: a string (`EPSG:2154`, `OGC:CRS84`), or a
 * PROJJSON object by its `id`; undefined for none (longitudes and latitudes) */
const crsName = (crs: unknown): string | undefined => {
  if (typeof crs === 'string') return crs.trim().startsWith('{') ? crsName(JSON.parse(crs)) : crs;
  if (!isRecord(crs) || !isRecord(crs.id)) return undefined;

  const { authority, code } = crs.id;

  return typeof authority === 'string' && (typeof code === 'number' || typeof code === 'string')
    ? `${authority}:${code}`
    : undefined;
};

const parsed = (json: string | undefined): unknown => {
  if (json === undefined || json === '') return undefined;
  try {
    return JSON.parse(json);
  } catch {
    return undefined;
  }
};

/** The table's geometry column: the first with a GeoArrow extension, else the primary column of its GeoParquet
 * metadata */
const geometryField = (table: GeoArrowTable): { name: string; encoding: Encoding } => {
  for (const field of table.schema.fields) {
    const extension = field.metadata.get('ARROW:extension:name') ?? '';

    if (!extension.startsWith('geoarrow.')) continue;

    const name = extension.slice('geoarrow.'.length);

    if (!isEncoding(name)) throw new Error(`isard: a GeoArrow column of ${extension}, not read`);

    const meta = parsed(field.metadata.get('ARROW:extension:metadata'));

    return { name: field.name, encoding: { name, crs: isRecord(meta) ? crsName(meta.crs) : undefined } };
  }

  const geo = parsed(table.schema.metadata.get('geo'));
  const primary = isRecord(geo) && typeof geo.primary_column === 'string' ? geo.primary_column : undefined;
  const column = primary !== undefined && isRecord(geo) && isRecord(geo.columns) ? geo.columns[primary] : undefined;
  const name = isRecord(column) && typeof column.encoding === 'string' ? column.encoding.toLowerCase() : '';

  if (primary === undefined || !isEncoding(name)) throw new Error('isard: no GeoArrow geometry column in the table');

  return { name: primary, encoding: { name, crs: isRecord(column) ? crsName(column.crs) : undefined } };
};

/** Nested lists an encoding has above its coordinates */
const DEPTH: Record<Exclude<Encoding['name'], 'wkb'>, number> = {
  point: 0,
  linestring: 1,
  multipoint: 1,
  polygon: 2,
  multilinestring: 2,
  multipolygon: 3,
};

/** A geometry column's chunks gathered: the offsets of each level from 0, the coordinates' x, y (and z) */
interface Gathered {
  readonly offsets: Uint32Array[];
  readonly positions: Float64Array;
  readonly heights: Float64Array | undefined;
}

/** The coordinates of a chunk of coordinates (interleaved or separated), from `first` to `end`, into `positions` and
 * `heights` from `at`: x and y as they are, projected afterwards */
const readCoordinates = (
  chunk: Chunk,
  first: number,
  end: number,
  into: { positions: Float64Array; heights: Float64Array | undefined },
  at: number,
): void => {
  const { positions, heights } = into;

  if (chunk.type.typeId === TYPE.fixedSizeList) {
    const values = chunk.children[0]?.values;
    const size = chunk.type.listSize ?? 2;

    if (!isFloat64(values)) throw new Error('isard: GeoArrow coordinates not in 64-bit floats');
    if (size === 2 && !heights) {
      positions.set(values.subarray(2 * first, 2 * end), 2 * at);

      return;
    }
    for (let i = first, o = at; i < end; i++, o++) {
      positions[2 * o] = values[size * i] ?? 0;
      positions[2 * o + 1] = values[size * i + 1] ?? 0;
      if (heights) heights[o] = values[size * i + 2] ?? 0;
    }

    return;
  }

  const [x, y, z] = chunk.children.map((child) => child.values);

  if (!isFloat64(x) || !isFloat64(y)) throw new Error('isard: GeoArrow coordinates not in 64-bit floats');
  for (let i = first, o = at; i < end; i++, o++) {
    positions[2 * o] = x[i] ?? 0;
    positions[2 * o + 1] = y[i] ?? 0;
  }
  if (heights && isFloat64(z)) heights.set(z.subarray(first, end), at);
};

/** Whether coordinates have a z: three or four numbers interleaved (`xyz`, `xyzm`, not `xym`), or a `z` field */
const hasZ = (type: ChunkType): boolean => {
  const names = (type.children ?? []).map((child) => child.name);

  if (type.typeId !== TYPE.fixedSizeList) return names.includes('z');

  return type.listSize === 4 || (type.listSize === 3 && names[0] !== 'xym');
};

/** A native encoding's chunks gathered into one geometry: each level's offsets from 0, the coordinates once */
const gather = (chunks: readonly Chunk[], depth: number): Gathered => {
  /** Each chunk's lists down to its coordinates: per level, the offsets of its rows, and the coordinates it uses */
  const walked = chunks.map((chunk) => {
    const levels: Int32Array[] = [];
    let node = chunk;
    let [first, end] = [0, chunk.length];

    for (let level = 0; level < depth; level++) {
      const offsets = listOffsets(node);
      const child = node.children[0];

      if (!child) throw new Error('isard: a GeoArrow list without its values');
      levels.push(offsets.subarray(first, end + 1));
      [first, end] = [offsets[first] ?? 0, offsets[end] ?? 0];
      node = child;
    }

    return { levels, coordinates: node, first, end };
  });
  const total = walked.reduce((sum, w) => sum + w.end - w.first, 0);
  const lifted = walked[0] !== undefined && hasZ(walked[0].coordinates.type);
  const into = { positions: new Float64Array(2 * total), heights: lifted ? new Float64Array(total) : undefined };
  /** The rows of each level so far, where the next chunk's start */
  const bases = new Array<number>(depth + 1).fill(0);
  const offsets = Array.from({ length: depth }, (_, level) => {
    const rows = walked.reduce((sum, w) => sum + (w.levels[level]?.length ?? 1) - 1, 0);

    return new Uint32Array(rows + 1);
  });

  walked.forEach(({ levels, coordinates, first, end }) => {
    levels.forEach((level, k) => {
      const out = offsets[k];
      const start = level[0] ?? 0;
      const base = bases[k + 1] ?? 0;
      const row = bases[k] ?? 0;

      if (!out) return;
      for (let i = 0; i < level.length; i++) out[row + i] = (level[i] ?? 0) - start + base;
    });
    readCoordinates(coordinates, first, end, into, bases[depth] ?? 0);
    levels.forEach((level, k) => {
      bases[k] = (bases[k] ?? 0) + level.length - 1;
    });
    bases[depth] = (bases[depth] ?? 0) + end - first;
  });

  return { offsets, ...into };
};

/** Longitudes and latitudes (or a CRS's x, y) into Mercator, in place */
const toMercator = (positions: Float64Array, crs: Crs | undefined): void => {
  for (let i = 0; i < positions.length; i += 2) {
    let x = positions[i] ?? 0;
    let y = positions[i + 1] ?? 0;

    if (crs) [x = Number.NaN, y = Number.NaN] = crs.inverse([x, y]);
    positions[i] = mercatorX(x);
    positions[i + 1] = mercatorY(y);
  }
};

/** 0, 1, … n: one entry each */
const identity = (n: number): Uint32Array => Uint32Array.from({ length: n + 1 }, (_, i) => i);

/** Offsets composed: for each entry of `outer`, its first entry two levels down */
const compose = (outer: Uint32Array, inner: Uint32Array): Uint32Array => outer.map((o) => inner[o] ?? 0);

/** A native encoding's levels as a layer of a kind takes them (points, lines, polygons), or undefined if it cannot */
const asKind = (name: Exclude<Encoding['name'], 'wkb'>, levels: Uint32Array[], rows: number, kind: GeometryKind) => {
  const [a = new Uint32Array(1), b = new Uint32Array(1), c = new Uint32Array(1)] = levels;

  if (kind === 'points') {
    if (name === 'point') return [identity(rows)];
    if (name === 'multipoint') return [a];
  } else if (kind === 'lines') {
    if (name === 'linestring') return [identity(rows), a];
    // A polygon's rings as lines: a feature's rings, from its polygons' for a multipolygon
    if (name === 'multilinestring' || name === 'polygon') return [a, b];
    if (name === 'multipolygon') return [compose(a, b), c];
  } else {
    if (name === 'polygon') return [identity(rows), a, b];
    if (name === 'multipolygon') return [a, b, c];
  }

  return undefined;
};

const KIND_NAMES: Record<GeometryKind, string> = { points: 'circles', lines: 'lines', polygons: 'fills' };

/** A GeoArrow column of WKB, its geometries read one by one as GeoJSON's */
const wkbGeometry = (
  chunks: readonly Chunk[],
  rows: number,
  kind: GeometryKind,
  crs: string | undefined,
): GeometryColumns => {
  const at = chunks.flatMap((chunk) => {
    const offsets = chunk.valueOffsets;
    const bytes = chunk.values;
    const valid = validity(chunk);

    if (chunk.type.typeId === TYPE.largeBinary) throw new Error('isard: GeoArrow WKB in a large binary column');
    if (!isInt32(offsets) || !(bytes instanceof Uint8Array)) throw new Error('isard: a GeoArrow WKB column not read');

    return Array.from({ length: chunk.length }, (_, i) =>
      valid?.[i] === 0 || offsets[i] === offsets[i + 1] ? null : parseWkb(bytes.subarray(offsets[i], offsets[i + 1])),
    );
  });

  // In another CRS than longitudes and latitudes: reprojected as GeoJSON
  const geometries =
    crs === undefined
      ? at
      : reproject(
          at.map((geometry) => ({ type: 'Feature' as const, geometry, properties: {} })),
          crs,
        ).features.map((f) => f.geometry);

  return geoJsonGeometry((i) => geometries[i] ?? null, rows, kind);
};

/** The table's geometry in one kind, in Mercator */
const tableGeometry = (table: GeoArrowTable, kind: GeometryKind): { name: string; geometry: GeometryColumns } => {
  const { name, encoding } = geometryField(table);
  const column = table.getChild(name);

  if (!column) throw new Error(`isard: no column ${name} in the table`);

  const chunks = chunksOf(column);
  const crs = encoding.crs === undefined || isGeographic(encoding.crs) ? undefined : getCrs(encoding.crs);

  if (encoding.name === 'wkb') return { name, geometry: wkbGeometry(chunks, table.numRows, kind, encoding.crs) };

  const depth = DEPTH[encoding.name];
  const { offsets, positions, heights } = gather(chunks, depth);
  const levels = asKind(encoding.name, offsets, table.numRows, kind);

  if (!levels) throw new Error(`isard: a geoarrow.${encoding.name} column is not drawn as ${KIND_NAMES[kind]}`);
  toMercator(positions, crs);

  return { name, geometry: { kind, positions, heights, offsets: levels } };
};

// ── The attributes ──

type Numbers = Extract<AttributeColumn, { type: 'numbers' }>['values'];
type Indices = Extract<AttributeColumn, { type: 'dictionary' }>['indices'];

const isNumbers = (v: unknown): v is Numbers =>
  v instanceof Float64Array ||
  v instanceof Float32Array ||
  v instanceof Int32Array ||
  v instanceof Int16Array ||
  v instanceof Int8Array ||
  v instanceof Uint32Array ||
  v instanceof Uint16Array ||
  v instanceof Uint8Array;
const isBigInts = (v: unknown): v is BigInt64Array | BigUint64Array =>
  v instanceof BigInt64Array || v instanceof BigUint64Array;

/** 64-bit integers' chunks as floats, end to end */
const bigIntsAsFloats = (parts: readonly (BigInt64Array | BigUint64Array)[]): Float64Array => {
  const out = new Float64Array(parts.reduce((sum, p) => sum + p.length, 0));
  let at = 0;

  for (const part of parts) for (const v of part) out[at++] = Number(v);

  return out;
};
const isIndices = (v: unknown): v is Indices =>
  isNumbers(v) && !(v instanceof Float64Array || v instanceof Float32Array);

/** Typed arrays of one type end to end (a column's chunks) */
const concat = <T extends Numbers>(parts: readonly T[]): T => {
  const [only] = parts;

  if (parts.length === 1 && only) return only;

  const out = new (Object.getPrototypeOf(parts[0] ?? new Float64Array(0)).constructor as new (n: number) => T)(
    parts.reduce((sum, p) => sum + p.length, 0),
  );

  parts.reduce((at, p) => {
    out.set(p, at);

    return at + p.length;
  }, 0);

  return out;
};

/** The rows' validity of a column's chunks, undefined without nulls */
const validities = (chunks: readonly Chunk[]): Uint8Array | undefined => {
  if (chunks.every((c) => c.nullCount <= 0)) return undefined;

  return concat(chunks.map((c) => validity(c) ?? new Uint8Array(c.length).fill(1)));
};

/** A column's chunks as one attribute column: kept in its buffers when it holds numbers (64-bit integers as floats),
 * strings or a dictionary, else read value by value */
const attributeColumn = (
  column: { readonly data: readonly unknown[]; get(index: number): unknown },
  rows: number,
): AttributeColumn => {
  const chunks = column.data.filter(isChunk);
  const typeId = chunks[0]?.type.typeId;
  const same = chunks.length === column.data.length && chunks.every((c) => c.type.typeId === typeId);
  const valid = same ? validities(chunks) : undefined;
  const values = chunks.map((c) => c.values);

  // Half floats (in 16-bit integers) read value by value
  const numbers = typeId === TYPE.int || (typeId === TYPE.float && chunks.every((c) => c.type.precision !== 0));

  if (same && numbers) {
    if (values.every(isNumbers)) return { type: 'numbers', values: concat(values), valid };
    if (values.every(isBigInts)) return { type: 'numbers', values: bigIntsAsFloats(values), valid };
  }
  if (same && typeId === TYPE.utf8 && chunks.every((c) => isInt32(c.valueOffsets) && c.values instanceof Uint8Array)) {
    return { type: 'strings', ...strings(chunks), valid };
  }

  const dictionary = chunks[0]?.dictionary;

  if (
    same &&
    typeId === TYPE.dictionary &&
    dictionary &&
    chunks.every((c) => c.dictionary === dictionary) &&
    values.every(isIndices)
  ) {
    return { type: 'dictionary', indices: concat(values), dictionary: Array.from(dictionary.toArray()), valid };
  }

  return { type: 'values', values: Array.from({ length: rows }, (_, i) => column.get(i)) };
};

/** UTF-8 chunks end to end: their offsets from 0, their bytes */
const strings = (chunks: readonly Chunk[]): { offsets: Int32Array; bytes: Uint8Array } => {
  const parts = chunks.map((c) => ({
    offsets: isInt32(c.valueOffsets) ? c.valueOffsets : new Int32Array(1),
    bytes: c.values instanceof Uint8Array ? c.values : new Uint8Array(0),
  }));
  const [only] = parts;

  if (parts.length === 1 && only && only.offsets[0] === 0) return only;

  const offsets = new Int32Array(parts.reduce((sum, p) => sum + p.offsets.length - 1, 0) + 1);
  const bytes = new Uint8Array(parts.reduce((sum, p) => sum + (p.offsets.at(-1) ?? 0) - (p.offsets[0] ?? 0), 0));

  let [row, at] = [0, 0];

  for (const p of parts) {
    const start = p.offsets[0] ?? 0;
    const end = p.offsets.at(-1) ?? start;

    bytes.set(p.bytes.subarray(start, end), at);
    for (let i = 1; i < p.offsets.length; i++) offsets[row + i] = (p.offsets[i] ?? 0) - start + at;
    row += p.offsets.length - 1;
    at += end - start;
  }

  return { offsets, bytes };
};

/** A GeoArrow table in columns: its geometry in one kind (`circles` take points and multipoints, `lines` lines,
 * multilines and the rings of polygons, `fills` polygons and multipolygons), its other columns as attributes */
export const geoArrowColumns = <P = Properties>(table: GeoArrowTable, kind: GeometryKind): FeatureColumns<P> => {
  const { name, geometry } = tableGeometry(table, kind);
  const columns = new Map(
    table.schema.fields
      .filter((field) => field.name !== name)
      .flatMap((field): [string, AttributeColumn][] => {
        const column = table.getChild(field.name);

        return column ? [[field.name, attributeColumn(column, table.numRows)]] : [];
      }),
  );

  return new FeatureColumns<P>(geometry, columns);
};

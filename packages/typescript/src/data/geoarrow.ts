/**
 * GeoArrow tables into the feature layers' columns (#502): an Arrow table as apache-arrow's `Table` holds it, read
 * through its buffers (isard does not depend on apache-arrow: the application brings it, or DuckDB-Wasm, parquet-wasm,
 * GeoArrow's own libraries). Its geometry column is read by the features module (`bindings/features` on
 * `isard_data::features::formats::geoarrow`): found by its GeoArrow extension (`geoarrow.point`, `.linestring`,
 * `.polygon`, `.multipoint`, `.multilinestring`, `.multipolygon`, coordinates interleaved or separated, or `.wkb`), else
 * by a GeoParquet file's `geo` metadata, its chunks' buffers listed here and gathered there in the layer's kind; its
 * coordinates then converted once into Mercator (from its CRS when it names a projected one). The other columns are
 * the features' attributes: numbers, strings and dictionaries kept in their buffers, the other types read value by
 * value.
 */

import { getCrs, isGeographic } from '../geodesy/geodesy.api.ts';
import { bytesOfBase64 } from '../util/base64.ts';
import type { Properties } from '../util/geojson.ts';
import { isRecord } from '../util/guards.ts';
import { type GeoArrowColumn, geoArrowColumn, initSync } from '../wasm/isard_features.js';
import embedded from '../wasm/isard_features_wasm.js';
import {
  type AttributeColumn,
  FeatureColumns,
  type GeometryColumns,
  type GeometryKind,
  toMercator,
} from './columns.ts';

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

/** Whether the features module is instantiated */
const module = { ready: false };

/** The features module ready: compiled from the package's bytes with the first table, on the page */
const featuresModule = (): void => {
  if (module.ready) return;
  if (embedded === undefined) throw new Error("isard: the features module is the page's, not a worker's");
  initSync({ module: new WebAssembly.Module(bytesOfBase64(embedded)) });
  module.ready = true;
};

const KIND_NUMBERS: Record<GeometryKind, number> = { points: 0, lines: 1, polygons: 2 };

/** A native chunk's lists down to its coordinates: each list's offsets, from the chunk's own (sliced to its rows) to
 * the one above the coordinates, and the coordinates' node */
const lists = (chunk: Chunk, depth: number): { offsets: (Int32Array | undefined)[]; coordinates: Chunk } => {
  const offsets: (Int32Array | undefined)[] = [undefined, undefined, undefined];
  let node = chunk;

  for (let level = 0; level < depth; level++) {
    const child = node.children[0];

    if (!child) throw new Error('isard: a GeoArrow list without its values');
    offsets[level] = listOffsets(node);
    node = child;
  }

  return { offsets, coordinates: node };
};

/** Whether coordinates have a z: three or four numbers interleaved (`xyz`, `xyzm`, not `xym`), or a `z` field */
const hasZ = (type: ChunkType): boolean => {
  const names = (type.children ?? []).map((child) => child.name);

  if (type.typeId !== TYPE.fixedSizeList) return names.includes('z');

  return type.listSize === 4 || (type.listSize === 3 && names[0] !== 'xym');
};

/** A native chunk's buffers handed to the module: its lists' offsets and its coordinates, interleaved or separated */
const addNative = (column: GeoArrowColumn, chunk: Chunk): void => {
  const { offsets, coordinates } = lists(chunk, column.depth());
  const [outer, middle, inner] = offsets;

  if (coordinates.type.typeId === TYPE.fixedSizeList) {
    const values = coordinates.children[0]?.values;

    if (!isFloat64(values)) throw new Error('isard: GeoArrow coordinates not in 64-bit floats');
    column.interleavedChunk(
      chunk.length,
      outer,
      middle,
      inner,
      values,
      coordinates.type.listSize ?? 2,
      hasZ(coordinates.type),
    );

    return;
  }

  const [x, y, z] = coordinates.children.map((child) => child.values);

  if (!isFloat64(x) || !isFloat64(y)) throw new Error('isard: GeoArrow coordinates not in 64-bit floats');
  column.separatedChunk(chunk.length, outer, middle, inner, x, y, isFloat64(z) ? z : undefined);
};

/** A WKB chunk's buffers handed to the module: each row's bytes, its validity */
const addWkb = (column: GeoArrowColumn, chunk: Chunk): void => {
  if (chunk.type.typeId === TYPE.largeBinary) throw new Error('isard: GeoArrow WKB in a large binary column');
  if (!isInt32(chunk.valueOffsets) || !(chunk.values instanceof Uint8Array)) {
    throw new Error('isard: a GeoArrow WKB column not read');
  }
  column.wkbChunk(chunk.valueOffsets, chunk.values, validity(chunk));
};

/** The table's geometry column (`isard_data::features::formats::geoarrow`): found by its GeoArrow extension, else by
 * a GeoParquet file's `geo` metadata, its chunks' buffers listed for the module, which reads them in one kind */
const columnGeometry = (table: GeoArrowTable, column: GeoArrowColumn, kind: GeometryKind) => {
  const name = column.name();
  const child = table.getChild(name);

  if (!child) throw new Error(`isard: no column ${name} in the table`);
  for (const chunk of chunksOf(child)) {
    if (column.isWkb()) addWkb(column, chunk);
    else addNative(column, chunk);
  }

  const read = column.read(KIND_NUMBERS[kind]);

  try {
    return {
      name,
      crs: column.crs(),
      positions: read.positions(),
      heights: read.heights(),
      offsets: Array.from({ length: read.levels() }, (_, level) => read.offsets(level)),
    };
  } finally {
    read.free();
  }
};

/** The table's geometry in one kind, in Mercator (from its CRS when it names a projected one) */
const tableGeometry = (table: GeoArrowTable, kind: GeometryKind): { name: string; geometry: GeometryColumns } => {
  featuresModule();

  const { fields, metadata } = table.schema;
  const column = geoArrowColumn(
    fields.map((field) => field.name),
    fields.map((field) => field.metadata.get('ARROW:extension:name') ?? ''),
    fields.map((field) => field.metadata.get('ARROW:extension:metadata') ?? ''),
    metadata.get('geo'),
  );

  try {
    const { name, crs, positions, heights, offsets } = columnGeometry(table, column, kind);

    toMercator(positions, crs === undefined || isGeographic(crs) ? undefined : getCrs(crs));

    return { name, geometry: { kind, positions, heights, offsets } };
  } finally {
    column.free();
  }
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

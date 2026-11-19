/** GeoArrow tables made with apache-arrow for the tests: each native encoding from GeoJSON-like coordinates, its
 * coordinates interleaved or separated, with attributes; WKB columns */
import {
  Binary,
  type Data,
  Field,
  FixedSizeList,
  Float64,
  List,
  makeData,
  RecordBatch,
  Schema,
  Struct,
  Table,
  type Vector,
} from 'apache-arrow';
import type { Position } from '../../src/util/geojson.ts';

export type NativeEncoding = 'point' | 'linestring' | 'polygon' | 'multipoint' | 'multilinestring' | 'multipolygon';

const DEPTH: Record<NativeEncoding, number> = {
  point: 0,
  linestring: 1,
  multipoint: 1,
  polygon: 2,
  multilinestring: 2,
  multipolygon: 3,
};

/** Coordinates as Arrow keeps them: interleaved (`FixedSizeList`) or separated (`Struct` of x, y, z) */
const coordinates = (positions: Position[], dims: 2 | 3, separated: boolean): Data => {
  const axis = (k: number) => Float64Array.from(positions, (p) => p[k] ?? 0);

  if (separated) {
    const names = dims === 3 ? ['x', 'y', 'z'] : ['x', 'y'];

    return makeData({
      type: new Struct(names.map((name) => new Field(name, new Float64(), false))),
      length: positions.length,
      nullCount: 0,
      children: names.map((_, k) => makeData({ type: new Float64(), length: positions.length, data: axis(k) })),
    });
  }

  const values = Float64Array.from(positions.flatMap((p) => Array.from({ length: dims }, (_, k) => p[k] ?? 0)));

  return makeData({
    type: new FixedSizeList(dims, new Field(dims === 3 ? 'xyz' : 'xy', new Float64(), false)),
    length: positions.length,
    nullCount: 0,
    child: makeData({ type: new Float64(), length: values.length, data: values }),
  });
};

/** Rows nested `depth` lists deep, as lists of lists down to their coordinates */
const nested = (rows: unknown[], depth: number, dims: 2 | 3, separated: boolean): Data => {
  if (depth === 0) return coordinates(rows as Position[], dims, separated);

  const lists = rows as unknown[][];
  const offsets = new Int32Array(lists.length + 1);

  lists.forEach((l, i) => {
    offsets[i + 1] = (offsets[i] ?? 0) + l.length;
  });
  const child = nested(lists.flat(), depth - 1, dims, separated);

  return makeData({
    type: new List(new Field('item', child.type, false)),
    length: lists.length,
    nullCount: 0,
    valueOffsets: offsets,
    child,
  });
};

/** A table of a geometry column and attributes, the geometry's field with its extension (and its metadata) */
export const tableOf = (
  geometry: Data,
  extension: string,
  attributes: Record<string, Vector> = {},
  metadata?: Record<string, unknown>,
  schemaMetadata?: Map<string, string>,
): Table => {
  const meta = new Map([['ARROW:extension:name', extension]]);

  if (metadata) meta.set('ARROW:extension:metadata', JSON.stringify(metadata));

  const fields = [
    new Field('geometry', geometry.type, true, extension ? meta : new Map()),
    ...Object.entries(attributes).map(([name, v]) => new Field(name, v.type, true)),
  ];
  const children = [geometry, ...Object.values(attributes).map((v) => v.data[0] as Data)];

  return new Table(
    new RecordBatch(
      new Schema(fields, schemaMetadata),
      makeData({ type: new Struct(fields), length: geometry.length, nullCount: 0, children }),
    ),
  );
};

/** A GeoArrow table of a native encoding: one row per entry of `rows`, its coordinates nested as the encoding has
 * them (a Position for a point, Position[] for a line, Position[][] for a polygon…) */
export const geoArrowTable = (
  encoding: NativeEncoding,
  rows: unknown[],
  options: { dims?: 2 | 3; separated?: boolean; attributes?: Record<string, Vector>; crs?: unknown } = {},
): Table => {
  const { dims = 2, separated = false, attributes, crs } = options;

  return tableOf(
    nested(rows, DEPTH[encoding], dims, separated),
    `geoarrow.${encoding}`,
    attributes,
    crs === undefined ? undefined : { crs },
  );
};

/** WKB, little-endian: a point, or a polygon of rings */
export const wkb = (geometry: { point: Position } | { polygon: Position[][] }): Uint8Array => {
  const bytes: number[] = [];
  const u32 = (v: number) => {
    const b = new Uint8Array(4);

    new DataView(b.buffer).setUint32(0, v, true);
    bytes.push(...b);
  };
  const f64 = (v: number) => {
    const b = new Uint8Array(8);

    new DataView(b.buffer).setFloat64(0, v, true);
    bytes.push(...b);
  };

  bytes.push(1);
  if ('point' in geometry) {
    u32(1);
    f64(geometry.point[0]);
    f64(geometry.point[1]);
  } else {
    u32(3);
    u32(geometry.polygon.length);
    geometry.polygon.forEach((ring) => {
      u32(ring.length);
      ring.forEach(([x, y]) => {
        f64(x);
        f64(y);
      });
    });
  }

  return Uint8Array.from(bytes);
};

/** A column of WKB geometries (null for none) */
export const wkbColumn = (geometries: (Uint8Array | null)[]): Data => {
  const offsets = new Int32Array(geometries.length + 1);

  geometries.forEach((g, i) => {
    offsets[i + 1] = (offsets[i] ?? 0) + (g?.length ?? 0);
  });
  const nulls = geometries.filter((g) => g === null).length;
  const bitmap = new Uint8Array(Math.ceil(geometries.length / 8));

  geometries.forEach((g, i) => {
    if (g) bitmap[i >> 3] = (bitmap[i >> 3] ?? 0) | (1 << (i & 7));
  });

  return makeData({
    type: new Binary(),
    length: geometries.length,
    nullCount: nulls,
    nullBitmap: nulls > 0 ? bitmap : undefined,
    valueOffsets: offsets,
    data: Uint8Array.from(geometries.flatMap((g) => (g ? [...g] : []))),
  });
};

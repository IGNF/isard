/**
 * The feature layers' data in columns (#502), between what the application gives and what each consumer makes of it:
 * GeoArrow's layout, the positions in Mercator. A geometry is one of three kinds, GeoArrow's multi geometries (a single
 * one a multi of one part): points (a feature's points), lines (a feature's lines, a line's positions), polygons (a
 * feature's polygons, a polygon's rings, a ring's positions), each level an array of offsets into the next. A GeoArrow
 * table is kept so (`FeatureColumns`), its attributes typed columns read from its buffers: all typed arrays, it goes to
 * a worker as it is. GeoJSON is kept as it is given (`GeoJsonRows`), its geometry made in the same layout when the
 * engine needs it, then dropped: the features already hold it. From either the engine takes its arrays (a feature per
 * part), the styles each feature's properties, picking a feature by its index and the export its GeoJSON.
 */

import { type ApplicationCrs, type Crs, inverseMany } from '../generated/geodesy/geodesy.ts';
import { latitude, longitude, mercatorX, mercatorY } from '../util/geo.ts';
import type { Feature, Geometry, Position, Properties } from '../util/geojson.ts';
import { reproject } from './reproject.ts';

/** What a layer's geometry is: GeoArrow's multipoint, multilinestring or multipolygon */
export type GeometryKind = 'points' | 'lines' | 'polygons';

/** A layer's geometry in GeoArrow's layout */
export interface GeometryColumns {
  readonly kind: GeometryKind;
  /** Mercator x, y of each position (0 to 1), interleaved, in 64-bit floats: precise to the millimetre anywhere */
  readonly positions: Float64Array;
  /** Metres, one per position: its third coordinate (0 for one without); undefined where none has one */
  readonly heights: Float64Array | undefined;
  /** The offsets from the outermost: points [feature → position]; lines [feature → line, line → position]; polygons
   * [feature → polygon, polygon → ring, ring → position]. Each one more entry than what it splits, from 0 */
  readonly offsets: readonly Uint32Array[];
}

/** A column of a table's attribute, as its buffers hold it */
export type AttributeColumn =
  /** Numbers, one per feature; `valid` 0 where a feature has none (null) */
  | {
      readonly type: 'numbers';
      readonly values:
        | Float64Array
        | Float32Array
        | Int32Array
        | Int16Array
        | Int8Array
        | Uint32Array
        | Uint16Array
        | Uint8Array;
      readonly valid: Uint8Array | undefined;
    }
  /** UTF-8 strings: feature i's bytes from `offsets[i]` to `offsets[i + 1]` */
  | {
      readonly type: 'strings';
      readonly offsets: Int32Array;
      readonly bytes: Uint8Array;
      readonly valid: Uint8Array | undefined;
    }
  /** Values of a dictionary, by their index */
  | {
      readonly type: 'dictionary';
      readonly indices: Int32Array | Int16Array | Int8Array | Uint32Array | Uint16Array | Uint8Array;
      readonly dictionary: readonly unknown[];
      readonly valid: Uint8Array | undefined;
    }
  /** Any other value, read one by one from the table (dates, booleans, lists) */
  | { readonly type: 'values'; readonly values: readonly unknown[] };

/** A layer's features as its style, its filter and picking read them: how many, each one's properties, each one as
 * GeoJSON */
export interface FeatureRows<P> {
  readonly length: number;
  properties(index: number): P;
  /** The feature of an index: the one given, or made from the columns */
  feature(index: number): Feature<P> | undefined;
}

/** GeoJSON features as rows, kept as they are given (in their CRS: `crs`, undefined for longitudes and latitudes) */
export interface GeoJsonRows<P> extends FeatureRows<P> {
  readonly features: readonly Feature<P>[];
  readonly crs: Crs | ApplicationCrs | undefined;
  /** All of them in longitudes and latitudes: those given, or reprojected in one call (not kept) */
  lonLat(): readonly Feature<P>[];
}

/** Whether rows are GeoJSON's (`geoJsonRows`) */
export const isGeoJsonRows = <P>(rows: FeatureRows<P>): rows is GeoJsonRows<P> => 'lonLat' in rows;

/** The properties of a feature given */
const propertiesOf = <P>(features: readonly Feature<P>[], index: number): P => {
  const feature = features[index];

  if (!feature) throw new RangeError(`isard: no feature ${index}`);

  return feature.properties;
};

/** GeoJSON features as a layer keeps them: as they are given (in `crs`, if not longitudes and latitudes), their
 * geometry made again when the engine needs it, in one call to the geodesy module for a CRS's; a feature reprojected
 * when asked for (picking, the export), no copy of them kept */
export const geoJsonRows = <P>(features: readonly Feature<P>[], crs?: Crs | ApplicationCrs): GeoJsonRows<P> => ({
  features,
  crs,
  length: features.length,
  properties: (index) => propertiesOf(features, index),
  feature: (index) => {
    const feature = features[index];

    return crs && feature ? reproject([feature], crs).features[0] : feature;
  },
  lonLat: () => (crs ? reproject([...features], crs).features : features),
});

const utf8 = new TextDecoder();

/** The value of a column for a feature, null for none */
export const attributeAt = (column: AttributeColumn, index: number): unknown => {
  if (column.type === 'values') return column.values[index] ?? null;
  if (column.valid && column.valid[index] === 0) return null;
  if (column.type === 'numbers') return column.values[index] ?? null;
  if (column.type === 'dictionary') return column.dictionary[column.indices[index] ?? -1] ?? null;

  return utf8.decode(column.bytes.subarray(column.offsets[index], column.offsets[index + 1]));
};

/** A layer's features in columns: its geometry, its attributes */
export class FeatureColumns<P = Properties> implements FeatureRows<P> {
  /** The columns in order, for each feature's properties */
  readonly #columns: readonly [string, AttributeColumn][];

  constructor(
    readonly geometry: GeometryColumns,
    /** The attributes' columns by name */
    readonly attributes: ReadonlyMap<string, AttributeColumn>,
  ) {
    this.#columns = [...attributes];
  }

  /** The features: as many as the outermost offsets split */
  get length(): number {
    return (this.geometry.offsets[0]?.length ?? 1) - 1;
  }

  properties(index: number): P {
    const properties: Record<string, unknown> = {};

    // For each feature the style reads: a loop
    for (const [name, column] of this.#columns) properties[name] = attributeAt(column, index);

    // A table's columns, as the application says its rows are (`addFills<P>`)
    return properties as P;
  }

  feature(index: number): Feature<P> | undefined {
    if (index < 0 || index >= this.length) return undefined;

    return { type: 'Feature', geometry: geometryOf(this.geometry, index), properties: this.properties(index) };
  }
}

// ── From GeoJSON ──

/** Every geometry of a feature, collections flattened */
export function* geometries(geometry: Geometry | null): Generator<Geometry> {
  if (!geometry) return;
  if (geometry.type === 'GeometryCollection') for (const g of geometry.geometries) yield* geometries(g);
  else yield geometry;
}

/** A growable typed array */
class Grow<T extends Float64Array | Uint32Array> {
  length = 0;
  constructor(public data: T) {}
  push(value: number): void {
    if (this.length === this.data.length) {
      const next = new (this.data.constructor as new (n: number) => T)(Math.max(16, this.data.length * 2));

      next.set(this.data);
      this.data = next;
    }
    this.data[this.length++] = value;
  }
  done(): T {
    return this.data.subarray(0, this.length) as T;
  }
}

/** The levels of offsets of each kind */
export const LEVELS: Record<GeometryKind, number> = { points: 1, lines: 2, polygons: 3 };

/** Whether positions out of degrees were told: once a page, moving data being read again at each move */
const told = { outOfDegrees: false };

/** Says once that positions taken as longitudes and latitudes cannot be (a Lambert-93 file that does not name its CRS):
 * they are drawn out of the map, which stays empty. Judged on the first position, not on each: a file is in one CRS */
const tellOutOfDegrees = (positions: Float64Array): void => {
  if (told.outOfDegrees) return;

  const first = positions.findIndex((value, i) => i % 2 === 0 && Number.isFinite(value));
  const x = positions[first] ?? 0;
  const y = positions[first + 1] ?? 0;

  // Longitudes past 180° are those of a shape across the antimeridian, up to a world away
  if (first < 0 || (Math.abs(x) <= 540 && Math.abs(y) <= 90)) return;
  told.outOfDegrees = true;
  console.warn(
    `isard: positions that are not longitudes and latitudes (the first: ${x}, ${y}), drawn out of the map. Name their CRS: the option crs of a file ({ url, format, crs: 'EPSG:2154' }), the crs member of a GeoJSON collection`,
  );
};

/** Positions in longitudes and latitudes, or in a CRS's x and y, into Mercator in place: those of a CRS to longitudes
 * and latitudes first, all in one call to the geodesy module */
export const toMercator = (positions: Float64Array, crs: Crs | ApplicationCrs | undefined): Float64Array => {
  if (crs) inverseMany(crs, positions);
  else tellOutOfDegrees(positions);
  for (let i = 0; i + 1 < positions.length; i += 2) {
    positions[i] = mercatorX(positions[i] ?? Number.NaN);
    positions[i + 1] = mercatorY(positions[i + 1] ?? Number.NaN);
  }

  return positions;
};

/** The geometry of features in one kind: points take Point and MultiPoint, lines LineString and MultiLineString and
 * the rings of Polygon and MultiPolygon, polygons Polygon and MultiPolygon; the rest left out. Positions in longitudes
 * and latitudes (or in `crs`), into Mercator */
export const geoJsonGeometry = (
  geometryAt: (index: number) => Geometry | null,
  count: number,
  kind: GeometryKind,
  crs?: Crs | ApplicationCrs,
): GeometryColumns => {
  const positions = new Grow(new Float64Array(1024));
  /** The heights, from the first position that has one (those before at 0) */
  let heights: Grow<Float64Array> | undefined;
  const levels = Array.from({ length: LEVELS[kind] }, () => new Grow(new Uint32Array(64)));
  const [outer, middle, inner] = levels;
  const position = (p: Position) => {
    const z = p[2];

    positions.push(p[0]);
    positions.push(p[1]);
    if (z !== undefined && !heights) {
      heights = new Grow(new Float64Array(Math.max(16, positions.data.length / 2)));
      heights.length = positions.length / 2 - 1;
    }
    heights?.push(typeof z === 'number' && Number.isFinite(z) ? z : 0);
  };
  /** A list of positions, the last level's part */
  const part = (coordinates: Position[], level: Grow<Uint32Array> | undefined) => {
    level?.push(positions.length / 2);
    for (const p of coordinates) position(p);
  };
  const polygon = (rings: Position[][]) => {
    if (kind === 'lines') {
      for (const ring of rings) part(ring, middle);
    } else {
      middle?.push(inner?.length ?? 0);
      for (const ring of rings) part(ring, inner);
    }
  };

  for (let i = 0; i < count; i++) {
    outer?.push(kind === 'points' ? positions.length / 2 : (middle?.length ?? 0));
    for (const g of geometries(geometryAt(i))) {
      if (kind === 'points') {
        if (g.type === 'Point') position(g.coordinates);
        else if (g.type === 'MultiPoint') for (const p of g.coordinates) position(p);
      } else if (kind === 'lines' && g.type === 'LineString') part(g.coordinates, middle);
      else if (kind === 'lines' && g.type === 'MultiLineString') for (const l of g.coordinates) part(l, middle);
      else if (g.type === 'Polygon') polygon(g.coordinates);
      else if (g.type === 'MultiPolygon') for (const p of g.coordinates) polygon(p);
    }
  }
  // Each level closed by the count of the next
  levels.forEach((level, k) => {
    level.push(levels[k + 1]?.length ?? positions.length / 2);
  });

  return {
    kind,
    positions: toMercator(positions.done(), crs),
    heights: heights?.done(),
    offsets: levels.map((level) => level.done()),
  };
};

/** The geometry of a layer's rows in one kind: a table's columns, or made from the GeoJSON features for the engine
 * (not kept: the features are, as the application gave them) */
export const rowsGeometry = <P>(rows: FeatureColumns<P> | GeoJsonRows<P>, kind: GeometryKind): GeometryColumns =>
  rows instanceof FeatureColumns
    ? rows.geometry
    : geoJsonGeometry((i) => rows.features[i]?.geometry ?? null, rows.length, kind, rows.crs);

// ── For the engine ──

/** The feature of each part from the outermost offsets: the engine's `feature` arrays */
export const featureOfParts = (offsets: Uint32Array): Uint32Array => {
  const out = new Uint32Array(offsets[offsets.length - 1] ?? 0);

  for (let f = 0; f + 1 < offsets.length; f++) out.fill(f, offsets[f], offsets[f + 1]);

  return out;
};

/** The arrays of `addCircles` and `setCircles`: a points geometry's */
export const circleArrays = ({ positions, offsets }: GeometryColumns) => ({
  points: positions,
  feature: featureOfParts(offsets[0] ?? new Uint32Array(1)),
});

/** The arrays of `addLines` and `setLines`: a lines geometry's (its heights apart) */
export const lineArrays = ({ positions, offsets }: GeometryColumns) => {
  const [outer = new Uint32Array(1), start = new Uint32Array(1)] = offsets;

  return { points: positions, start, feature: featureOfParts(outer) };
};

/** The arrays of `addFills` and `setFills` (and the volumes', the extrusions'): a polygons geometry's */
export const fillArrays = ({ positions, offsets }: GeometryColumns) => {
  const [outer = new Uint32Array(1), polygonStart = new Uint32Array(1), ringStart = new Uint32Array(1)] = offsets;

  return { points: positions, ringStart, polygonStart, feature: featureOfParts(outer) };
};

// ── To GeoJSON ──

/** Position i in longitude, latitude and height */
const lonLat = ({ positions, heights }: GeometryColumns, i: number): Position => {
  const at: Position = [longitude(positions[2 * i] ?? 0), latitude(positions[2 * i + 1] ?? 0)];

  if (heights) at.push(heights[i] ?? 0);

  return at;
};

/** A feature's geometry from the columns: a single geometry for one part, a multi for more, null for none */
export const geometryOf = (geometry: GeometryColumns, index: number): Geometry | null => {
  const { kind, offsets } = geometry;
  /** The entries of a level that entry `i` of the level above holds, each one made */
  const parts = <T>(level: number, i: number, make: (k: number) => T): T[] => {
    const from = offsets[level]?.[i] ?? 0;
    const to = offsets[level]?.[i + 1] ?? from;

    return Array.from({ length: to - from }, (_, k) => make(from + k));
  };
  const position = (p: number) => lonLat(geometry, p);
  const line = (level: number) => (l: number) => parts(level, l, position);

  if (kind === 'points') {
    const points = parts(0, index, position);
    const [only] = points;

    if (!only) return null;

    return points.length === 1 ? { type: 'Point', coordinates: only } : { type: 'MultiPoint', coordinates: points };
  }
  if (kind === 'lines') {
    const lines = parts(0, index, line(1));
    const [only] = lines;

    if (!only) return null;

    return lines.length === 1
      ? { type: 'LineString', coordinates: only }
      : { type: 'MultiLineString', coordinates: lines };
  }

  const polygons = parts(0, index, (p) => parts(1, p, line(2)));
  const [only] = polygons;

  if (!only) return null;

  return polygons.length === 1
    ? { type: 'Polygon', coordinates: only }
    : { type: 'MultiPolygon', coordinates: polygons };
};

/**
 * Feature layers: lines, circles and fills from GeoJSON or a GeoArrow table, kept in columns (`data/columns.ts`),
 * styled per feature. A style value is a constant, zoom stops (`[[zoom, value], …]`, linear in between, as MapLibre's
 * `interpolate linear zoom`), or a function of the feature returning either, evaluated once per feature when the data
 * or the style change (once for all when it is the same for all): the engine keeps the result in textures, and
 * restyling, recoloring by values or filtering never touches the geometry.
 */

import { type ApplicationCrs, type Crs, type CrsLike, getCrs, isGeographic } from '../geodesy/geodesy.api.ts';
import { prepareGeodesy } from '../geodesy/module.ts';
import { crsOfWkt } from '../geodesy/wkt.ts';
import { Layer } from '../layers/layers.ts';
import { report } from '../map/checks.ts';
import { FLOATS, STYLE } from '../style/floats.ts';
import {
  evaluate as evaluateExpression,
  filter as filterExpression,
  isExpression,
  type Json,
} from '../style/vectorstyle.ts';
import type { FeatureTime, LayerHost } from '../types.ts';
import { parseColor, type Ramp, rampTexels } from '../util/color.ts';
import { sameMask, spansOf, standsAt } from '../util/feature-time.ts';
import type { Feature, FeatureCollection, FeatureData, Geometry, Position, Properties } from '../util/geojson.ts';
import { isRecord } from '../util/guards.ts';
import type { Engine } from '../wasm/isard_webgpu.js';
import {
  circleArrays,
  FeatureColumns,
  type FeatureRows,
  fillArrays,
  type GeoJsonRows,
  type GeometryKind,
  geoJsonGeometry,
  geoJsonRows,
  isGeoJsonRows,
  lineArrays,
  perFeature,
  rowsGeometry,
  toMercator,
} from './columns.ts';
import type { FeatureLayerStyle } from './features.api.ts';
import type { FeatureFileRead, FeatureFileSource } from './files.ts';
import { type GeoArrowTable, geoArrowColumns, isGeoArrowTable } from './geoarrow.ts';
import { crsOf, reproject } from './reproject.ts';

export type { Feature, FeatureCollection, FeatureData, GeoArrowTable, Geometry, Position, Properties };
// What the declared layers' code (`features.api.ts`) calls
/** @internal */
export { perFeature };

// ── Style values ──

/** Zoom stops: `[[zoom, value], …]` in increasing zooms, up to four, linear in between, constant outside */
export type Stops = [zoom: number, value: number][];
/** A size: CSS pixels, or zoom stops */
export type Size = number | Stops;
/** A value for all features, or a function of each feature (its properties and its index in the data) */
// Where they were, for the layers and the API
export { parseColor, type Ramp, rampTexels };

/** A MapLibre expression of a feature's properties, as a JSON description holds it: `["get", "color"]`,
 * `["match", ["get", "kind"], "river", "#36c", "#999"]`, `["*", ["get", "lanes"], 2]`. Evaluated once per feature, on
 * its properties: a size following the zoom is given as stops, not with `["zoom"]` */
export type Expression = Json[];

/** Which features are drawn: a predicate of each feature, or a MapLibre filter expression of its properties
 * (`["==", ["get", "kind"], "river"]`) */
export type Filter<P = Properties> = ((properties: P, index: number) => boolean) | Expression;

export type Styled<T, P = Properties> = T | ((properties: P, index: number) => T) | Expression;

/** Up to four stops as zooms then values, constant if a number */
export const stops = (size: Size): [number, number, number, number, number, number, number, number] => {
  if (!Array.isArray(size)) {
    // A style function may return nothing for a feature without the property: 0
    const v = Number.isFinite(size) ? size : 0;

    return [0, 0, 0, 0, v, v, v, v];
  }

  // More than four: resampled at four zooms over their range
  const resampled = (): [number, number][] => {
    const z0 = size[0]?.[0] ?? 0;
    const z1 = size.at(-1)?.[0] ?? 0;

    return [0, 1, 2, 3].map((k): [number, number] => {
      const z = z0 + ((z1 - z0) * k) / 3;

      return [z, interpolate(size, z)];
    });
  };
  const s = size.length > 4 ? resampled() : size;
  const at = (k: number) => s[Math.min(k, s.length - 1)] ?? [0, 0];

  return [at(0)[0], at(1)[0], at(2)[0], at(3)[0], at(0)[1], at(1)[1], at(2)[1], at(3)[1]];
};

/** Value of zoom stops at a zoom */
export const interpolate = (size: Size, zoom: number): number => {
  if (typeof size === 'number') return size;

  const first = size[0];

  if (!first) return 0;
  if (zoom <= first[0]) return first[1];

  const k = size.findIndex(([z], i) => i > 0 && zoom <= z);

  if (k < 0) return size.at(-1)?.[1] ?? 0;

  const [z0, v0] = size[k - 1] ?? first;
  const [z1, v1] = size[k] ?? first;

  return v0 + ((v1 - v0) * (zoom - z0)) / Math.max(z1 - z0, 1e-9);
};

/** What an expression sees of a feature: its properties (none for what is not a record), no zoom */
const expressionContext = (properties: unknown) => ({
  zoom: 0,
  properties: isRecord(properties) ? properties : {},
  type: '',
});

export const evaluate = <T, P>(value: Styled<T, P>, properties: P, index: number): T => {
  if (typeof value === 'function') return (value as (p: P, i: number) => T)(properties, index);
  if (isExpression(value)) return evaluateExpression(value, expressionContext(properties)) as T;

  return value as T;
};

/** Whether a filter keeps a feature: its predicate's answer, or its expression's */
export const passes = <P>(filter: Filter<P>, properties: P, index: number): boolean =>
  typeof filter === 'function' ? filter(properties, index) : filterExpression(filter, expressionContext(properties));

// ── Geometry ──

/** Collections in another CRS, reprojected once (the layers read their data again) */
const reprojected = new WeakMap<object, Feature<unknown>[]>();

export const featuresOf = <P>(data: FeatureData<P>): Feature<P>[] => {
  if (Array.isArray(data)) return data;
  if (data.type !== 'FeatureCollection') return [data];
  if (crsOf(data) === undefined) return data.features;

  const cached = reprojected.get(data) as Feature<P>[] | undefined;

  if (cached) return cached;

  const features = reproject(data).features;

  reprojected.set(data, features);

  return features;
};

/** The features of the data as given, and their CRS when not longitudes and latitudes (a collection's `crs` member):
 * the lines, circles and fills read the positions in it, converted to Mercator in one call, without a reprojected copy
 * of the features */
export const sourceOf = <P>(
  data: FeatureData<P>,
): { features: Feature<P>[]; crs: Crs | ApplicationCrs | undefined } => {
  if (Array.isArray(data)) return { features: data, crs: undefined };
  if (data.type !== 'FeatureCollection') return { features: [data], crs: undefined };

  const name = crsOf(data);

  return { features: data.features, crs: name === undefined || isGeographic(name) ? undefined : getCrs(name) };
};

/** A file of features a layer reads off the page (GeoJSON, KML, GPX, CSV, TopoJSON, Shapefile): at a URL, its bytes,
 * or a Shapefile's parts. The layer starts empty and draws its features once read */
export interface FeatureFile extends FeatureFileSource {
  /** The CRS of its coordinates, over the one the file names (a GeoJSON's `crs`, a Shapefile's `.prj`); a CSV's and a
   * KML's default longitudes and latitudes. One isard cannot place: `registerCrs` names it, then its name */
  crs?: CrsLike | undefined;
}

/** What the lines, circles and fills take: GeoJSON, a GeoArrow table, or a file */
export type FeatureLayerData<P = Properties> = FeatureData<P> | GeoArrowTable | FeatureFile;

/** Whether data is a file to read (`{ url | bytes | parts, format }`) */
export const isFeatureFile = (data: unknown): data is FeatureFile =>
  isRecord(data) && typeof data.format === 'string' && !('type' in data);

/** The columns of each file read, by kind: what the layer takes once its file is read (`FeatureLayer.readFile`) */
const filesRead = new WeakMap<FeatureFile, Map<GeometryKind, FeatureColumns<unknown>>>();

/** The columns of an empty layer of a kind (a file not read yet) */
const noFeatures = <P>(kind: GeometryKind): FeatureColumns<P> => {
  const levels = { points: 1, lines: 2, polygons: 3 }[kind];

  return new FeatureColumns<P>(
    {
      kind,
      positions: new Float64Array(),
      heights: undefined,
      offsets: Array.from({ length: levels }, () => new Uint32Array(1)),
    },
    new Map(),
  );
};

/** The CRS of a file's positions: the one given, else its `.prj`'s (its axes honoured: the IGN's ADMIN EXPRESS in
 * EPSG:4326 writes its shapes latitude first), else the one it names; undefined for longitudes and latitudes */
const fileCrs = (file: FeatureFile, read: FeatureFileRead): Crs | ApplicationCrs | undefined => {
  if (file.crs !== undefined)
    return typeof file.crs === 'string' && isGeographic(file.crs) ? undefined : getCrs(file.crs);
  if (read.prj !== undefined) {
    const crs = crsOfWkt(read.prj, { axisOrder: true });

    if (crs === undefined) {
      throw new Error("isard: a Shapefile's .prj names a CRS isard does not make: registerCrs it, then { crs }");
    }

    return typeof crs === 'string' && isGeographic(crs) ? undefined : getCrs(crs);
  }

  return read.crs === undefined || isGeographic(read.crs) ? undefined : getCrs(read.crs);
};

/** A file read, as a layer of its kind keeps it: its positions into Mercator, from its CRS */
const fileColumns = <P>(file: FeatureFile, read: FeatureFileRead, kind: GeometryKind): FeatureColumns<P> => {
  const { positions, heights, offsets } = read;

  toMercator(positions, fileCrs(file, read));

  return new FeatureColumns<P>({ kind, positions, heights, offsets }, new Map(read.attributes));
};

/** How the lines, circles and fills keep their data: a table in columns, GeoJSON as it is */
export type FeatureLayerRows<P> = FeatureColumns<P> | GeoJsonRows<P>;

/** A layer's data as it keeps it, a table's geometry read in the layer's kind */
/** @internal */
export const rowsOf = <P>(data: FeatureLayerData<P>, kind: GeometryKind): FeatureLayerRows<P> => {
  if (isGeoArrowTable(data)) return geoArrowColumns<P>(data, kind);
  if (isFeatureFile(data))
    return (filesRead.get(data)?.get(kind) as FeatureColumns<P> | undefined) ?? noFeatures<P>(kind);

  const { features, crs } = sourceOf(data);

  return geoJsonRows(features, crs);
};

/** The arrays of `addFills` of GeoJSON features (the volumes', the extrusions') */
export const polygonGeometry = (features: readonly Feature<unknown>[], crs?: Crs | ApplicationCrs) =>
  fillArrays(geoJsonGeometry((i) => features[i]?.geometry ?? null, features.length, 'polygons', crs));

// ── Layers ──

/** What every feature layer shares: its data (`D`, read into its rows `R`), its style in the engine, values, filter */
export abstract class FeatureLayer<
  P,
  S extends FeatureLayerStyle<P>,
  D = FeatureLayerData<P>,
  R extends FeatureRows<P> = FeatureLayerRows<P>,
> extends Layer {
  protected rows: R;
  protected values: Float32Array | undefined;

  /** @internal */
  constructor(
    map: LayerHost,
    data: D,
    protected style: S,
  ) {
    super(map);
    this.rows = this.read(data);
    this.readFile(data);
    this.whenRemoved.push(map.clock.watch(() => this.timeChanged()));
    this.whenRemoved.push(() => {
      this.#file += 1;
    });
  }

  /** The file last given, counted: a file read after another was given, or after the layer is removed, is dropped */
  #file = 0;
  /** The reading of the file last given, resolved for other data */
  #reading: Promise<void> = Promise.resolve();

  /** Resolves once the file given as data (`{ url | bytes | parts, format }`) is read and its features drawn; rejects
   * when it cannot be read (the console says so too). At once for other data */
  whenLoaded(): Promise<void> {
    return this.#reading;
  }

  /** A file given and not read yet: read off the page, then taken as `setData` takes data (the layer empty until) */
  private readFile(data: D): void {
    this.#file += 1;
    this.#reading = Promise.resolve();
    if (!isFeatureFile(data) || !(this.rows instanceof FeatureColumns)) return;

    const file = this.#file;
    const { kind } = this.rows.geometry;

    if (filesRead.get(data)?.has(kind)) return;

    const { crs: _, ...source } = data;
    const read = this.map.readFeatures(source, kind);

    // Its CRS read by the geodesy module: compiled while the file is read
    void prepareGeodesy();
    this.#reading = this.map.track(
      read.then(async (features) => {
        await prepareGeodesy();
        if (file !== this.#file) return;

        const byKind = filesRead.get(data) ?? new Map();

        byKind.set(kind, fileColumns(data, features, kind));
        filesRead.set(data, byKind);
        this.setData(data);
      }),
    );
    this.#reading.catch(report);
  }

  /** @internal The data as the layer keeps it */
  protected abstract read(data: D): R;

  /** When each feature stands (`style.time`), read once a set of features and a `time` */
  #spans: { rows: R; time: FeatureTime; spans: Float64Array } | undefined;
  /** The mask last sent */
  #sent: Uint8Array | undefined;

  /** The map's time changed: the features standing then, if others */
  private timeChanged(): void {
    if (!this.style.time || this.id < 0) return;

    const mask = this.mask();

    if (sameMask(this.#sent, mask)) return;
    this.sendMask(this.map.engine, this.id, mask);
    this.map.requestRender();
  }

  private sendMask(engine: Engine, id: number, mask = this.mask()): void {
    this.#sent = mask;
    engine.setFeatureMask(id, mask);
  }

  /** The features, in the order of the data (their index is what `pick` returns): those given, or made from a table's
   * columns */
  get features(): readonly Feature<P>[] {
    return this.toGeoJson().features;
  }

  /** The feature of a picked index: the one given, or made from a table's columns */
  featureAt(index: number): Feature<P> | undefined {
    return this.rows.feature(index);
  }

  /** The features as GeoJSON in longitudes and latitudes: those given, or made from a table's columns (its export) */
  toGeoJson(): FeatureCollection<P> {
    const { rows } = this;

    // GeoJSON given in another CRS: reprojected in one call
    if (isGeoJsonRows(rows)) return { type: 'FeatureCollection', features: [...rows.lonLat()] };

    return {
      type: 'FeatureCollection',
      features: Array.from({ length: rows.length }, (_, i) => rows.feature(i)).filter((f) => f !== undefined),
    };
  }

  /** Replaces the features; the style is evaluated again for them */
  setData(data: D): void {
    const before = this.rows.length;

    this.rows = this.read(data);
    this.readFile(data);
    if (this.rows.length !== before) this.values = undefined;
    // A new feature count needs new textures: the layer is created again at its place
    if (this.rows.length !== before) this.recreate();
    else {
      this.upload(this.map.engine, this.id);
      this.applyStyle(this.map.engine, this.id);
    }
    this.map.requestRender();
  }

  setStyle(style: Partial<S>): void {
    this.style = { ...this.style, ...style };
    this.applyStyle(this.map.engine, this.id);
    this.map.requestRender();
  }

  /** One value per feature (in data order), colored through the style's `ramp`; NaN keeps a feature's color */
  setValues(values: Float32Array | undefined): void {
    this.values = values;
    this.map.engine.setFeatureValues(this.id, values ?? new Float32Array(this.rows.length).fill(Number.NaN));
    this.map.requestRender();
  }

  /** Shows only the features the predicate keeps; undefined shows them all */
  setFilter(filter: Filter<P> | undefined): void {
    this.style = { ...this.style, filter };
    this.sendMask(this.map.engine, this.id);
    this.map.requestRender();
  }

  setVisible(visible: boolean): void {
    this.setStyle({ visible } as Partial<S>);
  }

  /** The features drawn: kept by the filter, standing at the map's time */
  private mask(): Uint8Array {
    const { filter, time } = this.style;
    const { rows } = this;
    const mask = new Uint8Array(rows.length).fill(255);
    const now = this.map.clock.time;

    if (filter)
      mask.forEach((_, i) => {
        if (!passes(filter, rows.properties(i), i)) mask[i] = 0;
      });
    if (time) {
      const known = this.#spans;
      const spans =
        known && known.rows === rows && known.time === time
          ? known.spans
          : spansOf(
              Array.from({ length: rows.length }, (_, i) => rows.properties(i)),
              time,
            );

      this.#spans = { rows, time, spans };
      mask.forEach((_, i) => {
        if (!standsAt(spans, i, now)) mask[i] = 0;
      });
    }

    return mask;
  }

  /** Recreated in the engine at the same place (a new feature count) */
  private recreate(): void {
    const engine = this.map.engine;
    const old = this.id;

    this.attach(engine);
    this.map.replaceLayer(this, old);
  }

  /** @internal */
  protected create(engine: Engine): number {
    const id = this.add(engine);

    this.applyStyle(engine, id);
    if (this.values) engine.setFeatureValues(id, this.values);

    return id;
  }

  /** @internal Adds the geometry to the engine, returns the layer id */
  protected abstract add(engine: Engine): number;
  /** @internal Sends the geometry again (same feature count) */
  protected abstract upload(engine: Engine, id: number): void;
  /** Two colors and two sizes of a feature */
  protected abstract featureStyle(
    properties: P,
    index: number,
  ): [color: string, second: string, size: Size, second: Size];
  /** Whether the style differs from a feature to another (a function or an expression in it): evaluated for each one,
   * else once for all */
  protected abstract styledPerFeature(): boolean;
  /** @internal Layer-specific settings (dashes, alignment) */
  protected abstract applyExtra(engine: Engine, id: number): void;

  /** @internal */
  protected applyStyle(engine: Engine, id: number): void {
    const { rows } = this;
    const out = new Float32Array(rows.length * FLOATS);
    const write = (i: number) => {
      const [color, second, size, size2] = this.featureStyle(rows.properties(i), i);
      const o = i * FLOATS;

      out.set(parseColor(color), o + STYLE.color);
      out.set(parseColor(second), o + STYLE.second);
      out.set(stops(size), o + STYLE.size);
      out.set(stops(size2), o + STYLE.size2);
    };

    if (this.styledPerFeature()) for (let i = 0; i < rows.length; i++) write(i);
    else if (rows.length > 0) {
      // The first feature's, copied to the others in doubling blocks
      write(0);
      for (let n = FLOATS; n < out.length; n *= 2) out.copyWithin(n, 0, Math.min(n, out.length - n));
    }
    engine.setFeatureStyle(id, out);
    this.sendMask(engine, id);

    const { ramp, opacity, minZoom, maxZoom, visible } = this.style;
    const r = ramp && rampTexels(ramp);

    engine.setFeatureRamp(id, r?.rgba, r?.min ?? 0, r?.max ?? 1);
    engine.setFeatureLayer(id, Float32Array.from(stops(opacity)), minZoom, maxZoom, visible);
    this.applyExtra(engine, id);
  }
}

/** The engine's arrays of a feature layer's rows, by the geometry they are read as: the arguments of its engine calls
 * (`addLines`, `setFills`…), named as the engine names them, which `scripts/build/api.ts` binds them by. The arrays as
 * the columns made them, not copied
 * @internal */
export const engineArrays = {
  points: <P>(rows: FeatureLayerRows<P>) => circleArrays(rowsGeometry(rows, 'points')),
  polygons: <P>(rows: FeatureLayerRows<P>) => fillArrays(rowsGeometry(rows, 'polygons')),
  /** The lines, and in space (`altitudeReference`) their points' heights (0 for those without) and whether they are
   * above the sea; none for lines on the ground */
  lines: <P>(
    rows: FeatureLayerRows<P>,
    { altitudeReference }: { altitudeReference?: 'ground' | 'sea' | undefined },
  ) => {
    const geometry = rowsGeometry(rows, 'lines');
    const { heights, positions } = geometry;

    return {
      ...lineArrays(geometry),
      heights: altitudeReference ? (heights ?? new Float64Array(positions.length / 2)) : undefined,
      sea: altitudeReference === 'sea',
    };
  },
};

/** @internal A style value as the engine call of its field takes it (`convert` in the declarations) */
export const convertValue = {
  /** A line's dash and gap, solid when none */
  dash: (dash: [dash: number, gap: number] | undefined): [number, number] => dash ?? [0, 0],
};

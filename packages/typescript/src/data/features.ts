/**
 * Feature layers: lines, circles and fills from GeoJSON or a GeoArrow table, kept in columns (`data/columns.ts`),
 * styled per feature. Their public methods are declared in Rust (`isard_layers::feature_layers::api`) and written in
 * `generated/data/features.ts` over the base here (`FeatureLayerBase`): the data as the page keeps it, the style sent
 * to the engine. A style value is a constant, zoom stops (`[[zoom, value], …]`, linear in between, as MapLibre's
 * `interpolate linear zoom`), or a function of the feature returning either, evaluated once per feature when the data
 * or the style change (once for all when it is the same for all): the engine keeps the result in textures, and
 * restyling, recoloring by values or filtering never touches the geometry.
 */

import type { FeatureLayerStyle } from '../generated/data/features.ts';
import type { FeatureFile } from '../generated/data/files.ts';
import type { ApplicationCrs, Crs, CrsLike } from '../generated/geodesy/geodesy.ts';
import type { FeatureLayerData } from '../generated/types.ts';
import type { Engine } from '../generated/wasm/isard_webgpu.js';
import { prepareGeodesy } from '../geodesy/module.ts';
import { crsOfWkt } from '../geodesy/wkt.ts';
import { Layer } from '../layers/layers.ts';
import type { Json } from '../style/style.ts';
import type { LayerHost } from '../types.ts';
import { parseColor, type Ramp } from '../util/color.ts';
import {
  type Feature,
  type FeatureCollection,
  type FeatureData,
  type Geometry,
  givenFeatures,
  isCollection,
  type Position,
  type Properties,
} from '../util/geojson.ts';
import { isRecord } from '../util/guards.ts';
import { report } from '../util/report.ts';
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
  LEVELS,
  lineArrays,
  rowsGeometry,
  toMercator,
} from './columns.ts';
import type { FeatureFileRead } from './files.ts';
import { type GeoArrowTable, geoArrowColumns, isGeoArrowTable } from './geoarrow.ts';
import { crsOf, projectedCrs, reproject } from './reproject.ts';

export type { Feature, FeatureCollection, FeatureData, GeoArrowTable, Geometry, Position, Properties };

// ── Style values ──

/** Zoom stops: `[[zoom, value], …]` in increasing zooms, up to four, linear in between, constant outside */
export type Stops = [zoom: number, value: number][];
/** A size: CSS pixels, or zoom stops */
export type Size = number | Stops;
export { parseColor, type Ramp };

/** A MapLibre expression of a feature's properties, as a JSON description holds it: `["get", "color"]`,
 * `["match", ["get", "kind"], "river", "#36c", "#999"]`, `["*", ["get", "lanes"], 2]`. Evaluated once per feature, on
 * its properties: a size following the zoom is given as stops, not with `["zoom"]` */
export type Expression = Json[];

/** Which features are drawn: a predicate of each feature, or a MapLibre filter expression of its properties
 * (`["==", ["get", "kind"], "river"]`) */
export type Filter<P = Properties> = ((properties: P, index: number) => boolean) | Expression;

/** A value for all features, a function of each feature (its properties and its index in the data), or an expression */
export type Styled<T, P = Properties> = T | ((properties: P, index: number) => T) | Expression;

// ── Geometry ──

/** Collections in another CRS, reprojected once (the layers read their data again) */
const reprojected = new WeakMap<object, Feature<unknown>[]>();

export const featuresOf = <P>(data: FeatureData<P>): Feature<P>[] => {
  const given = givenFeatures(data);

  if (!isCollection(data) || crsOf(data) === undefined) return given;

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
  const features = givenFeatures(data);

  return { features, crs: isCollection(data) ? projectedCrs(crsOf(data)) : undefined };
};

/** Whether data is a file to read (`{ url | bytes | parts, format }`) */
export const isFeatureFile = (data: unknown): data is FeatureFile =>
  isRecord(data) && typeof data.format === 'string' && !('type' in data);

/** The columns of each file read, by kind: what the layer takes once its file is read (`FeatureLayer.readFile`) */
const filesRead = new WeakMap<FeatureFile, Map<GeometryKind, FeatureColumns<unknown>>>();

/** The columns of an empty layer of a kind (a file not read yet) */
const noFeatures = <P>(kind: GeometryKind): FeatureColumns<P> => {
  const levels = LEVELS[kind];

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
const fileCrs = (given: CrsLike | undefined, read: FeatureFileRead): Crs | ApplicationCrs | undefined => {
  if (given !== undefined) return projectedCrs(given);
  if (read.prj !== undefined) {
    const crs = crsOfWkt(read.prj, { axisOrder: true });

    if (crs === undefined) {
      throw new Error("isard: a Shapefile's .prj names a CRS isard does not make: registerCrs it, then { crs }");
    }

    return projectedCrs(crs);
  }

  return projectedCrs(read.crs);
};

/** Features read by the features module, as a layer of their kind keeps them: their positions into Mercator, from
 * the CRS given (a file's `crs`), else the one they name. A WFS followed's tiles too (`map.followWfs`), the geodesy
 * module ready */
export const readColumns = <P>(read: FeatureFileRead, kind: GeometryKind, crs?: CrsLike): FeatureColumns<P> => {
  const { positions, heights, offsets } = read;

  toMercator(positions, fileCrs(crs, read));

  return new FeatureColumns<P>({ kind, positions, heights, offsets }, new Map(read.attributes));
};

/** How the lines, circles and fills keep their data: a table in columns, GeoJSON as it is */
export type FeatureLayerRows<P> = FeatureColumns<P> | GeoJsonRows<P>;

/** @internal A layer's data as it keeps it, a table's geometry read in the layer's kind */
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

/** The geometry each kind of feature layer draws */
const GEOMETRY_KINDS = { circles: 'points', fills: 'polygons', lines: 'lines', volumes: 'polygons' } as const;

/** What every feature layer keeps and sends to the engine: its data (`D`, read into its rows `R`), its style, its
 * values; its public methods are the generated `FeatureLayer`'s (`generated/data/features.ts`) */
export abstract class FeatureLayerBase<
  P,
  S extends FeatureLayerStyle<P>,
  D = FeatureLayerData<P>,
  R extends FeatureRows<P> = FeatureLayerRows<P>,
> extends Layer {
  protected rows: R;
  /** @internal One value per feature, colored through the style's ramp (`setValues`) */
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

  /** @internal The reading of the file given as data (`whenLoaded`) */
  protected fileRead(): Promise<void> {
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

    const given: FeatureFile = data;
    const { crs: _, ...source } = given;
    const read = this.map.readFeatures(source, kind);

    // Its CRS read by the geodesy module: compiled while the file is read
    void prepareGeodesy();
    this.#reading = this.map.track(
      read.then(async (features) => {
        await prepareGeodesy();
        if (file !== this.#file) return;

        const byKind = filesRead.get(data) ?? new Map();

        byKind.set(kind, readColumns(features, kind, data.crs));
        filesRead.set(data, byKind);
        this.replaceData(data);
      }),
    );
    this.#reading.catch((error: unknown) => {
      // Other data given since: nobody waits for this file
      if (file === this.#file) this.map.failed(error, { layer: this, url: given.url }, report);
    });
  }

  /** @internal The data as the layer keeps it */
  protected abstract read(data: D): R;

  /** The rows whose properties the engine has, for the style that reads them */
  #propertiesSent: R | undefined;
  /** The rows whose geometry types and ids the engine has, for the style that reads them */
  #identitiesSent: R | undefined;

  /** The rows the engine has, which its picks number; undefined: none, its layer not made */
  #rowsSent: R | undefined;
  /** The values it has for them */
  #valuesSent: Float32Array | undefined;
  /** The engine waits for the rows, given while the page is hidden: their style and their values are sent with them */
  #rowsWait = false;
  /** The values changed while the rows wait */
  #valuesWait = false;

  /** The style the engine has for these rows; undefined: none yet */
  #styleSent: S | undefined;

  /** The map's time changed: the features standing then, if others */
  private timeChanged(): void {
    if (this.style.time && this.id >= 0 && this.map.engine.setFeatureTime(this.id, this.map.clock.time))
      this.map.requestRender();
  }

  /** @internal The feature of an index (`featureAt`): the one given, or made from a table's columns */
  protected featureOf(index: number): Feature<P> | undefined {
    return this.rows.feature(index);
  }

  /** @internal */
  override numbering(): ((index: number) => Feature<P> | undefined) | undefined {
    const rows = this.#rowsSent;

    return rows && ((index) => rows.feature(index));
  }

  /** @internal The features in longitudes and latitudes (`features`): those given, or made from a table's columns */
  protected featureList(): Feature<P>[] {
    const { rows } = this;

    // GeoJSON given in another CRS: reprojected in one call
    if (isGeoJsonRows(rows)) return [...rows.lonLat()];

    return Array.from({ length: rows.length }, (_, i) => rows.feature(i)).filter((f) => f !== undefined);
  }

  /** @internal The features as a GeoJSON collection (`toGeoJson`) */
  protected featureCollection(): FeatureCollection<P> {
    return { type: 'FeatureCollection', features: this.featureList() };
  }

  /** @internal New data (`setData`): read, the style evaluated again for it */
  protected replaceData(data: D): void {
    this.replaceRows(this.read(data));
    this.readFile(data);
  }

  /** @internal Replaces the features by features already in columns, in Mercator (a WFS followed, `map.followWfs`) */
  setColumns(
    this: FeatureLayerBase<P, FeatureLayerStyle<P>, FeatureLayerData<P>, FeatureLayerRows<P>>,
    columns: FeatureColumns<P>,
  ): void {
    this.replaceRows(columns);
  }

  /** @internal The geometry its features are read in (a WFS followed's tiles) */
  get geometryKind(): GeometryKind {
    return GEOMETRY_KINDS[this.kind];
  }

  /** New rows drawn: the style evaluated again for them */
  private replaceRows(rows: R): void {
    const before = this.rows.length;

    this.rows = rows;
    // Data that came after its removal: not drawn again
    if (this.removed) return;
    if (this.rows.length !== before) {
      this.values = undefined;
      this.#valuesWait = true;
    }
    this.#rowsWait = true;
    // A hidden page draws no frame, and the GPU's memory is given back after a frame: rows sent at each call would pile
    // up there. The next frame sends the last ones
    if (document.hidden) this.map.beforeNextFrame(this.#sendWaiting);
    else this.sendRows();
    this.map.requestRender();
  }

  /** The rows waiting for a frame, sent as it is about to be drawn */
  readonly #sendWaiting = (): void => {
    if (!this.removed) this.sendRows();
  };

  /** @internal Whether the engine waits for the rows: nothing sent of them alone */
  protected get rowsWait(): boolean {
    return this.#rowsWait;
  }

  /** @internal Sends the engine the rows it waits for, if any: before the engine answers about them too. Rows a
   * function of the style throws for are refused: those the engine has stay, in the layer's style now, or in the one
   * they were drawn in if it throws for them too */
  protected sendRows(): void {
    if (!this.#rowsWait) return;

    const [rows, values, drawn] = [this.#rowsSent, this.#valuesSent, this.#styleSent];

    try {
      this.replaceSent();
    } catch (error) {
      this.#rowsWait = false;
      this.#valuesWait = false;
      if (rows) {
        this.rows = this.#rowsSent = rows;
        this.values = this.#valuesSent = values;
        this.sendStyleOr(drawn);
      }
      throw error;
    }
  }

  /** The layer's style sent for the rows put back (`setStyle` may have changed it while the refused ones waited); a
   * function of it that throws for them: the style `drawn` before again */
  private sendStyleOr(drawn: S | undefined): void {
    const { engine } = this.map;

    this.#styleSent = undefined;
    try {
      this.sendStyle(engine, this.id, this.style);
    } catch (error) {
      if (!drawn) throw error;
      this.style = drawn;
      this.sendStyle(engine, this.id, drawn);
    }
  }

  private replaceSent(): void {
    // A new feature count needs new textures: the layer is created again at its place
    if (this.rows.length !== this.#rowsSent?.length) {
      this.recreate();

      return;
    }

    const { engine } = this.map;

    this.#rowsWait = false;
    this.#styleSent = undefined;
    // The style first: a function of it that throws leaves the geometry there
    this.sendStyle(engine, this.id, this.style);
    this.upload(engine, this.id);
    this.#rowsSent = this.rows;
    if (this.#valuesWait) this.sendValues(engine, this.id, this.values);
  }

  /** @internal The values sent (`setValues`); none: NaN for each feature, its color kept */
  protected sendValues(engine: Engine, id: number, values: Float32Array | undefined): void {
    this.#valuesWait = this.#rowsWait;
    if (this.#rowsWait) return;
    engine.setFeatureValues(id, values ?? new Float32Array(this.rows.length).fill(Number.NaN));
    this.#valuesSent = values;
  }

  /** @internal */
  protected create(engine: Engine): number {
    this.#rowsWait = false;
    this.#valuesWait = false;
    this.#rowsSent = undefined;
    this.#valuesSent = undefined;

    const id = this.add(engine);

    this.#rowsSent = this.rows;
    this.#propertiesSent = undefined;
    this.#identitiesSent = undefined;
    this.#styleSent = undefined;

    return this.withSettings(engine, id, () => {
      this.sendStyle(engine, id, this.style);
      if (this.values) this.sendValues(engine, id, this.values);
    });
  }

  /** @internal Adds the geometry to the engine, returns the layer id */
  protected abstract add(engine: Engine): number;
  /** @internal Sends the geometry again (same feature count) */
  protected abstract upload(engine: Engine, id: number): void;
  /** @internal What it draws, as the engine's style names it (`isard_layers::feature_layers::style`) */
  protected abstract readonly kind: 'circles' | 'fills' | 'lines' | 'volumes';
  /** @internal Layer-specific settings (dashes, alignment) */
  protected abstract applyExtra(engine: Engine, id: number): void;

  /** @internal The style sent to the engine (`setStyle`), evaluated there feature by feature; the properties first when
   * it reads them and the engine does not have these rows'. When only the filter or fields read for the whole layer
   * changed, those alone: the functions of the features' look are not called again. While the rows wait for a frame,
   * only read by the engine: a style it refuses is an error of the call that gives it, not of that frame */
  protected sendStyle(engine: Engine, id: number, style: S): void {
    const { rows } = this;
    const properties = (index: number) => rows.properties(index);

    if (this.#rowsWait) {
      engine.checkFeatureStyle(this.kind, styleJson(style, properties, rows.length));

      return;
    }

    const change = this.#styleSent && lightChange(this.#styleSent, style);
    // The functions called before anything is sent: one that throws changes nothing
    const json = styleJson(change ?? style, properties, rows.length);

    if (readsProperties(style) && this.#propertiesSent !== rows) {
      engine.setFeatureProperties(id, propertiesJson(properties, rows.length));
      this.#propertiesSent = rows;
    }
    // A table's features have no id, and their geometry is the layer's kind, which the engine knows
    if (isGeoJsonRows(rows) && this.#identitiesSent !== rows && readsIdentities(Object.values(style))) {
      const { types, ids } = identitiesOf((i) => rows.features[i], rows.length);

      engine.setFeatureIdentities(id, types, ids);
      this.#identitiesSent = rows;
    }

    if (change) engine.restyleLayer(id, json);
    else {
      engine.styleFeatures(id, this.kind, json, this.map.clock.time);
      this.applyExtra(engine, id);
    }
    this.#styleSent = style;
  }
}

/** The fields of a style the engine reads for the whole layer (`Engine.restyleLayer`) */
const LAYER_FIELDS = ['opacity', 'minZoom', 'maxZoom', 'visible'] as const;

/** What `Engine.restyleLayer` takes for the change of a style from `before` to `after`: the fields read for the whole
 * layer, and the filter if it is another one. Undefined when the features' look is to be evaluated again: another field
 * changed, or none did (a function given again may read something that changed) */
const lightChange = (before: FeatureLayerStyle<never>, after: FeatureLayerStyle<never>): object | undefined => {
  const light: readonly string[] = [...LAYER_FIELDS, 'filter'];
  const keys = new Set([...Object.keys(before), ...Object.keys(after)]);
  const changed = [...keys].filter((key) => Reflect.get(before, key) !== Reflect.get(after, key));

  if (changed.length === 0 || !changed.every((key) => light.includes(key))) return undefined;

  const { opacity, minZoom, maxZoom, visible, filter } = after;

  return {
    opacity,
    minZoom,
    maxZoom,
    visible,
    // Null, as JSON has no undefined: every feature drawn
    ...(changed.includes('filter') && { filter: filter ?? null }),
  };
};

/** Whether a value of a style is a MapLibre expression: a list whose first item is the operator's name */
export const isExpression = (value: unknown): value is Expression =>
  Array.isArray(value) && typeof value[0] === 'string';

/** @internal Whether a feature layer's style reads its features' properties in the engine: an expression, the dates */
export const readsProperties = (style: object): boolean =>
  ('time' in style && style.time !== undefined) || Object.values(style).some(isExpression);

/** @internal Whether some value of a style reads its features' geometry type or id (`["geometry-type"]`, `["id"]`, a
 * filter's `$type`): they are given to the engine for such a style alone */
export const readsIdentities = (value: unknown): boolean =>
  Array.isArray(value) &&
  (value[0] === 'id' || value[0] === 'geometry-type' || value[1] === '$type' || value.some(readsIdentities));

/** What a style may read of a feature beside its properties */
export type Identified = Pick<Feature<unknown>, 'geometry' | 'id'>;

/** The number of each geometry type (`isard_layers::feature_layers::identities`); 0 for the others */
const TYPE_NUMBERS: Readonly<Partial<Record<Geometry['type'], number>>> = {
  Point: 1,
  MultiPoint: 1,
  LineString: 2,
  MultiLineString: 2,
  Polygon: 3,
  MultiPolygon: 3,
};

/** @internal The geometry types and ids of `count` features as the engine reads them (`setFeatureIdentities`). An id as
 * MapLibre keeps a GeoJSON feature's: a whole number, or the one a text writes; not a number for any other */
export const identitiesOf = (
  feature: (index: number) => Identified | undefined,
  count: number,
): { types: Uint8Array; ids: Float64Array } => ({
  types: Uint8Array.from(
    { length: count },
    (_, i) => TYPE_NUMBERS[feature(i)?.geometry?.type ?? 'GeometryCollection'] ?? 0,
  ),
  ids: Float64Array.from({ length: count }, (_, i) => {
    const id = feature(i)?.id;

    return Number.isNaN(Number(id ?? Number.NaN)) ? Number.NaN : Number.parseInt(String(id), 10);
  }),
});

/** @internal The features' properties as the engine reads them (`setFeatureProperties`): a JSON list in their order */
export const propertiesJson = <P>(properties: (index: number) => P, count: number): string =>
  JSON.stringify(
    Array.from({ length: count }, (_, i) => properties(i)),
    // An Arrow column's 64-bit integers, which JSON has not
    (_, value: unknown) => (typeof value === 'bigint' ? Number(value) : value),
  );

/** @internal A feature layer's style as the engine takes it (`styleFeatures`): JSON, each function of the feature
 * called here for each one and its values sent (`{ "values": [...] }`) */
export const styleJson = <P>(style: object, properties: (index: number) => P, count: number): string =>
  JSON.stringify(style, (_, value: unknown) =>
    typeof value === 'function'
      ? { values: Array.from({ length: count }, (_, i) => (value as (p: P, i: number) => unknown)(properties(i), i)) }
      : value,
  );

/** The engine's arrays of a feature layer's rows, by the geometry they are read as: the arguments of its engine calls
 * (`addLines`, `setFills`…), named as the engine names them, which `scripts/build/api.ts` binds them by. The arrays as
 * the columns made them, not copied
 * @internal */
export const engineArrays = {
  points: <P>(rows: FeatureLayerRows<P>) => circleArrays(rowsGeometry(rows, 'points')),
  polygons: <P>(rows: FeatureLayerRows<P>) => fillArrays(rowsGeometry(rows, 'polygons')),
  /** The lines, and in space (`altitudeReference`) their points' heights (0 for those without) and what they are
   * above; none for lines on the ground */
  lines: <P>(
    rows: FeatureLayerRows<P>,
    { altitudeReference }: { altitudeReference?: 'ground' | 'sea' | 'ellipsoid' | undefined },
  ) => {
    const geometry = rowsGeometry(rows, 'lines');
    const { heights, positions } = geometry;

    return {
      ...lineArrays(geometry),
      heights: altitudeReference ? (heights ?? new Float64Array(positions.length / 2)) : undefined,
      reference: altitudeReference,
    };
  },
};

/** @internal A style value as the engine call of its field takes it (`convert` in the declarations) */
export const convertValue = {
  /** A line's dash and gap, solid when none */
  dash: (dash: [dash: number, gap: number] | undefined): [number, number] => dash ?? [0, 0],
};

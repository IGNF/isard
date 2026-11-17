/**
 * Feature layers: lines, circles and fills from GeoJSON, styled per feature. A style value is a constant, zoom stops
 * (`[[zoom, value], …]`, linear in between, as MapLibre's `interpolate linear zoom`), or a function of the feature
 * returning either, evaluated once per feature when the data or the style change: the engine keeps the result in
 * textures, and restyling, recoloring by values or filtering never touches the geometry.
 */

import {
  evaluate as evaluateExpression,
  filter as filterExpression,
  isExpression,
  type Json,
} from '../basemap/vectorstyle.ts';
import { crsOf, reproject } from '../data/crs.ts';
import type { Feature, FeatureCollection, FeatureData, Geometry, Position, Properties } from '../data/geojson.ts';
import type { FeatureTime, LayerHost, Placement } from '../types.ts';
import { parseColor, type Ramp, rampTexels } from '../util/color.ts';
import { sameMask, spansOf, standsAt } from '../util/feature-time.ts';
import { mercatorX, mercatorY } from '../util/geo.ts';
import { isRecord } from '../util/guards.ts';
import { FLOATS, STYLE } from '../util/style-floats.ts';
import type { Engine } from '../wasm/isard_webgpu.js';
import { Layer } from './layers.ts';

export type { Feature, FeatureCollection, FeatureData, Geometry, Position, Properties };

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

export interface FeatureLayerStyle<P = Properties> {
  /** Layer opacity, 0 to 1, or zoom stops (a layer fading in past a zoom) (default 1) */
  opacity: Size;
  /** Zooms the layer shows in: from `minZoom` (included) to `maxZoom` (excluded) */
  minZoom: number;
  maxZoom: number;
  visible: boolean;
  /** Features drawn; the others hidden (default all) */
  filter: Filter<P> | undefined;
  /** The features shown at the map's time only, by the dates of their properties (default all, whatever the time) */
  time: FeatureTime | undefined;
  /** Colors of the values given by `setValues`: a feature with a value takes its color here, the others keep theirs */
  ramp: Ramp | undefined;
}

export interface LineStyle<P = Properties> extends FeatureLayerStyle<P> {
  /** CSS color: `#rgb`, `#rrggbb`, `#rrggbbaa`, `rgb()`, `rgba()` (default `#000`) */
  color: Styled<string, P>;
  /** CSS pixels (default 1) */
  width: Styled<Size, P>;
  /** Dash and gap, in line widths (MapLibre's `line-dasharray`); undefined: solid */
  dash: [dash: number, gap: number] | undefined;
}

export interface CircleStyle<P = Properties> extends FeatureLayerStyle<P> {
  color: Styled<string, P>;
  /** CSS pixels (default 5) */
  radius: Styled<Size, P>;
  strokeColor: Styled<string, P>;
  /** CSS pixels (default 0) */
  strokeWidth: Styled<Size, P>;
  /** `'viewport'` (default): discs facing the screen; `'map'`: lying on the ground (MapLibre's
   * `circle-pitch-alignment`) */
  alignment: 'viewport' | 'map';
}

export interface FillStyle<P = Properties> extends FeatureLayerStyle<P> {
  color: Styled<string, P>;
}

export interface LineOptions<P = Properties> extends Partial<LineStyle<P>>, Placement {
  /** LineString and MultiLineString features; the rings of Polygon and MultiPolygon features are drawn as lines */
  data: FeatureData<P>;
  /** Lines in space: each point at its third coordinate, metres above the ground (`'ground'`) or above the sea
   * (`'sea'`; a point without one at 0), hidden by what stands in front of it (a measure from a roof to the street, a
   * flight path, a cable). Without it, the lines lie on the ground (their third coordinates left out) */
  altitudeReference?: 'ground' | 'sea';
}
export interface CircleOptions<P = Properties> extends Partial<CircleStyle<P>>, Placement {
  /** Point and MultiPoint features */
  data: FeatureData<P>;
}
export interface FillOptions<P = Properties> extends Partial<FillStyle<P>>, Placement {
  /** Polygon and MultiPolygon features */
  data: FeatureData<P>;
}

/** What every feature layer's style starts from */
export const FEATURE_DEFAULTS = {
  opacity: 1,
  minZoom: 0,
  maxZoom: 24,
  visible: true,
  filter: undefined,
  time: undefined,
  ramp: undefined,
} satisfies FeatureLayerStyle;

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
  push(...values: number[]): void {
    if (this.length + values.length > this.data.length) {
      const next = new (this.data.constructor as new (n: number) => T)(
        Math.max(16, this.data.length * 2, this.length + values.length),
      );

      next.set(this.data);
      this.data = next;
    }
    for (const v of values) this.data[this.length++] = v;
  }
  done(): T {
    return this.data.subarray(0, this.length) as T;
  }
}

/** Lines of the features: points (Mercator), first point of each line, feature of each line, and the height of each
 * point (its third coordinate, 0 without) */
const lineGeometry = (features: Feature<unknown>[]) => {
  const points = new Grow(new Float64Array(1024));
  const heights = new Grow(new Float64Array(512));
  const start = new Grow(new Uint32Array(64));
  const feature = new Grow(new Uint32Array(64));
  const line = (coords: Position[], f: number) => {
    start.push(points.length / 2);
    feature.push(f);
    for (const [lon, lat, z] of coords) {
      points.push(mercatorX(lon), mercatorY(lat));
      heights.push(typeof z === 'number' && Number.isFinite(z) ? z : 0);
    }
  };

  features.forEach((f, i) => {
    for (const g of geometries(f.geometry)) {
      if (g.type === 'LineString') line(g.coordinates, i);
      else if (g.type === 'MultiLineString') for (const l of g.coordinates) line(l, i);
      else if (g.type === 'Polygon') for (const r of g.coordinates) line(r, i);
      else if (g.type === 'MultiPolygon') for (const p of g.coordinates) for (const r of p) line(r, i);
    }
  });
  start.push(points.length / 2);

  return { points: points.done(), heights: heights.done(), start: start.done(), feature: feature.done() };
};

const pointGeometry = (features: Feature<unknown>[]) => {
  const points = new Grow(new Float64Array(1024));
  const feature = new Grow(new Uint32Array(64));
  const point = ([lon, lat]: Position, f: number) => {
    points.push(mercatorX(lon), mercatorY(lat));
    feature.push(f);
  };

  features.forEach((f, i) => {
    for (const g of geometries(f.geometry)) {
      if (g.type === 'Point') point(g.coordinates, i);
      else if (g.type === 'MultiPoint') for (const p of g.coordinates) point(p, i);
    }
  });

  return { points: points.done(), feature: feature.done() };
};

export const polygonGeometry = (features: Feature<unknown>[]) => {
  const points = new Grow(new Float64Array(1024));
  const ringStart = new Grow(new Uint32Array(64));
  const polygonStart = new Grow(new Uint32Array(64));
  const feature = new Grow(new Uint32Array(64));
  const polygon = (rings: Position[][], f: number) => {
    polygonStart.push(ringStart.length);
    feature.push(f);
    for (const ring of rings) {
      ringStart.push(points.length / 2);
      for (const [lon, lat] of ring) points.push(mercatorX(lon), mercatorY(lat));
    }
  };

  features.forEach((f, i) => {
    for (const g of geometries(f.geometry)) {
      if (g.type === 'Polygon') polygon(g.coordinates, i);
      else if (g.type === 'MultiPolygon') for (const p of g.coordinates) polygon(p, i);
    }
  });
  ringStart.push(points.length / 2);
  polygonStart.push(ringStart.length - 1);

  return {
    points: points.done(),
    ringStart: ringStart.done(),
    polygonStart: polygonStart.done(),
    feature: feature.done(),
  };
};

// ── Layers ──

/** What every feature layer shares: its data, its style in the engine, values, filter */
export abstract class FeatureLayer<P, S extends FeatureLayerStyle<P>> extends Layer {
  protected list: Feature<P>[];
  protected values: Float32Array | undefined;

  /** @internal */
  constructor(
    map: LayerHost,
    data: FeatureData<P>,
    protected style: S,
  ) {
    super(map);
    this.list = featuresOf(data);
    this.whenRemoved.push(map.clock.watch(() => this.timeChanged()));
  }

  /** When each feature stands (`style.time`), read once a set of features and a `time` */
  #spans: { list: Feature<P>[]; time: FeatureTime; spans: Float64Array } | undefined;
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

  /** The features, in the order of the data (their index is what `pick` returns) */
  get features(): readonly Feature<P>[] {
    return this.list;
  }

  /** The feature of a picked index */
  featureAt(index: number): Feature<P> | undefined {
    return this.list[index];
  }

  /** Replaces the features; the style is evaluated again for them */
  setData(data: FeatureData<P>): void {
    const before = this.list.length;

    this.list = featuresOf(data);
    if (this.list.length !== before) this.values = undefined;
    // A new feature count needs new textures: the layer is created again at its place
    if (this.list.length !== before) this.recreate();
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
    this.map.engine.setFeatureValues(this.id, values ?? new Float32Array(this.list.length).fill(Number.NaN));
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
    const mask = new Uint8Array(this.list.length).fill(255);
    const now = this.map.clock.time;

    if (filter)
      this.list.forEach((f, i) => {
        if (!passes(filter, f.properties, i)) mask[i] = 0;
      });
    if (time) {
      const known = this.#spans;
      const spans =
        known && known.list === this.list && known.time === time
          ? known.spans
          : spansOf(
              this.list.map((f) => f.properties),
              time,
            );

      this.#spans = { list: this.list, time, spans };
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
  /** @internal Layer-specific settings (dashes, alignment) */
  protected abstract applyExtra(engine: Engine, id: number): void;

  /** @internal */
  protected applyStyle(engine: Engine, id: number): void {
    const out = new Float32Array(this.list.length * FLOATS);

    this.list.forEach((f, i) => {
      const [color, second, size, size2] = this.featureStyle(f.properties, i);
      const o = i * FLOATS;

      out.set(parseColor(color), o + STYLE.color);
      out.set(parseColor(second), o + STYLE.second);
      out.set(stops(size), o + STYLE.size);
      out.set(stops(size2), o + STYLE.size2);
    });
    engine.setFeatureStyle(id, out);
    this.sendMask(engine, id);

    const { ramp, opacity, minZoom, maxZoom, visible } = this.style;
    const r = ramp && rampTexels(ramp);

    engine.setFeatureRamp(id, r?.rgba, r?.min ?? 0, r?.max ?? 1);
    engine.setFeatureLayer(id, Float32Array.from(stops(opacity)), minZoom, maxZoom, visible);
    this.applyExtra(engine, id);
  }
}

export class LineLayer<P = Properties> extends FeatureLayer<P, LineStyle<P>> {
  /** @internal `altitudeReference`: lines in space (`LineOptions`) */
  constructor(
    map: LayerHost,
    data: FeatureData<P>,
    style: LineStyle<P>,
    private readonly altitudeReference?: 'ground' | 'sea',
  ) {
    super(map, data, style);
  }

  /** @internal */
  protected add(engine: Engine): number {
    const g = lineGeometry(this.list);
    const [heights, sea] = this.inSpace(g.heights);

    return engine.addLines(g.points, g.start, g.feature, this.list.length, heights, sea);
  }

  /** @internal */
  protected upload(engine: Engine, id: number): void {
    const g = lineGeometry(this.list);
    const [heights, sea] = this.inSpace(g.heights);

    engine.setLines(id, g.points, g.start, g.feature, heights, sea);
  }

  /** The points' heights for the engine and whether they are above the sea; none for lines on the ground */
  private inSpace(heights: Float64Array): [Float64Array | undefined, boolean] {
    return this.altitudeReference ? [heights, this.altitudeReference === 'sea'] : [undefined, false];
  }

  protected featureStyle(properties: P, index: number): [string, string, Size, Size] {
    const { color, width } = this.style;

    return [evaluate(color, properties, index), '#000', evaluate(width, properties, index), 0];
  }

  /** @internal */
  protected applyExtra(engine: Engine, id: number): void {
    const [dash, gap] = this.style.dash ?? [0, 0];

    engine.setLineDash(id, dash, gap);
  }
}

export class CircleLayer<P = Properties> extends FeatureLayer<P, CircleStyle<P>> {
  /** @internal */
  protected add(engine: Engine): number {
    const g = pointGeometry(this.list);

    return engine.addCircles(g.points, g.feature, this.list.length);
  }

  /** @internal */
  protected upload(engine: Engine, id: number): void {
    const g = pointGeometry(this.list);

    engine.setCircles(id, g.points, g.feature);
  }

  protected featureStyle(properties: P, index: number): [string, string, Size, Size] {
    const { color, strokeColor, radius, strokeWidth } = this.style;

    return [
      evaluate(color, properties, index),
      evaluate(strokeColor, properties, index),
      evaluate(radius, properties, index),
      evaluate(strokeWidth, properties, index),
    ];
  }

  /** @internal */
  protected applyExtra(engine: Engine, id: number): void {
    engine.setCircleAlignment(id, this.style.alignment === 'map');
  }
}

export class FillLayer<P = Properties> extends FeatureLayer<P, FillStyle<P>> {
  /** @internal */
  protected add(engine: Engine): number {
    const g = polygonGeometry(this.list);

    return engine.addFills(g.points, g.ringStart, g.polygonStart, g.feature, this.list.length);
  }

  /** @internal */
  protected upload(engine: Engine, id: number): void {
    const g = polygonGeometry(this.list);

    engine.setFills(id, g.points, g.ringStart, g.polygonStart, g.feature);
  }

  protected featureStyle(properties: P, index: number): [string, string, Size, Size] {
    return [evaluate(this.style.color, properties, index), '#000', 0, 0];
  }

  protected applyExtra(): void {}
}

export const lineStyle = <P>(options: LineOptions<P>): LineStyle<P> => {
  const { data: _, before: __, ...rest } = options;

  return { ...FEATURE_DEFAULTS, color: '#000', width: 1, dash: undefined, ...rest };
};

export const circleStyle = <P>(options: CircleOptions<P>): CircleStyle<P> => {
  const { data: _, before: __, ...rest } = options;

  return {
    ...FEATURE_DEFAULTS,
    color: '#000',
    radius: 5,
    strokeColor: '#fff',
    strokeWidth: 0,
    alignment: 'viewport',
    ...rest,
  };
};

export const fillStyle = <P>(options: FillOptions<P>): FillStyle<P> => {
  const { data: _, before: __, ...rest } = options;

  return { ...FEATURE_DEFAULTS, color: '#000', ...rest };
};

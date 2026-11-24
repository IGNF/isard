// Made by `bun run api` from the Rust declarations (scripts/build/api.json): not to edit
/** The feature layers declared in Rust: their styles and options, their defaults, their layers */

import type { FeatureTime, LayerHost, Placement } from '../types.ts';
import type { Ramp } from '../util/color.ts';
import type { Properties } from '../util/geojson.ts';
import type { Engine } from '../wasm/isard_webgpu.js';
import {
  convertValue,
  engineArrays,
  evaluate,
  FeatureLayer,
  type FeatureLayerData,
  type FeatureLayerRows,
  type Filter,
  perFeature,
  rowsOf,
  type Size,
  type Styled,
} from './features.ts';

/** What every feature layer's style starts from */
export interface FeatureLayerStyle<P = Properties> {
  /** Layer opacity, 0 to 1, or zoom stops (a layer fading in past a zoom) (default 1) */
  opacity: Size;
  /** Zooms the layer shows in: from `minZoom` (included) to `maxZoom` (excluded) */
  minZoom: number;
  /** The zoom the layer stops showing at (excluded) */
  maxZoom: number;
  /** Whether the layer shows at all */
  visible: boolean;
  /** Features drawn; the others hidden (default all) */
  filter: Filter<P> | undefined;
  /** The features shown at the map's time only, by the dates of their properties (default all, whatever the time) */
  time: FeatureTime | undefined;
  /** Colors of the values given by `setValues`: a feature with a value takes its color here, the others keep theirs */
  ramp: Ramp | undefined;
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

/** A circle layer's style */
export interface CircleStyle<P = Properties> extends FeatureLayerStyle<P> {
  /** CSS color (default `#000`) */
  color: Styled<string, P>;
  /** CSS pixels (default 5) */
  radius: Styled<Size, P>;
  /** The stroke's CSS color (default `#fff`) */
  strokeColor: Styled<string, P>;
  /** CSS pixels (default 0) */
  strokeWidth: Styled<Size, P>;
  /** `'viewport'` (default): discs facing the screen; `'map'`: lying on the ground (MapLibre's
   * `circle-pitch-alignment`) */
  alignment: 'viewport' | 'map';
}

/** Discs from GeoJSON points, styled per feature */
export interface CircleOptions<P = Properties> extends Partial<CircleStyle<P>>, Placement {
  /** Point and MultiPoint features, or a GeoArrow table of them (`geoarrow.point`, `.multipoint`, `.wkb`) */
  data: FeatureLayerData<P>;
}

/** A fill layer's style */
export interface FillStyle<P = Properties> extends FeatureLayerStyle<P> {
  /** CSS color (default `#000`) */
  color: Styled<string, P>;
}

/** Filled polygons from GeoJSON (holes included), styled per feature; over the relief they lie on the ground */
export interface FillOptions<P = Properties> extends Partial<FillStyle<P>>, Placement {
  /** Polygon and MultiPolygon features, or a GeoArrow table of them (`geoarrow.polygon`, `.multipolygon`, `.wkb`) */
  data: FeatureLayerData<P>;
}

/** A line layer's style */
export interface LineStyle<P = Properties> extends FeatureLayerStyle<P> {
  /** CSS color: `#rgb`, `#rrggbb`, `#rrggbbaa`, `rgb()`, `rgba()` (default `#000`) */
  color: Styled<string, P>;
  /** CSS pixels (default 1) */
  width: Styled<Size, P>;
  /** Dash and gap, in line widths (MapLibre's `line-dasharray`); undefined: solid */
  dash: [dash: number, gap: number] | undefined;
}

/** Lines from GeoJSON (line strings, and polygon outlines), styled per feature */
export interface LineOptions<P = Properties> extends Partial<LineStyle<P>>, Placement {
  /** LineString and MultiLineString features, the rings of Polygon and MultiPolygon features drawn as lines; or a
   * GeoArrow table of them (`geoarrow.linestring`, `.multilinestring`, `.polygon`, `.multipolygon`, `.wkb`) */
  data: FeatureLayerData<P>;
  /** Lines in space: each point at its third coordinate, metres above the ground (`'ground'`) or above the sea
   * (`'sea'`; a point without one at 0), hidden by what stands in front of it (a measure from a roof to the street, a
   * flight path, a cable). Without it, the lines lie on the ground (their third coordinates left out) */
  altitudeReference?: 'ground' | 'sea' | undefined;
}

/** CircleOptions as the layer's style: its defaults, then the options given */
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

/** FillOptions as the layer's style: its defaults, then the options given */
export const fillStyle = <P>(options: FillOptions<P>): FillStyle<P> => {
  const { data: _, before: __, ...rest } = options;

  return { ...FEATURE_DEFAULTS, color: '#000', ...rest };
};

/** LineOptions as the layer's style: its defaults, then the options given */
export const lineStyle = <P>(options: LineOptions<P>): LineStyle<P> => {
  const { data: _, before: __, ...rest } = options;

  return { ...FEATURE_DEFAULTS, color: '#000', width: 1, dash: undefined, ...rest };
};

/** Discs from GeoJSON points, styled per feature */
export class CircleLayer<P = Properties> extends FeatureLayer<P, CircleStyle<P>> {
  /** @internal */
  protected read(data: FeatureLayerData<P>): FeatureLayerRows<P> {
    return rowsOf(data, 'points');
  }

  /** @internal */
  protected add(engine: Engine): number {
    const a = engineArrays.points(this.rows);

    return engine.addCircles(a.points, a.feature, this.rows.length);
  }

  /** @internal */
  protected upload(engine: Engine, id: number): void {
    const a = engineArrays.points(this.rows);

    engine.setCircles(id, a.points, a.feature);
  }

  protected featureStyle(properties: P, index: number): [string, string, Size, Size] {
    const { color, radius, strokeColor, strokeWidth } = this.style;

    return [
      evaluate(color, properties, index),
      evaluate(strokeColor, properties, index),
      evaluate(radius, properties, index),
      evaluate(strokeWidth, properties, index),
    ];
  }

  protected styledPerFeature(): boolean {
    const { color, radius, strokeColor, strokeWidth } = this.style;

    return perFeature(color, radius, strokeColor, strokeWidth);
  }

  /** @internal */
  protected applyExtra(engine: Engine, id: number): void {
    engine.setCircleAlignment(id, this.style.alignment === 'map');
  }
}

/** Filled polygons from GeoJSON (holes included), styled per feature; over the relief they lie on the ground */
export class FillLayer<P = Properties> extends FeatureLayer<P, FillStyle<P>> {
  /** @internal */
  protected read(data: FeatureLayerData<P>): FeatureLayerRows<P> {
    return rowsOf(data, 'polygons');
  }

  /** @internal */
  protected add(engine: Engine): number {
    const a = engineArrays.polygons(this.rows);

    return engine.addFills(a.points, a.ringStart, a.polygonStart, a.feature, this.rows.length);
  }

  /** @internal */
  protected upload(engine: Engine, id: number): void {
    const a = engineArrays.polygons(this.rows);

    engine.setFills(id, a.points, a.ringStart, a.polygonStart, a.feature);
  }

  protected featureStyle(properties: P, index: number): [string, string, Size, Size] {
    const { color } = this.style;

    return [evaluate(color, properties, index), '#000', 0, 0];
  }

  protected styledPerFeature(): boolean {
    const { color } = this.style;

    return perFeature(color);
  }

  protected applyExtra(): void {}
}

/** Lines from GeoJSON (line strings, and polygon outlines), styled per feature */
export class LineLayer<P = Properties> extends FeatureLayer<P, LineStyle<P>> {
  /** @internal `altitudeReference`: LineOptions's */
  constructor(
    map: LayerHost,
    data: FeatureLayerData<P>,
    style: LineStyle<P>,
    private readonly options: { altitudeReference?: 'ground' | 'sea' | undefined } = {},
  ) {
    super(map, data, style);
  }

  /** @internal */
  protected read(data: FeatureLayerData<P>): FeatureLayerRows<P> {
    return rowsOf(data, 'lines');
  }

  /** @internal */
  protected add(engine: Engine): number {
    const a = engineArrays.lines(this.rows, this.options);

    return engine.addLines(a.points, a.start, a.feature, this.rows.length, a.heights, a.sea);
  }

  /** @internal */
  protected upload(engine: Engine, id: number): void {
    const a = engineArrays.lines(this.rows, this.options);

    engine.setLines(id, a.points, a.start, a.feature, a.heights, a.sea);
  }

  protected featureStyle(properties: P, index: number): [string, string, Size, Size] {
    const { color, width } = this.style;

    return [evaluate(color, properties, index), '#000', evaluate(width, properties, index), 0];
  }

  protected styledPerFeature(): boolean {
    const { color, width } = this.style;

    return perFeature(color, width);
  }

  /** @internal */
  protected applyExtra(engine: Engine, id: number): void {
    engine.setLineDash(id, ...convertValue.dash(this.style.dash));
  }
}

/** The declared feature layers' types */
export type FeatureLayerType = 'circles' | 'fills' | 'lines';

/** The declared feature layers' descriptions (`map.add`'s `{ type, …options }`) */
export type FeatureLayerSpec<P = Properties> =
  | ({ type: 'circles' } & CircleOptions<P>)
  | ({ type: 'fills' } & FillOptions<P>)
  | ({ type: 'lines' } & LineOptions<P>);

/** The handle of a declared feature layer, by its type */
export interface FeatureLayerHandles<P = Properties> {
  circles: CircleLayer<P>;
  fills: FillLayer<P>;
  lines: LineLayer<P>;
}

/** @internal The keys `setStyle` takes, by type: all of them but the data */
export const FEATURE_LAYER_STYLE_KEYS: Record<FeatureLayerType, 'all'> = {
  circles: 'all',
  fills: 'all',
  lines: 'all',
};

/** @internal The keys a layer takes at its creation only, by type: a change makes it anew */
export const FEATURE_LAYER_CREATION_KEYS: Partial<Record<FeatureLayerType, ReadonlySet<string>>> = {
  lines: new Set(['altitudeReference']),
};

/** @internal The keys a layer takes by a method of its own, by type (the feature layers' `setData`, `setFilter`,
 * `setValues`) */
export const FEATURE_LAYER_OWN_SETTERS: Record<FeatureLayerType, ReadonlySet<string>> = {
  circles: new Set(['data', 'filter', 'values']),
  fills: new Set(['data', 'filter', 'values']),
  lines: new Set(['data', 'filter', 'values']),
};

const FEATURE_LAYER_TYPES: ReadonlySet<string> = new Set<FeatureLayerType>(['circles', 'fills', 'lines']);

/** @internal Whether a description is a declared feature layer's */
export const isFeatureLayerSpec = <P>(spec: { type: string }): spec is FeatureLayerSpec<P> =>
  FEATURE_LAYER_TYPES.has(spec.type);

/** The map these layers are added to: its methods of the declared layers */
interface FeatureLayerMap {
  addCircles<P>(options: CircleOptions<P>): CircleLayer<P>;
  addFills<P>(options: FillOptions<P>): FillLayer<P>;
  addLines<P>(options: LineOptions<P>): LineLayer<P>;
}

/** @internal Adds a declared feature layer by its description */
export const addFeatureLayer = <P>(
  map: FeatureLayerMap,
  spec: FeatureLayerSpec<P>,
): FeatureLayerHandles<P>[FeatureLayerType] => {
  switch (spec.type) {
    case 'circles':
      return map.addCircles<P>(spec);
    case 'fills':
      return map.addFills<P>(spec);
    case 'lines':
      return map.addLines<P>(spec);
  }
};

/**
 * Volumes between a floor and a ceiling (#265): airspace and safety areas, corridors, range rings. Polygons as they
 * are, points as circles of a `radius`, lines as corridors of a `width`, each between its feature's floor and ceiling
 * (metres above the ground or the sea; flight levels through `flightLevel`), drawn translucent, hidden by the relief
 * where it stands before them, picked; a point or a track tested against them (`at`, `along`).
 */

import { type GeoJsonRows, geoJsonRows, geometries } from '../data/columns.ts';
import { FEATURE_DEFAULTS, FeatureLayer, type FeatureLayerStyle } from '../data/features.api.ts';
import {
  type Feature,
  type FeatureData,
  featuresOf,
  type Position,
  type Properties,
  type Styled,
} from '../data/features.ts';
import { loadedEngine } from '../engine-loader.ts';
import { evaluate, passes } from '../style/feature-values.ts';
import type { LayerHost, LonLat, Placement } from '../types.ts';
import type { Engine } from '../wasm/isard_webgpu.js';

/** What a height is measured from: the ground under it (the relief), or the sea (the ellipsoid; a flight level) */
export type AltitudeReference = 'ground' | 'sea';

export interface VolumeStyle<P = Properties> extends FeatureLayerStyle<P> {
  /** CSS color of its walls and caps (default `#1c7ed6`), translucent through `opacity` */
  color: Styled<string, P>;
  /** Metres of its floor above `floorReference` (default 0) */
  floor: Styled<number, P>;
  /** Metres of its ceiling above `ceilingReference` (default 1000) */
  ceiling: Styled<number, P>;
  /** Default `'ground'`: a floor at 0 stands on the relief (SFC) */
  floorReference: Styled<AltitudeReference, P>;
  /** Default `'sea'` */
  ceilingReference: Styled<AltitudeReference, P>;
  /** A point's circle, metres (default 1000) */
  radius: Styled<number, P>;
  /** A line's corridor, metres across (default 1000) */
  width: Styled<number, P>;
  /** CSS color of the floor's and ceiling's edges along the walls (default the feature's color) */
  outlineColor: Styled<string, P> | undefined;
  /** CSS pixels (default 1.5; 0: none) */
  outlineWidth: Styled<number, P>;
}

export interface VolumeOptions<P = Properties> extends Partial<VolumeStyle<P>>, Placement {
  /** Polygon and MultiPolygon features as they are, Point and MultiPoint ones as circles of `radius`, LineString and
   * MultiLineString ones as corridors of `width` */
  data: FeatureData<P>;
}

/** A stretch of a track inside a volume (`VolumeLayer.along`): the feature, the track's first and last points in it */
export interface VolumeStretch {
  feature: number;
  from: number;
  to: number;
}

/** Metres above the sea of a flight level (`flightLevel(95)`: FL 95, 9500 ft, 2895.6 m): its pressure altitude, the
 * standard atmosphere's, which the actual altitude departs from with the day's pressure and temperature */
export const flightLevel = (level: number): number => level * 30.48;

/** Points of a circle (`isard_layers::city::volumes::shapes::CIRCLE_POINTS`) */
const CIRCLE = 72;

/** Longitude and latitude pairs as positions */
const positions = (numbers: Float64Array): Position[] =>
  Array.from({ length: numbers.length / 2 }, (_, i) => [numbers[2 * i] ?? 0, numbers[2 * i + 1] ?? 0]);

/** A closed ring of `points` points round `center` at `radius` metres, the first one north of it, on the sphere
 * (`isard_layers::city::volumes::shapes::circle`) */
export const circleRing = ([lon, lat]: LonLat, radius: number, points = CIRCLE): Position[] =>
  positions(loadedEngine().circleRing(lon, lat, radius, points));

/** The features' geometry as the engine takes it (`addVolumes`), in longitudes and latitudes: their polygons, their
 * points and lines (made circles and corridors there), and per feature its circles' radius and its corridors' width */
const volumeArrays = <P>(features: readonly Feature<P>[], style: VolumeStyle<P>) => {
  const polygons: number[] = [];
  const ringStart = [0];
  const polygonStart = [0];
  const polygonFeature: number[] = [];
  const points: number[] = [];
  const pointFeature: number[] = [];
  const lines: number[] = [];
  const lineStart = [0];
  const lineFeature: number[] = [];
  const addPolygon = (rings: Position[][], feature: number) => {
    rings.forEach((ring) => {
      ring.forEach(([x = 0, y = 0]) => {
        polygons.push(x, y);
      });
      ringStart.push(polygons.length / 2);
    });
    polygonStart.push(ringStart.length - 1);
    polygonFeature.push(feature);
  };
  const addPoint = ([x = 0, y = 0]: Position, feature: number) => {
    points.push(x, y);
    pointFeature.push(feature);
  };
  const addLine = (line: Position[], feature: number) => {
    line.forEach(([x = 0, y = 0]) => {
      lines.push(x, y);
    });
    lineStart.push(lines.length / 2);
    lineFeature.push(feature);
  };

  features.forEach((feature, f) => {
    [...geometries(feature.geometry)].forEach((g) => {
      if (!('coordinates' in g)) return;

      // A part of a multi-geometry made as one of its own
      const parts: unknown[] = g.type.startsWith('Multi') ? g.coordinates : [g.coordinates];

      parts.forEach((part) => {
        if (g.type.endsWith('Polygon')) addPolygon(part as Position[][], f);
        else if (g.type.endsWith('Point')) addPoint(part as Position, f);
        else if (g.type.endsWith('LineString')) addLine(part as Position[], f);
      });
    });
  });

  return [
    Float64Array.from(polygons),
    Uint32Array.from(ringStart),
    Uint32Array.from(polygonStart),
    Uint32Array.from(polygonFeature),
    Float64Array.from(points),
    Uint32Array.from(pointFeature),
    Float64Array.from(lines),
    Uint32Array.from(lineStart),
    Uint32Array.from(lineFeature),
    Float64Array.from(features, (f, i) => evaluate(style.radius, f.properties, i)),
    Float64Array.from(features, (f, i) => evaluate(style.width, f.properties, i)),
  ] as const;
};

/** Rings round a point (`center`) at `radii` metres, and a label at the north of each (`"5 km"`, or `label`'s): range
 * rings, for `addLines` and `addSymbols`; as volumes, the points with a `radius` */
export const rangeRings = (
  center: LonLat,
  radii: readonly number[],
  label: (radius: number) => string = (r) => (r >= 1000 ? `${r / 1000} km` : `${r} m`),
): {
  rings: { type: 'FeatureCollection'; features: Feature<{ radius: number; label: string }>[] };
  labels: { type: 'FeatureCollection'; features: Feature<{ radius: number; label: string }>[] };
} => ({
  rings: {
    type: 'FeatureCollection',
    features: radii.map((radius) => ({
      type: 'Feature',
      geometry: { type: 'LineString', coordinates: circleRing(center, radius) },
      properties: { radius, label: label(radius) },
    })),
  },
  labels: {
    type: 'FeatureCollection',
    features: radii.map((radius) => ({
      type: 'Feature',
      geometry: { type: 'Point', coordinates: circleRing(center, radius, 1)[0] ?? [...center] },
      properties: { radius, label: label(radius) },
    })),
  },
});

/** Volumes between a floor and a ceiling (see `VolumeOptions`): their shapes made and tested by the engine */
export class VolumeLayer<P = Properties> extends FeatureLayer<P, VolumeStyle<P>, FeatureData<P>, GeoJsonRows<P>> {
  /** @internal `ground`: the relief's altitude at a point, which heights above the ground stand on */
  constructor(
    map: LayerHost,
    data: FeatureData<P>,
    style: VolumeStyle<P>,
    private readonly ground: (lonLat: LonLat) => number | undefined,
  ) {
    super(map, data, style);
  }

  /** @internal */
  protected read(data: FeatureData<P>): GeoJsonRows<P> {
    return geoJsonRows(featuresOf(data));
  }

  /** @internal */
  protected add(engine: Engine): number {
    return engine.addVolumes(...volumeArrays(this.rows.features, this.style), this.rows.length);
  }

  /** @internal */
  protected upload(engine: Engine, id: number): void {
    engine.setVolumes(id, ...volumeArrays(this.rows.features, this.style));
  }

  setStyle(style: Partial<VolumeStyle<P>>): void {
    const reshaped = 'radius' in style || 'width' in style;

    super.setStyle(style);
    if (reshaped) {
      this.upload(this.map.engine, this.id);
      this.map.requestRender();
    }
  }

  /** @internal */
  protected readonly kind = 'volumes';

  /** The floors and ceilings: per feature, its heights and whether each is above the sea */
  private heights(): Float32Array {
    const { floor, ceiling, floorReference, ceilingReference } = this.style;

    return Float32Array.from(
      this.rows.features.flatMap((f, i) => [
        evaluate(floor, f.properties, i),
        evaluate(ceiling, f.properties, i),
        evaluate(floorReference, f.properties, i) === 'sea' ? 1 : 0,
        evaluate(ceilingReference, f.properties, i) === 'sea' ? 1 : 0,
      ]),
    );
  }

  /** @internal */
  protected applyExtra(engine: Engine, id: number): void {
    engine.setVolumeHeights(id, this.heights());
  }

  /** A track's points (`[lon, lat, altitude]`, metres above the sea) as the engine tests them: the points, the
   * relief's altitude under each, the features the filter shows (one byte each; empty: all) */
  private track(points: readonly Position[]): [Float64Array, Float64Array, Uint8Array] {
    const { filter } = this.style;

    return [
      Float64Array.from(points.flatMap(([lon = 0, lat = 0, altitude = 0]) => [lon, lat, altitude])),
      Float64Array.from(points, ([lon = 0, lat = 0]) => this.ground([lon, lat]) ?? 0),
      filter
        ? Uint8Array.from(this.rows.features, (f, i) => (passes(filter, f.properties, i) ? 1 : 0))
        : new Uint8Array(),
    ];
  }

  /** The features whose volumes hold a point `[lon, lat, altitude]` (metres above the sea), shown by the filter; a
   * height above the ground is measured from the relief as the map has it there (0 where it has none) */
  at(point: Position): number[] {
    if (this.id < 0) return [];

    // The engine's answer: the number of features holding the point, then them
    return [...this.map.engine.volumesAt(this.id, ...this.track([point]))].slice(1);
  }

  /** The stretches of a track (`[lon, lat, altitude]` points, metres above the sea) inside each volume, in the order
   * they start: its points tested one by one (`at`) */
  along(track: readonly Position[]): VolumeStretch[] {
    if (this.id < 0) return [];

    const found = this.map.engine.volumeStretches(this.id, ...this.track(track));

    return Array.from({ length: found.length / 3 }, (_, i) => ({
      feature: found[3 * i] ?? 0,
      from: found[3 * i + 1] ?? 0,
      to: found[3 * i + 2] ?? 0,
    }));
  }
}

export const volumeStyle = <P>(options: VolumeOptions<P>): VolumeStyle<P> => {
  const { data: _, before: __, ...rest } = options;

  return {
    ...FEATURE_DEFAULTS,
    opacity: 0.35,
    color: '#1c7ed6',
    floor: 0,
    ceiling: 1000,
    floorReference: 'ground',
    ceilingReference: 'sea',
    radius: 1000,
    width: 1000,
    outlineColor: undefined,
    outlineWidth: 1.5,
    ...rest,
  };
};

/**
 * Volumes between a floor and a ceiling (#265): airspace and safety areas, corridors, range rings. Polygons as they
 * are, points as circles of a `radius`, lines as corridors of a `width`, each between its feature's floor and ceiling
 * (metres above the ground or the sea; flight levels through `flightLevel`), drawn translucent, hidden by the relief
 * where it stands before them, picked; a point or a track tested against them (`at`, `along`).
 */

import { type GeoJsonRows, geoJsonRows, geometries } from '../data/columns.ts';
import { FeatureLayer } from '../data/features.api.ts';
import {
  type Feature,
  type FeatureData,
  featuresOf,
  isExpression,
  type Position,
  type Properties,
  type Styled,
} from '../data/features.ts';
import { loadedEngine } from '../engine-loader.ts';
import type { GeoMap } from '../map.ts';
import { type StyleValues, styleValues } from '../style/values.ts';
import type { LonLat } from '../types.ts';
import type { Engine } from '../wasm/isard_webgpu.js';
import type { VolumeStyle } from './volumes.api.ts';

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

const propertiesOf = <P>(features: readonly Feature<P>[]): P[] => features.map((f) => f.properties);

/** Metres of feature `i`; not a number where an expression gives none (a property the feature does not have): the
 * engine makes no volume of it, where 0 would be one on the ground */
const metres = <P>(values: StyleValues<P>, value: Styled<number, P>, i: number): number => {
  const given = values.of(value, i);

  if (given !== null) return given;

  // A null the application gives itself, or its function: 0
  return isExpression(value) ? Number.NaN : 0;
};

/** The features' geometry as the engine takes it (`addVolumes`), in longitudes and latitudes: their polygons, their
 * points and lines (made circles and corridors there), and per feature its circles' radius and its corridors' width */
const volumeArrays = <P>(features: readonly Feature<P>[], { radius, width }: VolumeStyle<P>) => {
  const values = styleValues({ radius, width }, propertiesOf(features));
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
    Float64Array.from(features, (_, i) => metres(values, radius, i)),
    Float64Array.from(features, (_, i) => metres(values, width, i)),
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

/** What the volume layer keeps and sends to the engine: its features in longitudes and latitudes, their floors and
 * ceilings, a track's points with the relief under them; its public methods are the generated `VolumeLayer`'s
 * (`volumes.api.ts`) */
export abstract class VolumeLayerBase<P = Properties> extends FeatureLayer<
  P,
  VolumeStyle<P>,
  FeatureData<P>,
  GeoJsonRows<P>
> {
  /** The relief's altitude at a point, which heights above the ground stand on */
  readonly #ground: (lonLat: LonLat) => number | undefined;
  /** The circles' radius and the corridors' width the engine's shapes were made with */
  #shaped: Pick<VolumeStyle<P>, 'radius' | 'width'>;

  /** A filter expression's answer for each feature, and the style and features it was made of */
  #kept: { style: VolumeStyle<P>; rows: GeoJsonRows<P>; mask: Uint8Array } | undefined;

  /** @internal */
  constructor(map: GeoMap, data: FeatureData<P>, style: VolumeStyle<P>) {
    super(map, data, style);
    this.#ground = (lonLat) => map.elevationAt(lonLat);
    this.#shaped = { radius: style.radius, width: style.width };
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

  /** @internal Its style sent; a point's circle or a line's corridor changed: the shapes made again */
  protected override sendStyle(engine: Engine, id: number, style: VolumeStyle<P>): void {
    const { radius, width } = this.#shaped;

    this.#shaped = { radius: style.radius, width: style.width };
    if (style.radius !== radius || style.width !== width) this.upload(engine, id);
    super.sendStyle(engine, id, style);
  }

  /** @internal */
  protected readonly kind = 'volumes';

  /** The floors and ceilings: per feature, its heights and whether each is above the sea */
  private heights(): Float32Array {
    const { floor, ceiling, floorReference, ceilingReference } = this.style;
    const { features } = this.rows;
    const values = styleValues({ floor, ceiling, floorReference, ceilingReference }, propertiesOf(features));

    return Float32Array.from(
      features.flatMap((_, i) => [
        metres(values, floor, i),
        metres(values, ceiling, i),
        values.of(floorReference, i) === 'sea' ? 1 : 0,
        (values.of(ceilingReference, i) ?? 'sea') === 'sea' ? 1 : 0,
      ]),
    );
  }

  /** @internal */
  protected applyExtra(engine: Engine, id: number): void {
    engine.setVolumeHeights(id, this.heights());
  }

  /** The features the filter keeps, 1 or 0 each, empty without one. A function is asked each time, what it reads may
   * have changed; an expression once until the style or the features change (`at` follows the pointer) */
  private kept(): Uint8Array {
    const { style, rows } = this;
    const { filter } = style;

    if (!filter) return new Uint8Array();
    if (typeof filter === 'function')
      return Uint8Array.from(rows.features, (feature, i) => (filter(feature.properties, i) ? 1 : 0));
    if (this.#kept?.style !== style || this.#kept.rows !== rows) {
      const values = styleValues({}, propertiesOf(rows.features), filter);

      this.#kept = { style, rows, mask: Uint8Array.from(rows.features, (_, i) => (values.keeps(i) ? 1 : 0)) };
    }

    return this.#kept.mask;
  }

  /** A track's points (`[lon, lat, altitude]`, metres above the sea) as the engine tests them: the points, the
   * relief's altitude under each, the features the filter shows (one byte each; empty: all) */
  private track(points: readonly Position[]): [Float64Array, Float64Array, Uint8Array] {
    return [
      Float64Array.from(points.flatMap(([lon = 0, lat = 0, altitude = 0]) => [lon, lat, altitude])),
      Float64Array.from(points, ([lon = 0, lat = 0]) => this.#ground([lon, lat]) ?? 0),
      this.kept(),
    ];
  }

  /** @internal `at`: the engine's answer, the number of features holding the point, then them */
  protected holding(point: Position): number[] {
    if (this.id < 0) return [];

    return [...this.map.engine.volumesAt(this.id, ...this.track([point]))].slice(1);
  }

  /** @internal `along`: the engine's stretches, three numbers each */
  protected stretches(track: readonly Position[]): VolumeStretch[] {
    if (this.id < 0) return [];

    const found = this.map.engine.volumeStretches(this.id, ...this.track(track));

    return Array.from({ length: found.length / 3 }, (_, i) => ({
      feature: found[3 * i] ?? 0,
      from: found[3 * i + 1] ?? 0,
      to: found[3 * i + 2] ?? 0,
    }));
  }
}

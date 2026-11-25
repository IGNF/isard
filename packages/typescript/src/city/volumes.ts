/**
 * Volumes between a floor and a ceiling (#265): airspace and safety areas, corridors, range rings. Polygons as they
 * are, points as circles of a `radius`, lines as corridors of a `width`, each between its feature's floor and ceiling
 * (metres above the ground or the sea; flight levels through `flightLevel`), drawn translucent, hidden by the relief
 * where it stands before them, picked; a point or a track tested against them (`at`, `along`).
 */

import { type GeoJsonRows, geoJsonRows, geometries, perFeature } from '../data/columns.ts';
import { FEATURE_DEFAULTS, type FeatureLayerStyle } from '../data/features.api.ts';
import {
  evaluate,
  type Feature,
  type FeatureData,
  FeatureLayer,
  featuresOf,
  type Position,
  type Properties,
  passes,
  polygonGeometry,
  type Size,
  type Styled,
} from '../data/features.ts';
import type { LayerHost, LonLat, Placement } from '../types.ts';
import { RAD } from '../util/geo.ts';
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

/** Earth radius (metres) the circles and corridors are laid out with */
const RADIUS = 6_371_008.8;
/** Points of a circle */
const CIRCLE = 72;
/** Points of a corridor's round end */
const CAP = 12;

/** The point `distance` metres from `[lon, lat]` towards `bearing` (radians from north), on the sphere */
const destination = ([lon, lat]: LonLat, distance: number, bearing: number): Position => {
  const d = distance / RADIUS;
  const [φ, λ] = [lat * RAD, lon * RAD];
  const φ2 = Math.asin(Math.sin(φ) * Math.cos(d) + Math.cos(φ) * Math.sin(d) * Math.cos(bearing));
  const λ2 = λ + Math.atan2(Math.sin(bearing) * Math.sin(d) * Math.cos(φ), Math.cos(d) - Math.sin(φ) * Math.sin(φ2));

  return [λ2 / RAD, φ2 / RAD];
};

/** A closed ring of `CIRCLE` points round `center` at `radius` metres */
export const circleRing = (center: LonLat, radius: number, points = CIRCLE): Position[] => {
  const ring = Array.from({ length: points }, (_, i) => destination(center, radius, (2 * Math.PI * i) / points));

  return [...ring, ring[0] ?? [...center]];
};

/** A line's corridor `width` metres across: its sides offset and joined (mitered, a miter at most twice the half width),
 * its ends round; laid out in metres east and north of its first point */
const corridorRing = (line: Position[], width: number): Position[] => {
  const [first] = line;

  if (!first || line.length < 2) return first ? circleRing([first[0], first[1]], width / 2) : [];

  const k = Math.cos(first[1] * RAD) * RADIUS * RAD;
  const local = line.map(([lon, lat]) => [(lon - first[0]) * k, (lat - first[1]) * RADIUS * RAD] as const);
  const back = ([x, y]: readonly [number, number]): Position => [first[0] + x / k, first[1] + y / (RADIUS * RAD)];
  const half = width / 2;
  const direction = (a: readonly [number, number], b: readonly [number, number]) => {
    const [dx, dy] = [b[0] - a[0], b[1] - a[1]];
    const l = Math.hypot(dx, dy) || 1;

    return [dx / l, dy / l] as const;
  };
  // The points of one side (`s`: 1 on the left, -1 on the right), from the first point to the last
  const side = (s: number) =>
    local.map((p, i) => {
      const before = direction(local[Math.max(i - 1, 0)] ?? p, local[i === 0 ? 1 : i] ?? p);
      const after = direction(
        local[i === local.length - 1 ? i - 1 : i] ?? p,
        local[Math.min(i + 1, local.length - 1)] ?? p,
      );
      const [nx, ny] = [-(before[1] + after[1]), before[0] + after[0]];
      const n = Math.hypot(nx, ny) || 1;
      const cos = (nx * -before[1] + ny * before[0]) / n;
      const miter = half / Math.max(Math.abs(cos), 0.5);

      return back([p[0] + (s * nx * miter) / n, p[1] + (s * ny * miter) / n]);
    });
  // A round end at `p`, from the left side to the right, facing `[dx, dy]`
  const cap = (p: readonly [number, number], [dx, dy]: readonly [number, number]) =>
    Array.from({ length: CAP - 1 }, (_, i) => {
      const a = Math.PI / 2 - (Math.PI * (i + 1)) / CAP;
      const [c, s] = [Math.cos(a), Math.sin(a)];

      return back([p[0] + half * (dx * c - dy * s), p[1] + half * (dy * c + dx * s)]);
    });
  const last = local.at(-1) ?? [0, 0];
  const end = direction(local.at(-2) ?? last, last);
  const start = direction(local[1] ?? [0, 0], local[0] ?? [0, 0]);
  const left = side(1);
  const right = side(-1).reverse();
  const ring = [...left, ...cap(last, end), ...right, ...cap(local[0] ?? [0, 0], start)];

  return [...ring, ring[0] ?? first];
};

/** A feature's volumes as polygons (rings of positions): its polygons, its points' circles, its lines' corridors */
export const volumeShapes = <P>(feature: Feature<P>, style: VolumeStyle<P>, index: number): Position[][][] =>
  [...geometries(feature.geometry)].flatMap((g): Position[][][] => {
    const radius = () => Math.max(evaluate(style.radius, feature.properties, index), 0);
    const width = () => Math.max(evaluate(style.width, feature.properties, index), 0);

    switch (g.type) {
      case 'Polygon':
        return [g.coordinates];
      case 'MultiPolygon':
        return g.coordinates;
      case 'Point':
        return [[circleRing([g.coordinates[0], g.coordinates[1]], radius())]];
      case 'MultiPoint':
        return g.coordinates.map((p) => [circleRing([p[0], p[1]], radius())]);
      case 'LineString':
        return [[corridorRing(g.coordinates, width())]];
      case 'MultiLineString':
        return g.coordinates.map((l) => [corridorRing(l, width())]);
      default:
        return [];
    }
  });

/** Whether a ring holds a point (crossings, in degrees) */
const inRing = (ring: Position[], [x, y]: LonLat): boolean =>
  ring.reduce((inside, [ax = 0, ay = 0], i) => {
    const [bx = 0, by = 0] = ring[(i + 1) % ring.length] ?? [];

    return ay > y !== by > y && x < ((bx - ax) * (y - ay)) / (by - ay) + ax ? !inside : inside;
  }, false);

/** Whether polygons hold a point: in an outer ring, out of its holes */
const inShapes = (shapes: Position[][][], at: LonLat): boolean =>
  shapes.some(([outer, ...holes]) => outer !== undefined && inRing(outer, at) && !holes.some((h) => inRing(h, at)));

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
      geometry: { type: 'Point', coordinates: destination(center, radius, 0) },
      properties: { radius, label: label(radius) },
    })),
  },
});

/** Volumes between a floor and a ceiling (see `VolumeOptions`): the features' shapes kept to test points against */
export class VolumeLayer<P = Properties> extends FeatureLayer<P, VolumeStyle<P>, FeatureData<P>, GeoJsonRows<P>> {
  #shapes: Position[][][][] | undefined;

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

  /** Each feature's volumes as polygons, laid out again when the data or the style change */
  private shapes(): Position[][][][] {
    this.#shapes ??= this.rows.features.map((f, i) => volumeShapes(f, this.style, i));

    return this.#shapes;
  }

  /** The polygons the engine takes, one feature each */
  private geometry() {
    this.#shapes = undefined;

    return polygonGeometry(
      this.shapes().map((coordinates) => ({
        type: 'Feature',
        geometry: { type: 'MultiPolygon', coordinates },
        properties: {},
      })),
    );
  }

  /** @internal */
  protected add(engine: Engine): number {
    const g = this.geometry();

    return engine.addVolumes(g.points, g.ringStart, g.polygonStart, g.feature, this.rows.length);
  }

  /** @internal */
  protected upload(engine: Engine, id: number): void {
    const g = this.geometry();

    engine.setVolumes(id, g.points, g.ringStart, g.polygonStart, g.feature);
  }

  setStyle(style: Partial<VolumeStyle<P>>): void {
    const reshaped = 'radius' in style || 'width' in style;

    super.setStyle(style);
    if (reshaped) {
      this.upload(this.map.engine, this.id);
      this.map.requestRender();
    }
  }

  protected featureStyle(properties: P, index: number): [string, string, Size, Size] {
    const color = evaluate(this.style.color, properties, index);

    return [
      color,
      this.style.outlineColor === undefined ? color : evaluate(this.style.outlineColor, properties, index),
      evaluate(this.style.outlineWidth, properties, index),
      0,
    ];
  }

  protected styledPerFeature(): boolean {
    const { color, outlineColor, outlineWidth } = this.style;

    return perFeature(color, outlineColor, outlineWidth);
  }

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

  /** The features whose volumes hold a point `[lon, lat, altitude]` (metres above the sea), shown by the filter; a
   * height above the ground is measured from the relief as the map has it there (0 where it has none) */
  at([lon, lat, altitude = 0]: Position): number[] {
    const heights = this.heights();
    const at: LonLat = [lon, lat];
    const shapes = this.shapes();
    const { filter } = this.style;
    const ground = () => this.ground(at) ?? 0;

    return this.rows.features.flatMap((f, i) => {
      if ((filter && !passes(filter, f.properties, i)) || !inShapes(shapes[i] ?? [], at)) return [];

      const [floor = 0, ceiling = 0, floorSea = 0, ceilingSea = 0] = heights.subarray(4 * i, 4 * i + 4);
      const bottom = floor + (floorSea ? 0 : ground());
      const top = ceiling + (ceilingSea ? 0 : ground());

      return altitude >= bottom && altitude <= top ? [i] : [];
    });
  }

  /** The stretches of a track (`[lon, lat, altitude]` points, metres above the sea) inside each volume, in the order
   * they start: its points tested one by one (`at`) */
  along(track: readonly Position[]): VolumeStretch[] {
    const inside = track.map((p) => new Set(this.at(p)));
    const stretches: VolumeStretch[] = [];
    const open = new Map<number, VolumeStretch>();

    inside.forEach((features, i) => {
      features.forEach((feature) => {
        const current = open.get(feature);

        if (current && current.to === i - 1) current.to = i;
        else {
          const stretch = { feature, from: i, to: i };

          open.set(feature, stretch);
          stretches.push(stretch);
        }
      });
    });

    return stretches;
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

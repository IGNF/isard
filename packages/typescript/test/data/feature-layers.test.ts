/**
 * The feature layers characterized before they are ported to Rust (slice 17.0): for each case of
 * `tests/fixtures/feature-layers.json` (a layer, its GeoJSON, its style, the map's time, its values), what the layer
 * sends the engine (its geometry's arrays, the floats of each feature's style, its mask, its ramp, its layer-wide
 * style and settings) and its features read back, as GeoJSON and from its columns. Recorded from today's TypeScript
 * (`data/columns.ts`, `data/features.ts`); the Rust columns (17.1) and style (17.4) must give the same, an intended
 * difference written in the fixture's `stated`.
 *
 *   ISARD_RECORD_FEATURE_LAYERS=1 bun test test/data/feature-layers.test.ts    records the fixture again
 */
import { describe, expect, test } from 'bun:test';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { type GeometryKind, geometryOf, rowsGeometry } from '../../src/data/columns.ts';
import { type FeatureLayerRows, rowsOf } from '../../src/data/features.ts';
import { parseShapefile } from '../../src/data/shapefile.ts';
import { unzip } from '../../src/data/zip.ts';
import type { Feature, FeatureCollection } from '../../src/util/geojson.ts';
import { mapHarness } from '../shared/map-harness.ts';

const { create } = await mapHarness();

const PATH = join(import.meta.dir, '../../../../tests/fixtures/feature-layers.json');

type Kind = 'lines' | 'circles' | 'fills';

/** A case: a layer made from JSON options only (no style function: the Rust side cannot read one from a file) */
interface Case {
  name: string;
  about: string;
  layer: Kind;
  options: Record<string, unknown>;
  /** The map's time before the layer is added (ms since 1970) */
  time?: number;
  /** `setValues` after it is added, NaN as null */
  values?: (number | null)[];
}

interface Recorded extends Case {
  /** The last arguments of each engine call the layer made, by the call's name, typed arrays as lists */
  engine: Record<string, unknown[]>;
  /** `toGeoJson()`: the features as given, or reprojected to longitudes and latitudes */
  features: Feature[];
  /** Each feature's geometry made from the columns the engine was given (`geometryOf`) */
  fromColumns: Feature['geometry'][];
}

const point = (coordinates: number[], properties: Record<string, unknown> = {}): Feature => ({
  type: 'Feature',
  geometry: { type: 'Point', coordinates: coordinates as [number, number] },
  properties,
});

const square = (x: number, y: number, size: number): [number, number][] => [
  [x, y],
  [x + size, y],
  [x + size, y + size],
  [x, y + size],
  [x, y],
];

/** The communes of the Shapefile fixture, as today's reader gives them (real rings of the IGN's ADMIN EXPRESS) */
const communes = async (count: number): Promise<Feature[]> => {
  const zip = await Bun.file(join(import.meta.dir, 'fixtures/shapefile/admin-express-commune.zip')).arrayBuffer();
  const files = Object.fromEntries(unzip(zip).map((entry) => [entry.name.replace(/.*\./, ''), entry]));
  const bytes = async (extension: string) => (await files[extension]?.bytes())?.slice().buffer;
  const shp = await bytes('shp');

  if (!shp) throw new Error('no .shp in the fixture');

  const [dbf, prj, cpg] = await Promise.all([bytes('dbf'), bytes('prj'), bytes('cpg')]);
  const text = (buffer: ArrayBuffer) => new TextDecoder().decode(buffer);

  return parseShapefile({
    shp,
    ...(dbf && { dbf }),
    ...(prj && { prj: text(prj) }),
    ...(cpg && { cpg: text(cpg) }),
  }).features.slice(0, count);
};

/**
 * Whether two values read back through JSON are the same, numbers within a relative 1e-12 (the fixture's tightest
 * tolerance): the last bit of a projection differs between the libm of macOS and of Linux
 */
const sameWithin = (a: unknown, b: unknown): boolean => {
  if (typeof a === 'number' && typeof b === 'number') {
    return Math.abs(a - b) <= 1e-12 * Math.max(1, Math.abs(a), Math.abs(b));
  }
  if (Array.isArray(a) && Array.isArray(b)) return a.length === b.length && a.every((v, i) => sameWithin(v, b[i]));
  if (a && b && typeof a === 'object' && typeof b === 'object') {
    const keys = Object.keys(a);

    return (
      keys.length === Object.keys(b).length &&
      keys.every((key) => sameWithin((a as Record<string, unknown>)[key], (b as Record<string, unknown>)[key]))
    );
  }

  return a === b;
};

const CASES = async (): Promise<Case[]> => [
  {
    name: 'circles-points',
    about: 'Point, MultiPoint, a Point with a height, no geometry, a collection of a point and a line; constant style',
    layer: 'circles',
    options: {
      data: {
        type: 'FeatureCollection',
        features: [
          point([2.35, 48.85], { name: 'Paris' }),
          {
            type: 'Feature',
            geometry: {
              type: 'MultiPoint',
              coordinates: [
                [4.83, 45.76],
                [5.37, 43.3],
              ],
            },
            properties: { name: 'Lyon, Marseille' },
          },
          point([-1.55, 47.22, 35], { name: 'Nantes', height: 35 }),
          { type: 'Feature', geometry: null, properties: { name: 'nowhere' } },
          {
            type: 'Feature',
            geometry: {
              type: 'GeometryCollection',
              geometries: [
                { type: 'Point', coordinates: [7.75, 48.58] },
                {
                  type: 'LineString',
                  coordinates: [
                    [7.75, 48.58],
                    [7.76, 48.59],
                  ],
                },
              ],
            },
            properties: { name: 'Strasbourg' },
          },
        ],
      },
      color: '#0057b8',
      radius: 6,
      strokeColor: '#fff',
      strokeWidth: 1.5,
    },
  },
  {
    name: 'circles-edges',
    about: 'the antimeridian, the poles past Mercator, five radius stops resampled to four, colors with alpha and hsl',
    layer: 'circles',
    options: {
      data: [
        point([180, 0]),
        point([-180, 0]),
        point([0, 85.0511287798]),
        point([0, -85.0511287798]),
        point([0, 89.9]),
        point([179.999999, -0.000001]),
      ],
      color: 'hsl(120, 100%, 25%)',
      strokeColor: '#ff000080',
      radius: [
        [0, 1],
        [4, 2],
        [8, 4],
        [12, 8],
        [16, 16],
      ],
      blur: 0.5,
      alignment: 'map',
    },
  },
  {
    name: 'circles-time',
    about: "features standing at the map's time by the dates of their properties: ISO texts, numbers, missing",
    layer: 'circles',
    time: Date.UTC(1950, 0, 1),
    options: {
      data: [
        point([2, 48], { built: '1900-01-01', demolished: '1960-01-01' }),
        point([2.1, 48], { built: '1955-06-01' }),
        point([2.2, 48], { demolished: '1940' }),
        point([2.3, 48], {}),
        point([2.4, 48], { built: Date.UTC(1949, 0, 1), demolished: Date.UTC(1951, 0, 1) }),
        point([2.5, 48], { built: 'not a date' }),
      ],
      time: { start: 'built', end: 'demolished' },
    },
  },
  {
    name: 'lines-mixed',
    about: "LineString, MultiLineString, a Polygon's rings drawn as lines, a Point left out; width stops, color match",
    layer: 'lines',
    options: {
      data: [
        {
          type: 'Feature',
          geometry: {
            type: 'LineString',
            coordinates: [
              [2.3, 48.8],
              [2.4, 48.9],
              [2.5, 48.85],
            ],
          },
          properties: { kind: 'river' },
        },
        {
          type: 'Feature',
          geometry: {
            type: 'MultiLineString',
            coordinates: [
              [
                [2.3, 48.7],
                [2.31, 48.71],
              ],
              [
                [2.32, 48.72],
                [2.33, 48.73],
              ],
            ],
          },
          properties: { kind: 'road' },
        },
        {
          type: 'Feature',
          geometry: { type: 'Polygon', coordinates: [square(2.2, 48.6, 0.1), square(2.22, 48.62, 0.02)] },
          properties: { kind: 'park' },
        },
        point([2.3, 48.8], { kind: 'river' }),
      ],
      color: ['match', ['get', 'kind'], 'river', '#36c', 'road', '#e8590c', '#999'],
      width: [
        [9, 0.5],
        [14, 2],
      ],
      dash: [3, 2],
    },
  },
  {
    name: 'lines-in-space',
    about: 'lines above the sea, the first without heights (0), the second with',
    layer: 'lines',
    options: {
      data: [
        {
          type: 'Feature',
          geometry: {
            type: 'LineString',
            coordinates: [
              [2.3, 48.8],
              [2.4, 48.9],
            ],
          },
          properties: {},
        },
        {
          type: 'Feature',
          geometry: {
            type: 'LineString',
            coordinates: [
              [2.3, 48.8, 1000],
              [2.6, 49, 3500],
            ],
          },
          properties: {},
        },
      ],
      altitudeReference: 'sea',
      color: '#fff',
      width: 3,
    },
  },
  {
    name: 'lines-on-ground-heights-dropped',
    about: 'lines with heights but no altitude reference: on the ground, their heights not sent',
    layer: 'lines',
    options: {
      data: [
        {
          type: 'Feature',
          geometry: {
            type: 'LineString',
            coordinates: [
              [2.3, 48.8, 10],
              [2.4, 48.9, 20],
            ],
          },
          properties: {},
        },
      ],
    },
  },
  {
    name: 'fills-holes',
    about:
      'a Polygon with a hole, a MultiPolygon, a LineString left out; color interpolated on a property, opacity stops, zooms',
    layer: 'fills',
    options: {
      data: [
        {
          type: 'Feature',
          geometry: { type: 'Polygon', coordinates: [square(2, 48, 1), square(2.25, 48.25, 0.5)] },
          properties: { population: 10_000 },
        },
        {
          type: 'Feature',
          geometry: {
            type: 'MultiPolygon',
            coordinates: [[square(4, 45, 0.5)], [square(5, 45, 0.5), square(5.1, 45.1, 0.1)]],
          },
          properties: { population: 150_000 },
        },
        {
          type: 'Feature',
          geometry: {
            type: 'LineString',
            coordinates: [
              [1, 1],
              [2, 2],
            ],
          },
          properties: { population: 0 },
        },
      ],
      color: ['interpolate', ['linear'], ['get', 'population'], 0, '#f7fbff', 150_000, '#08306b'],
      opacity: [
        [8, 0],
        [10, 0.6],
      ],
      minZoom: 6,
      maxZoom: 18,
    },
  },
  {
    name: 'fills-ramp-values',
    about: 'a ramp and a value per feature, one without (NaN: its own color); hidden layer',
    layer: 'fills',
    options: {
      data: [0, 1, 2].map((k) => ({
        type: 'Feature',
        geometry: { type: 'Polygon', coordinates: [square(k, 0, 0.5)] },
        properties: {},
      })),
      color: '#999',
      ramp: [
        [0, '#f7fbff'],
        [20_000, '#9ecae1'],
        [150_000, '#08306b'],
      ],
      visible: false,
    },
    values: [0, 60_000, null],
  },
  {
    name: 'fills-filter',
    about: 'a filter expression on a property, a feature without the property',
    layer: 'fills',
    options: {
      data: ['a', 'b', undefined].map((kind, k) => ({
        type: 'Feature',
        geometry: { type: 'Polygon', coordinates: [square(k, 10, 0.5)] },
        properties: kind === undefined ? {} : { kind },
      })),
      filter: ['==', ['get', 'kind'], 'a'],
    },
  },
  {
    name: 'fills-lambert93',
    about: "a collection in Lambert-93 (its legacy `crs` member, as a WFS's output in EPSG:2154)",
    layer: 'fills',
    options: {
      data: {
        type: 'FeatureCollection',
        crs: { type: 'name', properties: { name: 'urn:ogc:def:crs:EPSG::2154' } },
        features: [
          {
            type: 'Feature',
            geometry: {
              type: 'Polygon',
              coordinates: [
                [
                  [652_000, 6_862_000],
                  [653_000, 6_862_000],
                  [653_000, 6_863_000],
                  [652_000, 6_863_000],
                  [652_000, 6_862_000],
                ],
              ],
            },
            properties: { name: 'a square kilometre of Paris' },
          },
        ],
      },
    },
  },
  {
    name: 'fills-communes',
    about: "five communes of the IGN's ADMIN EXPRESS (the Shapefile fixture, as today's reader gives them)",
    layer: 'fills',
    options: {
      data: { type: 'FeatureCollection', features: await communes(5) },
      color: '#2f7fc4',
      opacity: 0.35,
    },
  },
];

/** A value as the fixture writes it: typed arrays as lists, NaN as null */
const written = (value: unknown): unknown => {
  if (ArrayBuffer.isView(value) && !(value instanceof DataView)) {
    return Array.from(value as unknown as ArrayLike<number>, (v) => (Number.isNaN(v) ? null : v));
  }
  if (typeof value === 'number' && Number.isNaN(value)) return null;

  return value;
};

const KIND: Record<Kind, GeometryKind> = { circles: 'points', lines: 'lines', fills: 'polygons' };

/** Adds the case's layer to a new map and reads back what it sent and what it holds */
const record = async (c: Case): Promise<Recorded> => {
  const { map, engine } = await create();

  if (c.time !== undefined) map.setTime(c.time);

  const from = engine.calls.length;
  const add = { circles: map.addCircles, lines: map.addLines, fills: map.addFills }[c.layer].bind(map);
  const layer = add(c.options as never);

  if (c.values) layer.setValues(Float32Array.from(c.values, (v) => v ?? Number.NaN));

  const calls: Record<string, unknown[]> = {};

  for (const [name, args] of engine.calls.slice(from)) calls[name] = args.map(written);

  const rows: FeatureLayerRows<unknown> = rowsOf(c.options.data as never, KIND[c.layer]);
  const geometry = rowsGeometry(rows, KIND[c.layer]);
  const collection: FeatureCollection = layer.toGeoJson() as FeatureCollection;

  return {
    ...c,
    engine: calls,
    features: collection.features,
    fromColumns: Array.from({ length: rows.length }, (_, i) => geometryOf(geometry, i)),
  };
};

interface Fixture {
  about: string;
  recorded: string;
  tolerance: { mercator: number; lonLat: number; style: number };
  stated: string[];
  cases: Recorded[];
}

describe('feature layers, characterized (tests/fixtures/feature-layers.json)', () => {
  test('each case sends the engine the same calls and reads back the same features', async () => {
    const cases = await CASES();
    const recorded = await Promise.all(cases.map(record));

    if (process.env.ISARD_RECORD_FEATURE_LAYERS) {
      const fixture: Fixture = {
        about:
          'The feature layers (lines, circles, fills) characterized before their port to Rust (slice 17): for each case, ' +
          'the last arguments of each engine call the layer made (its geometry in Mercator, 0 to 1, as `addLines`, ' +
          "`addCircles`, `addFills` take it; the 32 floats of each feature's style; its mask; its ramp; its layer-wide " +
          'style), its features as `toGeoJson` gives them and as its columns give them back. Lists of numbers are exact ' +
          'f64 (f32 for the style floats), NaN written as null.',
        recorded:
          'packages/typescript/test/data/feature-layers.test.ts (ISARD_RECORD_FEATURE_LAYERS=1), on data/columns.ts and ' +
          'data/features.ts of main 5d51c459',
        tolerance: { mercator: 1e-12, lonLat: 1e-9, style: 1e-6 },
        stated: [],
        cases: recorded,
      };

      writeFileSync(PATH, `${JSON.stringify(fixture, null, 2)}\n`);
    }

    const fixture = JSON.parse(readFileSync(PATH, 'utf8')) as Fixture;

    expect(fixture.cases.map((c) => c.name)).toEqual(cases.map((c) => c.name));
    // Through JSON, as the fixture holds them
    recorded.forEach((c, k) => {
      expect(sameWithin(JSON.parse(JSON.stringify(c)), fixture.cases[k])).toBe(true);
    });
  });
});

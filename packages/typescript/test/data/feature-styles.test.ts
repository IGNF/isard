/**
 * The feature layers' style characterized before it is ported to Rust (slice 17.4): for each case of
 * `tests/fixtures/feature-styles.json` (a layer, its features' properties, its style, the map's time, its values), what
 * the style became in the engine: the 32 floats of each feature (`expected.style`), the mask of the features drawn, the
 * ramp's texels and the layer-wide style. Recorded once from the TypeScript of `data/features.ts` (`applyStyle`,
 * `mask`, `stops`, `evaluate`, `passes`); `isard-layers`' test `feature_layers_style.rs` must give the same.
 *
 *   ISARD_RECORD_FEATURE_STYLES=1 bun test test/data/feature-styles.test.ts    records the fixture again
 */
import { describe, expect, test } from 'bun:test';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Feature, Geometry } from '../../src/util/geojson.ts';
import { mapHarness } from '../shared/map-harness.ts';

const { create } = await mapHarness();

const PATH = join(import.meta.dir, '../../../../tests/fixtures/feature-styles.json');

type Kind = 'lines' | 'circles' | 'fills' | 'extrusions';

/** The application's functions of a feature a case's style names (`{ "callback": name }`): the Rust side reads what
 * they gave for each feature, not the function */
const CALLBACKS: Record<string, (properties: Record<string, unknown>, index: number) => unknown> = {
  indexPlusOne: (_, index) => index + 1,
  colorOfName: (properties) => (properties.name === 'a' ? '#f00' : 'rgb(0, 128, 255)'),
  stopsOfIndex: (_, index) => [
    [0, index],
    [10, 2 * index],
  ],
  evenIndex: (_, index) => index % 2 === 0,
};

/** A case: a layer of features (their properties only matter) and its style, functions named in `CALLBACKS` */
interface Case {
  name: string;
  about: string;
  layer: Kind;
  properties: Record<string, unknown>[];
  style: Record<string, unknown>;
  /** The map's time before the layer is added (ms since 1970) */
  time?: number;
  /** `setValues` after it is added, NaN as null */
  values?: (number | null)[];
}

/** What the style became in the engine */
interface Expected {
  /** The 32 floats of each feature's style */
  style: number[];
  /** 255 for a feature drawn, 0 for one hidden by the filter or the map's time */
  mask: number[];
  /** The ramp's 256 RGBA texels and its value range; none without a ramp */
  ramp: { rgba: number[]; min: number; max: number } | null;
  /** The layer's opacity as four zooms then four values, its zooms, whether it shows */
  layer: { opacity: number[]; minZoom: number; maxZoom: number; visible: boolean };
}

interface Recorded extends Case {
  expected: Expected;
}

const square = (i: number): [number, number][] => {
  const x = 2 + i * 0.01;

  return [
    [x, 48],
    [x + 0.005, 48],
    [x + 0.005, 48.005],
    [x, 48.005],
    [x, 48],
  ];
};

/** A feature of the layer's kind at its own place */
const featureOf = (kind: Kind, properties: Record<string, unknown>, i: number): Feature => {
  const geometry: Geometry =
    kind === 'circles'
      ? { type: 'Point', coordinates: [2 + i * 0.01, 48] }
      : kind === 'lines'
        ? {
            type: 'LineString',
            coordinates: [
              [2 + i * 0.01, 48],
              [2.005 + i * 0.01, 48.005],
            ],
          }
        : { type: 'Polygon', coordinates: [square(i)] };

  return { type: 'Feature', geometry, properties };
};

const YEAR_2000 = Date.UTC(2000, 0, 1);

const CASES: Case[] = [
  {
    name: 'circles-constants',
    about: 'every value a constant: one feature evaluated, copied to the others',
    layer: 'circles',
    properties: [{}, {}, {}],
    style: { color: '#0057b8', radius: 6, strokeColor: '#fff', strokeWidth: 1.5 },
  },
  {
    name: 'lines-stops',
    about: 'zoom stops: two, four, six (resampled at four zooms over their range); opacity stops; zooms; hidden',
    layer: 'lines',
    properties: [{}, {}],
    style: {
      color: 'rgba(10, 20, 30, 0.5)',
      width: [
        [4, 1],
        [6, 2],
        [10, 6],
        [12, 8],
        [16, 20],
        [20, 40],
      ],
      opacity: [
        [5, 0],
        [8, 1],
      ],
      minZoom: 3,
      maxZoom: 18,
      visible: false,
    },
  },
  {
    name: 'circles-stops-short',
    about: 'stops of one and of three zooms, the last repeated',
    layer: 'circles',
    properties: [{}],
    style: {
      color: '#123',
      radius: [[10, 4]],
      strokeColor: '#00000080',
      strokeWidth: [
        [2, 1],
        [8, 3],
        [14, 5],
      ],
    },
  },
  {
    name: 'fills-colors',
    about:
      'CSS colors read from the properties: hex of 3, 4, 6, 8 digits, rgb, rgba, hsl, hsla, named, transparent, none, wrong',
    layer: 'fills',
    properties: [
      { c: '#f80' },
      { c: '#f808' },
      { c: '#ff8800' },
      { c: '#ff880080' },
      { c: 'rgb(255, 136, 0)' },
      { c: 'rgba(255, 136, 0, 0.25)' },
      { c: 'hsl(120, 50%, 50%)' },
      { c: 'hsla(240, 100%, 25%, 0.5)' },
      { c: 'teal' },
      { c: 'transparent' },
      {},
      { c: 'not a color' },
    ],
    style: { color: ['get', 'c'] },
  },
  {
    name: 'circles-expressions',
    about: 'match, interpolate, arithmetic, coalesce and a missing property, in colors and sizes',
    layer: 'circles',
    properties: [
      { kind: 'river', lanes: 2, w: 1 },
      { kind: 'road', lanes: 4 },
      { kind: 'path', lanes: 0, w: 3 },
      { lanes: '6' },
    ],
    style: {
      color: ['match', ['get', 'kind'], 'river', '#36c', 'road', 'hsl(0, 100%, 40%)', '#999'],
      radius: ['*', ['get', 'lanes'], 2],
      strokeColor: ['interpolate', ['linear'], ['get', 'lanes'], 0, '#000', 4, '#fff'],
      strokeWidth: ['coalesce', ['get', 'w'], 0.5],
    },
  },
  {
    name: 'lines-filter-expression',
    about: 'a filter expression: equality, membership, all and a missing property',
    layer: 'lines',
    properties: [{ kind: 'river', rank: 1 }, { kind: 'river', rank: 5 }, { kind: 'road', rank: 1 }, { rank: 2 }],
    style: {
      color: '#000',
      width: 2,
      filter: ['all', ['in', ['get', 'kind'], ['literal', ['river', 'canal']]], ['<', ['get', 'rank'], 3]],
    },
  },
  {
    name: 'fills-time',
    about: 'the features standing at the map’s time: years, milliseconds, dates in text, none, wrong; with a filter',
    layer: 'fills',
    properties: [
      { from: 1990, to: 2010 },
      { from: 2001 },
      { to: '1999-12-31' },
      { from: '2000-01-01T00:00:00Z', to: YEAR_2000 + 1 },
      { from: YEAR_2000 + 1 },
      { from: 'soon', to: 'later' },
      { from: '1980', hidden: true },
      {},
    ],
    style: {
      color: '#0a0',
      time: { start: 'from', end: 'to' },
      filter: ['!', ['has', 'hidden']],
    },
    time: YEAR_2000,
  },
  {
    name: 'fills-ramp',
    about: 'a ramp given out of order, values with NaN, translucent colors',
    layer: 'fills',
    properties: [{}, {}, {}, {}],
    style: {
      color: '#888',
      ramp: [
        [10, '#f00'],
        [0, 'rgba(0, 0, 255, 0.5)'],
        [5, '#0f0'],
      ],
    },
    values: [0, 2.5, null, 12],
  },
  {
    name: 'circles-callbacks',
    about: 'functions of the feature: a size, a color, zoom stops, a filter',
    layer: 'circles',
    properties: [{ name: 'a' }, { name: 'b' }, { name: 'c' }],
    style: {
      color: { callback: 'colorOfName' },
      radius: { callback: 'stopsOfIndex' },
      strokeColor: '#fff',
      strokeWidth: { callback: 'indexPlusOne' },
      filter: { callback: 'evenIndex' },
    },
  },
  {
    name: 'extrusions-expressions',
    about: 'a building layer: its color, height and base, from the properties and as stops',
    layer: 'extrusions',
    properties: [{ h: 12, use: 'house' }, { h: 40, use: 'office' }, { use: 'house' }],
    style: {
      color: ['match', ['get', 'use'], 'office', '#446', '#c96'],
      height: ['coalesce', ['get', 'h'], 6],
      base: 1,
      opacity: [
        [12, 0],
        [14, 1],
      ],
    },
  },
];

/** The style with its named callbacks put back as functions */
const withCallbacks = (style: Record<string, unknown>): Record<string, unknown> =>
  Object.fromEntries(
    Object.entries(style).map(([key, value]) => {
      const name =
        value !== null && typeof value === 'object' && 'callback' in value ? String(value.callback) : undefined;

      return [key, name === undefined ? value : CALLBACKS[name]];
    }),
  );

/** A value as the fixture writes it: typed arrays as lists, NaN as null */
const written = (value: unknown): unknown => {
  if (ArrayBuffer.isView(value) && !(value instanceof DataView)) {
    return Array.from(value as unknown as ArrayLike<number>, (v) => (Number.isNaN(v) ? null : v));
  }

  return value;
};

/** Adds the case's layer to a new map and reads back the last style calls it made */
const record = async (c: Case): Promise<Recorded> => {
  const { map, engine } = await create();

  if (c.time !== undefined) map.setTime(c.time);

  const from = engine.calls.length;
  const data = { type: 'FeatureCollection' as const, features: c.properties.map((p, i) => featureOf(c.layer, p, i)) };
  const options = { data, ...withCallbacks(c.style) } as never;
  const layer =
    c.layer === 'extrusions'
      ? map.addExtrusions(options)
      : { circles: map.addCircles, lines: map.addLines, fills: map.addFills }[c.layer].call(map, options);

  if (c.values) layer.setValues(Float32Array.from(c.values, (v) => v ?? Number.NaN));

  const last: Record<string, unknown[]> = {};

  for (const [name, args] of engine.calls.slice(from)) last[name] = args.map(written);

  const style = last.setFeatureStyle?.[1] as number[];
  const mask = last.setFeatureMask?.[1] as number[];
  const [, rgba, min, max] = last.setFeatureRamp ?? [];
  const [, opacity, minZoom, maxZoom, visible] = last.setFeatureLayer ?? [];

  return {
    ...c,
    expected: {
      style,
      mask,
      ramp: rgba ? { rgba: rgba as number[], min: min as number, max: max as number } : null,
      layer: {
        opacity: opacity as number[],
        minZoom: minZoom as number,
        maxZoom: maxZoom as number,
        visible: visible as boolean,
      },
    },
  };
};

interface Fixture {
  about: string;
  recorded: string;
  tolerance: { style: number };
  stated: string[];
  cases: Recorded[];
}

describe('feature styles, characterized (tests/fixtures/feature-styles.json)', () => {
  test('each case gives the same style, mask, ramp and layer style', async () => {
    const recorded = await Promise.all(CASES.map(record));

    if (process.env.ISARD_RECORD_FEATURE_STYLES) {
      const fixture: Fixture = {
        about:
          "The feature layers' style characterized before its port to Rust (slice 17.4): for each case, a layer's " +
          "features (their properties), its style (the application's functions named, see `CALLBACKS`), the map's " +
          "time and its values, and what the style became in the engine: the 32 floats of each feature's style (f32), " +
          'the mask (255 drawn, 0 hidden), the ramp (256 RGBA texels and its range) and the layer-wide style.',
        recorded:
          'packages/typescript/test/data/feature-styles.test.ts (ISARD_RECORD_FEATURE_STYLES=1), on data/features.ts ' +
          'and city/extrusions.ts before slice 17.4',
        tolerance: { style: 1e-6 },
        stated: [],
        cases: recorded,
      };

      writeFileSync(PATH, `${JSON.stringify(fixture, null, 2)}\n`);
    }

    const fixture = JSON.parse(readFileSync(PATH, 'utf8')) as Fixture;

    expect(fixture.cases.map((c) => c.name)).toEqual(CASES.map((c) => c.name));
    expect(JSON.parse(JSON.stringify(recorded))).toEqual(fixture.cases);
  });
});

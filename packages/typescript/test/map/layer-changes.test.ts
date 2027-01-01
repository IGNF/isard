/**
 * What a layer's description changing does, against `tests/fixtures/layer-changes.json`: for every type and every key a description may
 * give, the change `layerChange` finds when that key alone changes (or is given undefined) and the setters
 * `applyLayerChange` then calls on a layer of that type's class; and the engine's calls of `map.setSpec` going through a
 * few descriptions. An intended difference is written in the fixture's `stated`.
 *
 *   ISARD_RECORD_LAYER_CHANGES=1 bun test test/map/layer-changes.test.ts    records the fixture again
 */
import { describe, expect, test } from 'bun:test';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { applyLayerChange, type BoundLayerSpec, layerChange } from '../../src/bind/layers.ts';
import type { Layer } from '../../src/layers/layers.ts';
import { sameJson } from '../../src/util/same.ts';
import { mapHarness } from '../shared/map-harness.ts';

const { create } = await mapHarness();

const PATH = join(import.meta.dir, '../../../../tests/fixtures/layer-changes.json');

/** Each type's class, whose setters a change may call */
const CLASSES: Record<string, () => Promise<{ prototype: object }>> = {
  lines: async () => (await import('../../src/generated/data/features.ts')).LineLayer,
  circles: async () => (await import('../../src/generated/data/features.ts')).CircleLayer,
  fills: async () => (await import('../../src/generated/data/features.ts')).FillLayer,
  volumes: async () => (await import('../../src/generated/city/volumes.ts')).VolumeLayer,
  symbols: async () => (await import('../../src/generated/cartography/symbols.ts')).SymbolLayer,
  extrusions: async () => (await import('../../src/generated/city/extrusions.ts')).ExtrusionLayer,
  raster: async () => (await import('../../src/generated/cartography/raster.ts')).RasterLayer,
  ground: async () => (await import('../../src/generated/relief/ground.ts')).GroundLayer,
  shader: async () => (await import('../../src/generated/layers/shader.ts')).ShaderLayer,
  network: async () => (await import('../../src/generated/networks/network.ts')).NetworkLayer,
  tiles3d: async () => (await import('../../src/generated/city/tiles3d.ts')).Tiles3dLayer,
  pointcloud: async () => (await import('../../src/generated/lidar/pointclouds.ts')).PointCloudLayer,
  models: async () => (await import('../../src/generated/city/models.ts')).ModelLayer,
  trees: async () => (await import('../../src/generated/city/models.ts')).ModelLayer,
  flow: async () => (await import('../../src/generated/weather/flow.ts')).FlowLayer,
  streetWind: async () => (await import('../../src/generated/weather/street-wind.ts')).StreetWindLayer,
  splats: async () => (await import('../../src/generated/city/tiles3d.ts')).Tiles3dLayer,
};

/** Every key a layer's options name (the declared layers' options and styles, the hand-written layers'), and some
 * none does */
const KEYS = [
  ...'alignment altitude altitudeReference anchor animation attribution attributes backgroundDistance base blankTiles blur'.split(
    ' ',
  ),
  ...'builtIn calibrationUrl camera ceiling ceilingReference cell classifications clock color colorBy colors'.split(
    ' ',
  ),
  ...'compressTextures contour corners costs crs dash data density drape edgeWidths edges edl elevationRamp'.split(' '),
  ...'elevationRange facades fade featureColor field fields files filter floor floorReference font format geoid glow'.split(
    ' ',
  ),
  ...'grid ground halo haloColor haloOpacity haloWidth height highlight icon iconAnchor iconColor iconOffset'.split(
    ' ',
  ),
  ...'iconOpacity iconOptional iconOverlap iconRotate iconRotationAlignment iconSize iconTextFit iconTextFitPadding'.split(
    ' ',
  ),
  ...'image images indices instances intensityRange iterations klv layer layers lineHeight lines loader mask max'.split(
    ' ',
  ),
  ...'maxPointSize maxScreenSpaceError maxWidth maxZoom minZoom nodes occluded offset opacity orientationsUrl'.split(
    ' ',
  ),
  ...'outlineColor outlineWidth overlap particles photos placement playing pointBudget pointSize radius ramp'.split(
    ' ',
  ),
  ...'requestsPerSecond roof roofHeight saturation shape size sizeMode speed storeys strokeColor strokeWidth'.split(
    ' ',
  ),
  ...'styleUrl text textOptional textures time trail uniforms unreachedColor url values verticalOffset'.split(' '),
  ...'verticalScale vertices video visible webIfc width wind before unknownKey'.split(' '),
];

/** A key's value before and after: a dictionary where a change sets each entry */
const DICTIONARIES = new Set(['uniforms', 'textures', 'attributes']);
const before = (key: string): unknown => (DICTIONARIES.has(key) ? { u: 0 } : 0);
const after = (key: string): unknown => (DICTIONARIES.has(key) ? { u: 1 } : 1);

/** A layer of a class that records the setters called on it, only those its class has */
const recorder = (prototype: object): { layer: Layer; calls: string[] } => {
  const calls: string[] = [];
  const layer: Record<string, unknown> = {};

  for (let p: object | null = prototype; p && p !== Object.prototype; p = Object.getPrototypeOf(p)) {
    for (const name of Object.getOwnPropertyNames(p)) {
      if (/^set[A-Z]/.test(name) && !(name in layer)) {
        layer[name] = (...args: unknown[]) => {
          calls.push(`${name}(${args.map((a) => JSON.stringify(a) ?? 'undefined').join(', ')})`);
        };
      }
    }
  }

  return { layer: layer as unknown as Layer, calls };
};

/** What a change from `prev` to `next` does: rebuild, nothing, or the setters called */
const outcome = (prototype: object, prev: BoundLayerSpec, next: BoundLayerSpec): string => {
  const change = layerChange(prev, next, sameJson);

  if (!change) return 'nothing';
  if (change.rebuild) return 'rebuild';

  const { layer, calls } = recorder(prototype);

  applyLayerChange(layer, prev, next, change);

  return calls.length ? calls.join('; ') : 'kept, no setter';
};

/** Every type's key changed alone, then given undefined */
const changes = async (): Promise<Record<string, string>> => {
  const recorded: Record<string, string> = {};

  for (const [type, ofClass] of Object.entries(CLASSES)) {
    const { prototype } = await ofClass();
    const base = Object.fromEntries(KEYS.map((key) => [key, before(key)]));

    for (const key of KEYS) {
      const prev = { ...base, type } as unknown as BoundLayerSpec;

      recorded[`${type}.${key}`] = outcome(prototype, prev, { ...prev, [key]: after(key) } as BoundLayerSpec);
      recorded[`${type}.${key}=undefined`] = outcome(prototype, prev, { ...prev, [key]: undefined } as BoundLayerSpec);
    }
  }

  return recorded;
};

const data = (n: number) => ({
  type: 'FeatureCollection' as const,
  features: Array.from({ length: n }, (_, i) => ({
    type: 'Feature' as const,
    geometry: { type: 'Point' as const, coordinates: [2 + i / 100, 48] },
    properties: { n: i },
  })),
});
const raster = { type: 'raster' as const, url: 'https://tiles.test/{z}/{x}/{y}.png', opacity: 0.6 };

/** Descriptions a map goes through by `setSpec`, from the first */
const SEQUENCES: Record<string, Record<string, unknown>[]> = {
  'restyled, added, removed, reordered': [
    { layers: [raster, { type: 'circles', id: 'a', data: data(2) }, { type: 'lines', id: 'b', data: data(0) }] },
    {
      layers: [
        { ...raster, opacity: 0.3, saturation: 0.5 },
        { type: 'lines', id: 'b', data: data(0), color: '#f00' },
        { type: 'circles', id: 'a', data: data(3), radius: 4 },
        { type: 'fills', id: 'c', data: data(1) },
      ],
    },
    {
      layers: [
        { type: 'fills', id: 'c', data: data(1) },
        { ...raster, url: 'https://other.test/{z}/{x}/{y}.png' },
      ],
    },
    {
      layers: [
        { type: 'fills', id: 'c', data: data(1) },
        { ...raster, url: 'https://other.test/{z}/{x}/{y}.png' },
      ],
    },
  ],
  'the scene and another type': [
    { sky: false, layers: [{ type: 'circles', data: data(1) }] },
    { sky: true, background: '#000', layers: [{ type: 'symbols', data: data(1) }] },
  ],
};

/** The engine's calls of each `setSpec`, by name; the frames' and the readings' left out */
const sequences = async (): Promise<Record<string, string[][]>> => {
  const recorded: Record<string, string[][]> = {};

  for (const [name, [first, ...next]] of Object.entries(SEQUENCES)) {
    const { map, engine } = await create(first);
    const steps: string[][] = [];

    for (const description of next) {
      const from = engine.calls.length;

      await map.setSpec({ ...map.toSpec(), ...description });
      steps.push(
        engine.calls
          .slice(from)
          .map(([call]) => call)
          .filter((call) => !/^(render|frame|get|is|has|stats|pick|camera|tick|poll|take|read)/.test(call)),
      );
    }
    recorded[name] = steps;
  }

  return recorded;
};

interface Fixture {
  about: string;
  recorded: string;
  stated: { key: string; was: string; now: string; why: string }[];
  changes: Record<string, string>;
  sequences: Record<string, string[][]>;
}

describe('layer changes', () => {
  test("as recorded: each key's change, each setSpec's engine calls", async () => {
    const recorded = { changes: await changes(), sequences: await sequences() };

    if (process.env.ISARD_RECORD_LAYER_CHANGES) {
      const fixture: Fixture = {
        about:
          "What a layer's description changing does: `changes`, for each `<type>.<key>`, the change when that key alone " +
          'changes (`=undefined`: given undefined) among descriptions giving every key: made anew (`rebuild`), nothing, ' +
          "or the setters called on a layer of the type's class; `sequences`, the engine's calls of each `map.setSpec`.",
        recorded:
          'packages/typescript/test/map/layer-changes.test.ts (ISARD_RECORD_LAYER_CHANGES=1), on bind/layers.ts and ' +
          'map/description-state.ts of main f05fd635',
        stated: [],
        ...recorded,
      };

      writeFileSync(PATH, `${JSON.stringify(fixture, null, 2)}\n`);
    }

    const fixture = JSON.parse(readFileSync(PATH, 'utf8')) as Fixture;
    const expected = { ...fixture.changes };

    fixture.stated.forEach(({ key, was, now }) => {
      expect(expected[key]).toBe(was);
      expected[key] = now;
    });
    expect(recorded.changes).toEqual(expected);
    expect(recorded.sequences).toEqual(fixture.sequences);
  });
});

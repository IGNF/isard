/**
 * The engine's state a map gives it, characterized: the engine's calls at creation for a few option sets, the calls of
 * each scene setter and reading, and the calls a new engine gets after a device loss (the settings replayed, the
 * quality, the swipe). Recorded from the hand-written map before its methods were declared in Rust; an intended
 * difference is written in the fixture's `stated`.
 *
 *   ISARD_RECORD_ENGINE_STATE=1 bun test test/map/engine-state.test.ts    records the fixture again
 */
import { describe, expect, test } from 'bun:test';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { GeoMapOptions } from '../../src/types.ts';
import type { FakeEngine } from '../shared/fakes.ts';
import { mapHarness } from '../shared/map-harness.ts';

const { create, loseDevice, restoreDevice } = await mapHarness();

const PATH = join(import.meta.dir, '../../../../tests/fixtures/map-engine-state.json');

/** Calls of no state (frames, readings of the camera, the map's time which follows the clock) */
const CHATTER = /^(render|frame|get|is|has|camera|tick|poll|take|read|setMapTime|resize|bounds|flying|gpuDevice)/;

/** A call's values as JSON: functions and typed arrays named, numbers rounded */
const value = (v: unknown): unknown => {
  if (typeof v === 'function') return 'fn';
  if (ArrayBuffer.isView(v)) return Array.from(v as unknown as ArrayLike<number>, (n) => Math.round(n * 1e4) / 1e4);
  if (typeof v === 'number') return Number.isNaN(v) ? 'NaN' : Math.round(v * 1e4) / 1e4;
  if (Array.isArray(v)) return v.map(value);
  if (v && typeof v === 'object') return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, value(x)]));

  return v ?? null;
};

const callsOf = (engine: FakeEngine, from = 0): string[] =>
  engine.calls
    .slice(from)
    .filter(([name]) => !CHATTER.test(name))
    .map(([name, args]) => `${name}(${JSON.stringify(value(args)).slice(1, -1)})`);

const OPTIONS: Record<string, GeoMapOptions> = {
  defaults: {},
  scene: {
    projection: 'EPSG:2154',
    orthographic: true,
    sky: false,
    loading: 'smooth',
    collisions: { buildings: true, clearance: 5 },
    atmosphere: { skyColor: '#ff0000' },
    background: '#123456',
    minZoom: 2,
    maxZoom: 18,
    maxPitch: 60,
    memory: 512,
    quality: 'medium',
  },
  moon: { body: 'moon', projection: 'mercator' },
};

type Step = [name: string, run: (map: Awaited<ReturnType<typeof create>>['map']) => unknown];

const STEPS: Step[] = [
  ['setProjection globe', (map) => map.setProjection('globe')],
  ['setProjection EPSG:2154', (map) => map.setProjection('EPSG:2154')],
  ['setOrthographic', (map) => map.setOrthographic(true)],
  ['setSky', (map) => map.setSky(false)],
  ['setLoading', (map) => map.setLoading('smooth')],
  ['setCollisions', (map) => map.setCollisions({ ground: false })],
  ['setAtmosphere', (map) => map.setAtmosphere({ fogColor: '#00ff00', horizonFogBlend: 0.2 })],
  ['setAtmosphere undefined', (map) => map.setAtmosphere(undefined)],
  ['setBackground', (map) => map.setBackground('#ff8800')],
  ['setMaxPitch', (map) => map.setMaxPitch(45)],
  ['setQuality low', (map) => map.setQuality('low')],
  ['setQuality auto', (map) => map.setQuality('auto')],
  ['setSwipe', (map) => map.setSwipe({ layers: [], position: 100 })],
  ['setTargetFrameRate', (map) => map.setTargetFrameRate(30)],
  ['project', (map) => map.project([2, 48])],
  ['project height', (map) => map.project([2, 48], 10)],
  ['unproject', (map) => map.unproject([10, 20])],
  ['surfaceAt', (map) => map.surfaceAt([2, 48])],
  ['pickSurface', (map) => map.pickSurface([10, 20])],
  ['stats', (map) => map.stats()],
  ['memory', (map) => map.memory()],
  ['projected', (map) => map.projected([10, 20])],
  ['metersPerPixel', (map) => map.metersPerPixel()],
];

const record = async (): Promise<Fixture['recorded']> => {
  const created: Record<string, string[]> = {};
  const restored: Record<string, string[]> = {};

  for (const [name, options] of Object.entries(OPTIONS)) {
    const { map, engine } = await create(options);

    created[name] = callsOf(engine);
    await loseDevice(map);
    await restoreDevice();
    restored[name] = callsOf(map.engine as unknown as FakeEngine);
  }

  const { map, engine } = await create({});
  const steps: Record<string, string[]> = {};

  for (const [name, run] of STEPS) {
    const from = engine.calls.length;

    run(map);
    steps[name] = callsOf(engine, from);
  }
  await loseDevice(map);
  await restoreDevice();

  return { created, restored, steps, afterSteps: callsOf(map.engine as unknown as FakeEngine) };
};

interface Fixture {
  about: string;
  source: string;
  stated: { what: string; why: string }[];
  recorded: {
    created: Record<string, string[]>;
    restored: Record<string, string[]>;
    steps: Record<string, string[]>;
    afterSteps: string[];
  };
}

describe('the engine state a map gives', () => {
  test('as recorded: at creation, by each setter, replayed on a new engine', async () => {
    const recorded = await record();

    if (process.env.ISARD_RECORD_ENGINE_STATE) {
      const fixture: Fixture = {
        about:
          "The engine's calls of a map (frames and readings left out): `created` at creation per option set, " +
          '`restored` on the engine made after a device loss, `steps` of each setter or reading on a default map, ' +
          '`afterSteps` the engine made after a device loss once every step ran.',
        source:
          'packages/typescript/test/map/engine-state.test.ts (ISARD_RECORD_ENGINE_STATE=1), on map.ts of main 5c062fcb',
        stated: [],
        recorded,
      };

      writeFileSync(PATH, `${JSON.stringify(fixture, null, 2)}\n`);
    }

    const fixture = JSON.parse(readFileSync(PATH, 'utf8')) as Fixture;

    expect(recorded).toEqual(fixture.recorded);
  });
});

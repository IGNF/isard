import { afterAll, describe, expect, spyOn, test } from 'bun:test';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { FlyToOptions } from '../../src/types.ts';
import { easeTo, flyTo } from '../../src/util/animation.ts';
import type { Camera, Engine } from '../../src/wasm/isard_webgpu.js';

/** [lon, lat, zoom, pitch, bearing] */
type Pose = [number, number, number, number, number];

interface Scenario {
  name: string;
  kind: 'ease' | 'fly';
  from: Pose;
  to: Pose;
  viewport: number;
  /** Duration, curve, speed; `easing: 'linear'` for t ↦ t (a function of the page) */
  options: { duration?: number; curve?: number; speed?: number; easing?: 'linear' };
  /** A fitted camera framed at most at this zoom, as `GeoMap.fitBounds` does */
  maxZoom?: number;
}

const paris: Pose = [2.35, 48.85, 13, 50, 0];

/** The flights recorded; the fits' destinations are `Camera::fitted`'s for an 800 × 600 camera over Paris pitched
 * 50° (ground box, a 3D box round the Eiffel Tower, padding on each side, a small box past `maxZoom`) */
const scenarios: Scenario[] = [
  { name: 'flyTo short', kind: 'fly', from: paris, to: [2.4, 48.87, 14, 50, 0], viewport: 800, options: {} },
  { name: 'flyTo long', kind: 'fly', from: paris, to: [-74.006, 40.7128, 12, 30, 90], viewport: 800, options: {} },
  {
    name: 'flyTo across the antimeridian',
    kind: 'fly',
    from: [179, 10, 5, 0, 0],
    to: [-179, 12, 6, 0, 0],
    viewport: 1200,
    options: {},
  },
  {
    name: 'flyTo zoom only',
    kind: 'fly',
    from: [2.35, 48.85, 10, 0, 0],
    to: [2.35, 48.85, 15, 0, 0],
    viewport: 800,
    options: {},
  },
  {
    name: 'flyTo with duration, curve and speed',
    kind: 'fly',
    from: paris,
    to: [5.72, 45.19, 12, 60, 200],
    viewport: 800,
    options: { duration: 2000, curve: 2, speed: 3 },
  },
  {
    name: 'easeTo bearing the shortest way',
    kind: 'ease',
    from: [2.35, 48.85, 13, 40, 350],
    to: [2.36, 48.86, 14, 60, 10],
    viewport: 800,
    options: {},
  },
  {
    name: 'easeTo linear over 300 ms',
    kind: 'ease',
    from: paris,
    to: [2.3, 48.8, 12, 0, 270],
    viewport: 800,
    options: { duration: 300, easing: 'linear' },
  },
  {
    name: 'fitBounds ground box',
    kind: 'ease',
    from: paris,
    to: [2.3349999999999795, 48.85502022509453, 11.222159669583561, 50, 0],
    viewport: 800,
    options: { duration: 600 },
  },
  {
    name: 'fitBounds 3D box',
    kind: 'fly',
    from: paris,
    to: [2.294750000000022, 48.8582500056187, 15.053441977184775, 60, 30],
    viewport: 800,
    options: {},
  },
  {
    name: 'fitBounds padding',
    kind: 'ease',
    from: paris,
    to: [5.499999999999972, 45.50222018915853, 7.9448807415537885, 0, 0],
    viewport: 800,
    options: { duration: 600 },
  },
  {
    name: 'fitBounds maxZoom',
    kind: 'ease',
    from: paris,
    to: [2.349500000000006, 48.853300000898834, 18.594008565667536, 50, 0],
    viewport: 800,
    options: { duration: 600 },
    maxZoom: 17,
  },
];

const camera = ([lon, lat, zoom, pitch, bearing]: Pose) =>
  ({ center: [lon, lat], zoom, pitch, bearing }) as unknown as Camera;

/** Each step's camera at 0, 5, …, 100 % of the flight and past its end: [time (ms), lon, lat, zoom, pitch, bearing] */
const record = (scenario: Scenario): { duration: number; steps: number[][] } => {
  const set: Pose[] = [];
  const engine = () =>
    ({
      setCamera: (...pose: Pose) => set.push(pose),
      clearPreload: () => undefined,
    }) as unknown as Pick<Engine, 'setCamera' | 'clearPreload'>;
  const to: Pose = [...scenario.to];

  to[2] = Math.min(to[2], scenario.maxZoom ?? Number.POSITIVE_INFINITY);

  const { easing, ...rest } = scenario.options;
  const options: FlyToOptions = { ...rest, ...(easing === 'linear' ? { easing: (t: number) => t } : {}) };
  const now = spyOn(performance, 'now').mockReturnValue(0);
  const step =
    scenario.kind === 'fly'
      ? flyTo(engine, camera(scenario.from), camera(to), scenario.viewport, options)
      : easeTo(engine, camera(scenario.from), camera(to), options);

  now.mockRestore();

  // The flight's duration: the time its last step falls on (a step at or past it ends it)
  const duration = (() => {
    let [low, high] = [0, 1e6];

    for (let i = 0; i < 80; i += 1) {
      const middle = (low + high) / 2;

      if (step(middle)) low = middle;
      else high = middle;
    }

    return high;
  })();
  const times = [...Array.from({ length: 21 }, (_, i) => (duration * i) / 20), duration + 100];

  set.length = 0;

  return {
    duration,
    steps: times.map((t) => {
      step(t);

      return [t, ...(set.at(-1) ?? [])];
    }),
  };
};

const path = join(import.meta.dir, '../../../../tests/fixtures/camera-trajectories.json');

describe('camera animations (recorded for the Rust flights)', () => {
  const recorded = scenarios.map((scenario) => ({ ...scenario, ...record(scenario) }));

  test('each scenario ends on its destination', () => {
    recorded.forEach(({ steps, to, maxZoom }) => {
      const last = steps.at(-1) ?? [];

      expect(last[3]).toBeCloseTo(Math.min(to[2], maxZoom ?? Number.POSITIVE_INFINITY), 9);
    });
  });

  afterAll(() => {
    if (!process.env.ISARD_RECORD) return;

    const fixture = JSON.parse(readFileSync(path, 'utf8'));

    fixture.flights = {
      about:
        'Recorded from the TypeScript animations (packages/typescript/src/util/animation.ts, flyTo, easeTo and fitBounds as map.ts called them) by packages/typescript/test/util/animation.test.ts: each step [time (ms), lon, lat, zoom, pitch, bearing]; `options.easing: linear` is t ↦ t',
      tolerance: 1e-9,
      scenarios: recorded,
    };
    writeFileSync(path, `${JSON.stringify(fixture)}\n`);
  });
});

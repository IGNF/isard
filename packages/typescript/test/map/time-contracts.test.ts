/** The map's time against its references (tests/fixtures/sun.json, dates.json, clock.json, written by
 * scripts/test/time-fixture.ts): the same cases isard-map's tests read in Rust */
import { afterAll, beforeAll, describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { Clock } from '../../src/map/clock.ts';
import { sunPosition } from '../../src/map/time.api.ts';
import type { ClockOptions } from '../../src/types.ts';
import { dateOf } from '../../src/util/feature-time.ts';

const fixture = (name: string) =>
  JSON.parse(readFileSync(join(import.meta.dir, '../../../../tests/fixtures', name), 'utf8'));

const RAD = Math.PI / 180;

/** One step of a recorded clock scenario (clock.json): what was done, then what the clock said */
interface ClockStep {
  op: 'create' | 'set' | 'configure' | 'play' | 'pause' | 'frame';
  time: number;
  now: number;
  due?: boolean;
  playing: boolean;
  told: number;
  options: ClockOptions & {
    given: ClockOptions;
    range?: number[] | null;
    steps?: number[];
  };
}

/** The angle between two directions on the sky, each an azimuth and an altitude (degrees) */
const separation = (a: { azimuth: number; altitude: number }, b: { azimuth: number; altitude: number }): number => {
  const cos =
    Math.sin(a.altitude * RAD) * Math.sin(b.altitude * RAD) +
    Math.cos(a.altitude * RAD) * Math.cos(b.altitude * RAD) * Math.cos((a.azimuth - b.azimuth) * RAD);

  return Math.acos(Math.min(1, Math.max(-1, cos))) / RAD;
};

describe('the sun against NREL’s Solar Position Algorithm', () => {
  const { tolerances, positions } = fixture('sun.json');

  test('within its tolerance at every date and place, poles included', () => {
    const off = positions
      .map((p: { lon: number; lat: number; time: number; azimuth: number; altitude: number; place: string }) => ({
        place: p.place,
        time: new Date(p.time).toISOString(),
        degrees: separation(sunPosition(new Date(p.time), [p.lon, p.lat]), p),
      }))
      .filter((p: { degrees: number }) => p.degrees > tolerances.degrees);

    expect(off).toEqual([]);
  });
});

describe('the dates of a feature’s properties against Date.parse', () => {
  const { dates } = fixture('dates.json');
  /** A date and time without a zone: `Date.parse` reads it in the zone of the machine, the fixture in UTC */
  const local = (value: unknown) => typeof value === 'string' && /T\d\d:\d\d(:\d\d(\.\d+)?)?$/.test(value);

  test('each value read as the JavaScript engine reads it', () => {
    dates
      .filter((d: { value: unknown }) => new Date(0).getTimezoneOffset() === 0 || !local(d.value))
      .forEach((d: { value: string | number; millis: number | null }) => {
        expect([d.value, dateOf(d.value) ?? null]).toEqual([d.value, d.millis]);
      });
  });
});

/** The page's frames and time, given by hand */
const page = { now: 0, pending: undefined as ((now: number) => void) | undefined };
const own = {
  now: Object.getOwnPropertyDescriptor(performance, 'now'),
  request: globalThis.requestAnimationFrame,
  cancel: globalThis.cancelAnimationFrame,
};

describe('the clock as it ran in TypeScript', () => {
  const { scenarios } = fixture('clock.json');

  beforeAll(() => {
    Object.defineProperty(performance, 'now', { configurable: true, value: () => page.now });
    globalThis.requestAnimationFrame = (f) => {
      page.pending = f;

      return 1;
    };
    globalThis.cancelAnimationFrame = () => {
      page.pending = undefined;
    };
  });
  afterAll(() => {
    if (own.now) Object.defineProperty(performance, 'now', own.now);
    globalThis.requestAnimationFrame = own.request;
    globalThis.cancelAnimationFrame = own.cancel;
  });

  for (const { name, ops } of scenarios) {
    test(name, () => {
      let clock: Clock | undefined;
      let told = 0;
      let due = true;

      page.pending = undefined;
      ops.forEach((op: ClockStep, i: number) => {
        told = 0;
        switch (op.op) {
          case 'create':
            clock = new Clock(
              op.time,
              () => undefined,
              () => due,
            );
            clock.watch(() => {
              told++;
            });
            break;
          case 'set':
            clock?.set(op.time);
            break;
          case 'configure':
            clock?.configure(op.options.given);
            break;
          case 'play':
            page.now = op.now;
            clock?.play(op.options);
            break;
          case 'pause':
            clock?.pause();
            break;
          default: {
            const frame = page.pending;

            page.now = op.now;
            due = op.due ?? true;
            page.pending = undefined;
            frame?.(op.now);
            due = true;
          }
        }
        expect([i, clock?.time, clock?.playing, told]).toEqual([i, op.time, op.playing, op.told]);
        if (op.op === 'configure') {
          const { speed, loop, hold, range, steps } = clock?.options ?? {};

          expect([speed, loop, hold, range?.map(Number) ?? null, steps?.map(Number)]).toEqual([
            op.options.speed,
            op.options.loop,
            op.options.hold,
            op.options.range,
            op.options.steps,
          ]);
        }
      });
      clock?.stop();
    });
  }
});

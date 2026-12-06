/** The map's time against its references (tests/fixtures/sun.json, dates.json, written by
 * scripts/test/time-fixture.ts): the same cases isard-map's tests read in Rust (clock.json, the clock recorded when it
 * ran in TypeScript, is replayed there only: the page's clock is now the map module's) */
import { describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { sunPosition } from '../../src/map/module.api.ts';
import { dateOf } from '../../src/util/feature-time.ts';

const fixture = (name: string) =>
  JSON.parse(readFileSync(join(import.meta.dir, '../../../../tests/fixtures', name), 'utf8'));

const RAD = Math.PI / 180;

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

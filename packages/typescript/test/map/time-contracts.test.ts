/** The sun against its reference (tests/fixtures/sun.json, written by scripts/test/time-fixture.ts): the same cases
 * isard-map's tests read in Rust (dates.json and clock.json are read there only: the dates and the clock are Rust's) */
import { describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { sunPosition } from '../../src/generated/map/module.ts';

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

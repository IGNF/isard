import { describe, expect, test } from 'bun:test';
import { sunPosition } from '../../src/util/sun.ts';

describe('sunPosition', () => {
  test('Paris at the summer solstice: high at its noon, due south; in the east in the morning; under the horizon at night', () => {
    const paris: [number, number] = [2.35, 48.85];
    // Solar noon in Paris is about 11:50 UTC: some 64.6° up (90 - 48.85 + 23.44)
    const noon = sunPosition(new Date('2026-06-21T11:50:00Z'), paris);

    expect(noon.altitude).toBeCloseTo(64.6, 0);
    expect(Math.abs(noon.azimuth - 180)).toBeLessThan(2);

    const morning = sunPosition(new Date('2026-06-21T06:00:00Z'), paris);

    expect(morning.azimuth).toBeGreaterThan(60);
    expect(morning.azimuth).toBeLessThan(100);
    expect(morning.altitude).toBeGreaterThan(10);
    expect(sunPosition(new Date('2026-06-21T23:00:00Z'), paris).altitude).toBeLessThan(0);
    // The winter solstice's noon: some 17.7° up
    expect(sunPosition(new Date('2026-12-21T11:58:00Z'), paris).altitude).toBeCloseTo(17.7, 0);
  });
});

/** The wind's components of a model's grids paired into the fields of a flow layer */
import { describe, expect, test } from 'bun:test';
import { type Grid, windFields } from '../../src/weather/grids.ts';

const grid = (name: string, time: number, value: number, level = 10, standardName?: string): Grid => ({
  name,
  ...(standardName ? { standardName } : {}),
  level: { kind: 'height above ground', value: level },
  time,
  width: 2,
  height: 2,
  bounds: [0, 0, 1, 1],
  values: Float32Array.of(value, value, value, value),
});

describe('windFields', () => {
  test('the east and north components paired by time at the first level, sorted', () => {
    const fields = windFields([
      grid('VGRD', 3, -3),
      grid('UGRD', 3, 3),
      grid('UGRD', 0, 1),
      grid('VGRD', 0, -1),
      grid('TMP', 0, 280),
      // Another level, and a time with one component only: left out
      grid('UGRD', 0, 9, 100),
      grid('VGRD', 0, -9, 100),
      grid('UGRD', 6, 6),
    ]);

    expect(fields.map((f) => f.time)).toEqual([0, 3]);
    expect([fields[0]?.field.u[0], fields[0]?.field.v[0], fields[1]?.field.u[0]]).toEqual([1, -1, 3]);
    // Another level asked for
    const high = windFields([grid('UGRD', 0, 9, 100), grid('VGRD', 0, -9, 100), grid('UGRD', 0, 1)], {
      level: { kind: 'height above ground', value: 100 },
    });

    expect(high.map((f) => f.field.u[0])).toEqual([9]);
  });

  test('by their CF standard names, or by the names given', () => {
    const cf = windFields([grid('eastward', 0, 2, 10, 'eastward_wind'), grid('northward', 0, 3, 10, 'northward_wind')]);

    expect(cf.map((f) => [f.field.u[0], f.field.v[0]])).toEqual([[2, 3]]);

    const named = windFields([grid('uo', 0, 0.5), grid('vo', 0, 0.25)], { u: 'uo', v: 'vo' });

    expect(named.map((f) => [f.field.u[0], f.field.v[0]])).toEqual([[0.5, 0.25]]);
  });
});

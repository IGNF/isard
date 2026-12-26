/** Buildings: what their roofs' style gives the engine (`setExtrusionBatch`) */
import { describe, expect, test } from 'bun:test';
import type { Feature, Styled } from '../../src/data/features.ts';
import { mapHarness } from '../shared/map-harness.ts';

const { create } = await mapHarness();

interface Building {
  ridge?: number;
}

const building = (properties: Building): Feature<Building> => ({
  type: 'Feature',
  properties,
  geometry: {
    type: 'Polygon',
    coordinates: [
      [
        [5, 45],
        [5.001, 45],
        [5.001, 45.001],
        [5, 45],
      ],
    ],
  },
});

describe('extrusion layers', () => {
  test('a roof without a height of its own takes the automatic one (not a number)', async () => {
    const heights: Styled<number, Building>[] = [
      ['get', 'ridge'],
      ['*', ['get', 'ridge'], 1],
      (p) => p.ridge ?? (null as unknown as number),
    ];

    for (const roofHeight of heights) {
      const { map, engine } = await create();

      map.addExtrusions({ data: [building({}), building({ ridge: 3 })], roof: 'gabled', roofHeight });

      expect(Array.from(engine.last('setExtrusionBatch')?.[8] as Float32Array)).toEqual([Number.NaN, 3]);
    }
  });
});

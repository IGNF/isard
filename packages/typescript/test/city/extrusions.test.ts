/** Buildings: what their roofs' style gives the engine (`setExtrusionBatch`) */
import { describe, expect, test } from 'bun:test';
import type { Feature, Styled } from '../../src/data/features.ts';
import { mapHarness } from '../shared/map-harness.ts';

const { create, frames } = await mapHarness();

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
  test('a tile removed before the answer of a pick: the building that was under the point', async () => {
    const { map, engine } = await create();
    const layer = map.addExtrusions<Building>({});

    layer.setTile('a', [building({ ridge: 1 }), building({ ridge: 2 })]);
    layer.setTile('b', [building({ ridge: 3 })]);
    frames.flush();
    engine.polls = [{ x: 1, y: 1, hit: { layer: layer.id, index: 2 } }];

    const picked = map.pickFeature([1, 1]);

    // The buildings are numbered one tile after the other: the third is now the first
    layer.removeTile('a');
    frames.run();
    expect((await picked)?.feature?.properties).toEqual({ ridge: 3 });
  });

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

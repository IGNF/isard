/** Buildings: what their roofs' style gives the engine (`setExtrusionBatch`) */
import { describe, expect, test } from 'bun:test';
import type { Feature, Styled } from '../../src/data/features.ts';
import { mapHarness } from '../shared/map-harness.ts';

const { create, frames, reported } = await mapHarness();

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

  test('a refused style leaves the one drawn, on every tile, and later changes go through', async () => {
    const { map, engine } = await create();
    // The second building's color is refused, its tile the second one restyled
    const color = ({ ridge }: Building) => (ridge === 2 ? 'nocolor' : 'red');
    const layer = map.addExtrusions<Building>({ color: 'blue' });

    layer.setTile('a', [building({ ridge: 1 })]);
    layer.setTile('b', [building({ ridge: 2 })]);
    expect(() => layer.setStyle({ color })).toThrow('nocolor');

    const drawn = new Map(engine.args('styleFeatures').map((args) => [args[4], String(args[2])]));

    expect([...drawn.values()].map((style) => JSON.parse(style).color)).toEqual(['blue', 'blue']);
    layer.setStyle({ opacity: 0.5 });
    expect(JSON.parse(String(engine.last('styleFeatures')?.[2]))).toMatchObject({ color: 'blue', opacity: 0.5 });
  });

  test('a refused first style leaves no layer in the engine, with data or without', async () => {
    const { map, engine } = await create();

    expect(() => map.addExtrusions({ data: [building({})], color: 'nocolor' })).toThrow('nocolor');
    expect(() => map.addExtrusions({ color: 'nocolor' })).toThrow('nocolor');
    expect(engine.args('addExtrusions')).toHaveLength(2);
    expect(engine.args('removeLayer')).toHaveLength(2);
  });

  test('while the page is hidden, a refused style throws at once; a tile refused as the frame is drawn stops nothing', async () => {
    const { map, engine } = await create();
    const layer = map.addExtrusions<Building>({ color: 'blue' });

    frames.flush();
    Object.defineProperty(document, 'hidden', { configurable: true, value: true });
    try {
      layer.setTile('a', [building({ ridge: 1 })]);
      expect(() => layer.setStyle({ color: 'nocolor' })).toThrow('nocolor');
      layer.setStyle({ color: ({ ridge }) => (ridge === 2 ? 'nocolor' : 'red') });
      layer.setTile('b', [building({ ridge: 2 })]);
      layer.setTile('c', [building({ ridge: 3 })]);
      Object.defineProperty(document, 'hidden', { configurable: true, value: false });

      const rendered = engine.args('render').length;

      frames.flush();
      expect(engine.args('setExtrusionBatch')).toHaveLength(3);
      expect(engine.args('render').length).toBeGreaterThan(rendered);
      expect(reported.map(String)).toEqual(['Error: isard: color: "nocolor" is not a CSS color']);
    } finally {
      Object.defineProperty(document, 'hidden', { configurable: true, value: false });
    }
  });
});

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

/** A color that throws for the building of ridge 2 */
const throwing = ({ ridge }: Building): string => {
  if (ridge === 2) throw new Error('no color for ridge 2');

  return 'red';
};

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

  test('a style that throws for one building leaves the one drawn, on every tile, and later changes go through', async () => {
    const { map, engine } = await create();
    const layer = map.addExtrusions<Building>({ color: 'blue' });

    layer.setTile('a', [building({ ridge: 1 })]);
    layer.setTile('b', [building({ ridge: 2 })]);

    const sent = engine.args('styleFeatures').length;

    expect(() => layer.setStyle({ color: throwing })).toThrow('ridge 2');
    expect(() => layer.setStyle({ color: throwing, roof: 'gabled' })).toThrow('ridge 2');
    expect(engine.args('styleFeatures')).toHaveLength(sent);
    expect(engine.args('setExtrusionBatch')).toHaveLength(2);
    layer.setStyle({ opacity: 0.5 });
    expect(JSON.parse(String(engine.last('styleFeatures')?.[2]))).toMatchObject({ color: 'blue', opacity: 0.5 });
  });

  test('a tile the style throws for is refused, the one there before kept; the layer is still hidden and filtered', async () => {
    const { map, engine } = await create();
    const layer = map.addExtrusions<Building>({ color: throwing });

    layer.setTile('a', [building({ ridge: 1 })]);
    expect(() => layer.setTile('a', [building({ ridge: 2 })])).toThrow('ridge 2');
    expect(() => layer.setTile('b', [building({ ridge: 2 })])).toThrow('ridge 2');
    expect(layer.tileKeys()).toEqual(['a']);
    expect(layer.properties('a')).toEqual([{ ridge: 1 }]);

    layer.setVisible(false);
    layer.setFilter(['has', 'ridge']);
    expect(JSON.parse(String(engine.last('styleFeatures')?.[2]))).toMatchObject({
      visible: false,
      filter: ['has', 'ridge'],
    });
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
      layer.setStyle({ color: throwing });
      layer.setTile('b', [building({ ridge: 2 })]);
      layer.setTile('c', [building({ ridge: 3 })]);
      layer.setVisible(false);
      Object.defineProperty(document, 'hidden', { configurable: true, value: false });

      const rendered = engine.args('render').length;

      frames.flush();
      expect(engine.args('setExtrusionBatch')).toHaveLength(2);
      expect(layer.tileKeys()).toEqual(['a', 'c']);
      expect(engine.args('render').length).toBeGreaterThan(rendered);
      expect(reported.map(String)).toEqual(['Error: no color for ridge 2']);
    } finally {
      Object.defineProperty(document, 'hidden', { configurable: true, value: false });
    }
  });

  test('while the page is hidden, a tile refused in the place of a drawn one leaves that one drawn, in the style now', async () => {
    const { map, engine } = await create();
    const layer = map.addExtrusions<Building>({ color: throwing });

    layer.setTile('a', [building({ ridge: 1 })]);
    frames.flush();
    Object.defineProperty(document, 'hidden', { configurable: true, value: true });
    try {
      layer.setStyle({ opacity: 0.5 });
      layer.setTile('a', [building({ ridge: 3 })]);
      // The roofs are read at once too
      expect(() =>
        layer.setStyle({
          roof: () => {
            throw new Error('no roof');
          },
        }),
      ).toThrow('no roof');
      layer.setTile('a', [building({ ridge: 2 })]);
    } finally {
      Object.defineProperty(document, 'hidden', { configurable: true, value: false });
    }
    frames.flush();
    expect(layer.properties('a')).toEqual([{ ridge: 1 }]);
    expect(engine.args('removeExtrusionBatch')).toHaveLength(0);
    expect(JSON.parse(String(engine.last('styleFeatures')?.[2]))).toMatchObject({ opacity: 0.5 });
    expect(reported.map(String)).toEqual(['Error: no color for ridge 2']);
  });

  test('while the page is hidden, a tile whose roof throws keeps nothing from the layer; the GPU lost then, the tile drawn before stays', async () => {
    const { map, engine } = await create();
    const roof = ({ ridge }: Building) => {
      if (ridge === 2) throw new Error('no roof');

      return 'gabled' as const;
    };
    const layer = map.addExtrusions<Building>({ color: 'blue', roof });

    layer.setTile('a', [building({ ridge: 1 })]);
    frames.flush();
    Object.defineProperty(document, 'hidden', { configurable: true, value: true });
    try {
      layer.setTile('a', [building({ ridge: 2 })]);
      layer.setStyle({ opacity: 0.5 });
      layer.setVisible(false);
      layer.attach(engine as never);
    } finally {
      Object.defineProperty(document, 'hidden', { configurable: true, value: false });
    }
    expect(layer.properties('a')).toEqual([{ ridge: 1 }]);
    expect(reported.map(String)).toEqual(['Error: no roof']);
    expect(JSON.parse(String(engine.last('styleFeatures')?.[2]))).toMatchObject({ opacity: 0.5, visible: false });
  });
});

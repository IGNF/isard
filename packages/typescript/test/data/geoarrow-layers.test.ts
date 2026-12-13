/** The feature layers from GeoArrow tables (#502): drawn as from the same GeoJSON, styled, filtered and picked by
 * their columns, exported */
import { describe, expect, test } from 'bun:test';
import { vectorFromArray } from 'apache-arrow';
import type { Feature, Position } from '../../src/data/features.ts';
import { mapHarness } from '../shared/map-harness.ts';
import { geoArrowTable } from './geoarrow-tables.ts';

const { create } = await mapHarness();

const square = (x: number, y: number): Position[] => [
  [x, y],
  [x + 1, y],
  [x + 1, y + 1],
  [x, y],
];
const KINDS = ['river', 'road', 'river'];
const polygons = [[square(0, 45)], [square(2, 45)], [square(4, 45)]];
const table = geoArrowTable('polygon', polygons, { attributes: { kind: vectorFromArray(KINDS) } });
const geoJson: Feature<{ kind: string }>[] = polygons.map((coordinates, i) => ({
  type: 'Feature',
  geometry: { type: 'Polygon', coordinates },
  properties: { kind: KINDS[i] ?? '' },
}));
const color = (p: { kind: string }) => (p.kind === 'river' ? '#00f' : '#f00');

describe('GeoArrow tables on the map', () => {
  test('fills, lines and circles get the arrays the same GeoJSON gives', async () => {
    const { map, engine } = await create();

    map.addFills({ data: geoJson, color });
    map.addFills({ data: table, color });
    map.addLines({ data: geoJson, color });
    map.addLines({ data: table, color });

    const points = geoArrowTable('point', [
      [2, 48],
      [3, 49],
    ]);

    map.addCircles({
      data: [
        { type: 'Feature', geometry: { type: 'Point', coordinates: [2, 48] }, properties: {} },
        { type: 'Feature', geometry: { type: 'Point', coordinates: [3, 49] }, properties: {} },
      ],
    });
    map.addCircles({ data: points });

    (['addFills', 'addLines', 'addCircles'] as const).forEach((name) => {
      const [fromJson, fromArrow] = engine.args(name);

      expect(fromArrow).toEqual(fromJson ?? []);
    });

    const [jsonStyle, arrowStyle] = engine.args('styleFeatures');

    expect(arrowStyle).toBeDefined();
    expect(arrowStyle?.[2]).toEqual(jsonStyle?.[2]);
  });

  test('a filter expression of a column, picking and export from the columns', async () => {
    const { map, engine } = await create();
    const fills = map.addFills<{ kind: string }>({ data: table, filter: ['==', ['get', 'kind'], 'road'] });

    // The mask made by the engine of the properties and the filter sent (`feature_layers_style.rs`)
    expect(JSON.parse(String(engine.last('setFeatureProperties')?.[1]))).toEqual(KINDS.map((kind) => ({ kind })));
    expect(JSON.parse(String(engine.last('styleFeatures')?.[2])).filter).toEqual(['==', ['get', 'kind'], 'road']);
    expect(fills.featureAt(1)?.properties).toEqual({ kind: 'road' });
    expect(fills.featureAt(1)?.geometry?.type).toBe('Polygon');
    expect(fills.toGeoJson().features.map((f) => f.properties.kind)).toEqual(KINDS);
    expect(fills.features()).toHaveLength(3);
  });

  test('a layer given GeoJSON then a table, the same features: drawn again in place', async () => {
    const { map, engine } = await create();
    const fills = map.addFills({ data: geoJson, color });

    // GeoJSON kept as it is given, its features picked as they are
    expect(fills.featureAt(2)).toBe(geoJson[2]);
    fills.setData(table);
    expect(engine.last('setFills')?.slice(1)).toEqual(engine.last('addFills')?.slice(0, 4));
    expect(fills.featureAt(0)?.properties).toEqual({ kind: 'river' });
  });

  test('a constant style sent as it is, without the properties', async () => {
    const { map, engine } = await create();

    map.addFills({ data: table, color: '#0f0' });

    expect(JSON.parse(String(engine.last('styleFeatures')?.[2])).color).toBe('#0f0');
    expect(engine.last('setFeatureProperties')).toBeUndefined();
  });
});

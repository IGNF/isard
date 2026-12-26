/** A vector basemap's style on the page: a building's layer as the flat fill a backdrop draws in its place */
import { expect, test } from 'bun:test';
import { flatExtrusion } from '../../../src/cartography/vectortiles/style.ts';
import type { StyleLayer } from '../../../src/style/style.ts';

test('a raised building layer as a flat fill of its color, any other layer as it is', () => {
  const raised: StyleLayer = {
    id: 'building-3d',
    type: 'fill-extrusion',
    'source-layer': 'building',
    minzoom: 14,
    paint: {
      'fill-extrusion-color': '#d9d0c9',
      'fill-extrusion-opacity': 0.8,
      'fill-extrusion-height': ['get', 'render_height'],
    },
  };

  expect(flatExtrusion(raised)).toEqual({
    id: 'building-3d',
    type: 'fill',
    'source-layer': 'building',
    minzoom: 14,
    paint: { 'fill-color': '#d9d0c9', 'fill-opacity': 0.8 },
  });

  const water: StyleLayer = { id: 'water', type: 'fill' };

  expect(flatExtrusion(water)).toBe(water);
});

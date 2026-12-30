/**
 * Positions in MGRS: the MGRS grid over the map (`map.addMgrsGrid`), the pointer's position in MGRS, the search box
 * reading one, a position read with `fromMgrs` and written with `toMgrs`.
 *
 * As a web component: `<isard-map>` in the page (index.html), its options as attributes, the map awaited from it
 * (`ready`).
 */

import { fromMgrs, toMgrs } from 'isard';
import { defineIsardMap } from 'isard/element';
import { CoordinatesControl, SearchControl } from 'isard/ui';
import { POSITION } from '../../shared/mgrs.ts';
import { mapElement } from '../../shared/page.ts';

const view = mapElement();

defineIsardMap();

const map = await view.ready;

map.addMgrsGrid();
map.addControl(new SearchControl(), 'top-right');
map.addControl(new CoordinatesControl({ crs: 'MGRS' }), 'bottom-left');

const { lonLat } = fromMgrs(POSITION);
const position = {
  type: 'Feature' as const,
  geometry: { type: 'Point' as const, coordinates: lonLat },
  properties: {},
};

// A glow around it, fading from its center to its edge (`blur`: 1, MapLibre's `circle-blur`)
map.addCircles({ data: [position], color: 'rgba(192, 57, 43, 0.45)', radius: 22, blur: 1 });
map.addCircles({ data: [position], color: '#c0392b', radius: 6, strokeColor: '#fff', strokeWidth: 2 });
map.addSymbols({
  data: [position],
  text: () => toMgrs(lonLat, 3),
  size: 13,
  color: '#c0392b',
  haloColor: '#fff',
  haloWidth: 2,
  anchor: 'left',
  offset: [0.8, 0],
});

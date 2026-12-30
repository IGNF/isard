/**
 * Positions in MGRS, as defence and civil security teams give them: the MGRS grid over the map (`map.addMgrsGrid`),
 * its 100 km squares named far out, its 10 km and 1 km lines labelled with their kilometres closer in; the pointer's
 * position in MGRS (a click copies it); the search box reading one (`31U DQ 48252 11954`) as well as a place's name; a
 * position read with `fromMgrs` and written with `toMgrs`, a blurred circle glowing around it (`blur`).
 */
import { fromMgrs, GeoMap, toMgrs } from 'isard';
import { CoordinatesControl, SearchControl } from 'isard/ui';
import { CAMERA, POSITION } from '../shared/mgrs.ts';
import { element } from '../shared/page.ts';

const map = await GeoMap.create(element('map'), { ...CAMERA, projection: 'mercator', basemap: 'ign-plan' });

// #region brick: Layers / MGRS grid
map.addMgrsGrid();
// #endregion
map.addControl(new SearchControl(), 'top-right');
// #region brick: Controls / Coordinates in MGRS
map.addControl(new CoordinatesControl({ crs: 'MGRS' }), 'bottom-left');
// #endregion

// A position given in MGRS: the middle of the metre it names, written back to 100 m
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

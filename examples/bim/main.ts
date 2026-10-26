/**
 * A BIM building: a COLLADA model (iTowns' sample building, exported from Blender) read into a glTF binary in the
 * page (`loadCollada` of `isard/formats`: its meshes, its materials' colors and textures, its up axis and unit) and
 * set on the IGN's orthophotos and relief (`addModels`), turned to lie along the orthophoto's building.
 */
import { GeoMap } from 'isard';
import { loadCollada } from 'isard/formats';
import { element } from '../shared/page.ts';

const BUILDING = 'https://raw.githubusercontent.com/iTowns/iTowns2-sample-data/master/models/collada/building.dae';

const map = await GeoMap.create(element('map'), {
  center: [4.2165, 44.8441],
  zoom: 18.2,
  pitch: 60,
  bearing: 180,
  basemap: 'ign-ortho',
  terrain: 'ign',
});

const started = performance.now();
const data = await loadCollada(BUILDING);

element('info').textContent =
  `${Math.round(data.byteLength / 1024)} KB of glTF, read in ${Math.round(performance.now() - started)} ms`;
// On the ground under it, turned 36° and a fifth larger, as iTowns' example sets it
map.addModels({ data, instances: [{ lonLat: [4.2165, 44.844], heading: 36, scale: 1.2 }] });

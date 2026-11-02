/**
 * A BIM building: a COLLADA model (iTowns' sample building, exported from Blender) read into a glTF binary in the
 * page (`loadCollada` of `isard/formats`: its meshes, its materials' colors and textures, its up axis and unit) and
 * set on the IGN's orthophotos and relief (`addModels`), turned to lie along the orthophoto's building. The buttons
 * drape the orthophotos on it (`setDrape`): on the faces looking up, its roofs and floors, or on the walls too, the
 * photos stretched down them; a raster layer off the ground (`ground: false`), drawn on the model only.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the map awaited from
 * it (`ready`).
 */

import { type Drape, geoplateformeWmts } from 'isard';
import { defineIsardMap } from 'isard/element';
import { loadCollada } from 'isard/formats';
import { element, mapElement } from '../../shared/page.ts';

const BUILDING = 'https://raw.githubusercontent.com/iTowns/iTowns2-sample-data/master/models/collada/building.dae';

defineIsardMap();

const map = await mapElement().ready;

const started = performance.now();
const data = await loadCollada(BUILDING);

element('info').textContent =
  `${Math.round(data.byteLength / 1024)} KB of glTF, read in ${Math.round(performance.now() - started)} ms`;
// On the ground under it, turned 36° and a fifth larger, as iTowns' example sets it
const building = map.addModels({ data, instances: [{ lonLat: [4.2165, 44.844], heading: 36, scale: 1.2 }] });
// Off the ground: drawn on the model it is draped on only
const ortho = map.addRaster(geoplateformeWmts('ORTHOIMAGERY.ORTHOPHOTOS', { format: 'image/jpeg', ground: false }));

/** What each button drapes: nothing, the faces looking up, every face */
const DRAPES: Record<string, Drape | undefined> = {
  none: undefined,
  roofs: { raster: ortho },
  all: { raster: ortho, faces: 'all' },
};

Object.entries(DRAPES).forEach(([name, drape]) => {
  element(name, HTMLButtonElement).addEventListener('click', () => {
    building.setDrape(drape);
    Object.keys(DRAPES).forEach((other) => {
      element(other).classList.toggle('on', other === name);
    });
  });
});

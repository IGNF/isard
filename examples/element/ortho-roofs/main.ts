/**
 * An ortho on the roofs: the IGN's orthophotos draped on the roofs of Bâtiments 3D (its untextured buildings, a beta)
 * around the Opéra, over the Plan IGN on the ground. The orthophotos are a raster layer off the ground
 * (`ground: false`: its tiles load as the ground's would, drawn on the buildings only), laid on the faces looking up
 * (`drape`, `setDrape`), or on the walls too, the photos stretched down them. The buildings' heights are altitudes,
 * hence the relief.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the others its
 * `options`, the map awaited from it (`ready`).
 */

import { batiments3d, type Drape, geoplateformeWmts } from 'isard';
import { defineIsardMap } from 'isard/element';
import { element, mapElement } from '../../shared/page.ts';

const view = mapElement();

view.options = {
  // The ground at its altitude (the IGN's RGE ALTI): the buildings' heights are altitudes
  terrain: { model: 'ign' },
};
defineIsardMap();

const map = await view.ready;
// Off the ground: drawn on the buildings it is draped on only
const ortho = map.addRaster(geoplateformeWmts('ORTHOIMAGERY.ORTHOPHOTOS', { format: 'image/jpeg', ground: false }));
const buildings = map.addTiles3d(batiments3d({ color: '#d0d0d0', drape: { raster: ortho } }));

/** What each button drapes: the roofs, every face, nothing */
const DRAPES: Record<string, Drape | undefined> = {
  roofs: { raster: ortho },
  all: { raster: ortho, faces: 'all' },
  none: undefined,
};

Object.entries(DRAPES).forEach(([name, drape]) => {
  element(name, HTMLButtonElement).addEventListener('click', () => {
    buildings.setDrape(drape);
    Object.keys(DRAPES).forEach((other) => {
      element(other).classList.toggle('on', other === name);
    });
  });
});

/**
 * Gaussian splats in 3D Tiles: a scene captured as millions of small translucent ellipsoids, each with its color and
 * opacity, cut in tiles of levels of detail (glTF `KHR_gaussian_splatting`, compressed in SPZ), read by `addTiles3d`
 * as other 3D Tiles.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the map awaited from
 * it (`ready`).
 */

import { defineIsardMap } from 'isard/element';
import { element, mapElement } from '../../shared/page.ts';
import { TILESET } from '../../shared/splats.ts';

defineIsardMap();

const map = await mapElement().ready;
const splats = map.addTiles3d({ url: TILESET });

map.on('render', () => {
  const s = splats.stats();

  if (s) element('splats').textContent = `${(s.splats / 1e6).toFixed(2)} million splats drawn in ${s.drawn} tiles`;
});

/**
 * A square of Paris captured as 9.98 million Gaussian splats, cut into 3D Tiles with levels of detail by
 * `bun run splats:tiles`, the detail the view needs drawn only. No basemap: the scene is not georeferenced.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the map awaited from
 * it (`ready`).
 */

import { defineIsardMap } from 'isard/element';
import { element, mapElement } from '../../shared/page.ts';
import { TILESET } from '../../shared/splats-paris.ts';

defineIsardMap();

const map = await mapElement().ready;
const splats = map.addTiles3d({ url: TILESET });

map.on('render', () => {
  const s = splats.stats();

  if (s) element('splats').textContent = `${(s.splats / 1e6).toFixed(2)} million splats drawn in ${s.drawn} tiles`;
});

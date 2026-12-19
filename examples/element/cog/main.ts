/**
 * Cloud-Optimized GeoTIFF: the Mont Blanc from two COGs read as they are, without a tile server. A raster of a `.tif`
 * reads its head, then the tiles of the overview of the view's pixel size by range requests, decoded in the workers and
 * reprojected into Web Mercator by the engine: an image of Sentinel-2 in true colors (UTM 31N, 10 m, 330 MB), or the
 * altitudes of the Copernicus DEM colored by a `ramp`. The relief is that DEM too (`setTerrain({ url })` of a `.tif`).
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the map awaited from
 * it (`ready`).
 */

import type { RasterLayer } from 'isard';
import { defineIsardMap } from 'isard/element';
import { DEM, LAYERS } from '../../shared/cog.ts';
import { element, mapElement } from '../../shared/page.ts';

defineIsardMap();

const map = await mapElement().ready;

map.setTerrain({ url: DEM });

const shown: { layer?: RasterLayer } = {};
const buttons = LAYERS.map(({ name }, i) => {
  const button = document.createElement('button');

  button.type = 'button';
  button.textContent = name;
  button.addEventListener('click', () => show(i));

  return button;
});
/** One of the layers in the place of the other */
const show = (i: number) => {
  const raster = LAYERS[i]?.raster;

  if (!raster) return;
  shown.layer?.remove();
  shown.layer = map.addRaster(raster);
  buttons.forEach((button, k) => {
    button.classList.toggle('on', k === i);
  });
};

element('layers').replaceChildren(...buttons);
show(0);

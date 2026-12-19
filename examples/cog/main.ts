/**
 * Cloud-Optimized GeoTIFF: the Mont Blanc from two COGs read as they are, without a tile server. A raster of a `.tif`
 * reads its head, then the tiles of the overview of the view's pixel size by range requests, decoded in the workers and
 * reprojected into Web Mercator by the engine: an image of Sentinel-2 in true colors (UTM 31N, 10 m, 330 MB), or the
 * altitudes of the Copernicus DEM colored by a `ramp`. The relief is that DEM too (`terrain: { url }` of a `.tif`:
 * floats in longitudes and latitudes, about 30 m).
 */
import { GeoMap, type RasterLayer } from 'isard';
import { CAMERA, DEM, LAYERS, SMALL } from '../shared/cog.ts';
import { element } from '../shared/page.ts';

// `#small`, for the visual tests: two small COGs served next to the page instead of the Mont Blanc's
const small = location.hash === '#small';
const map = await GeoMap.create(element('map'), {
  ...(small ? SMALL.camera : CAMERA),
  basemap: small ? 'none' : 'osm-positron',
  terrain: { url: small ? SMALL.dem : DEM },
  projection: 'mercator',
});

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
  const raster = small ? { url: SMALL.image } : LAYERS[i]?.raster;

  if (!raster) return;
  shown.layer?.remove();
  shown.layer = map.addRaster(raster);
  buttons.forEach((button, k) => {
    button.classList.toggle('on', k === i);
  });
};

element('layers').replaceChildren(...buttons);
show(0);

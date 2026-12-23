/**
 * Gaussian splats in 3D Tiles: a scene captured as millions of small translucent ellipsoids, each with its color and
 * opacity, cut in tiles of levels of detail (glTF `KHR_gaussian_splatting`, compressed in SPZ). `addTiles3d` reads
 * them as other 3D Tiles: the tiles of the view's detail, their SPZ inflated in the decoding workers, each tile's
 * splats sorted back to front as the view turns and blended over the rest of the scene.
 */
import { GeoMap } from 'isard';
import { element } from '../shared/page.ts';
import { CAMERA, TILESET } from '../shared/splats.ts';

// `#small`, for the visual tests: a few thousand splats served next to the page (tests/visual/data, made by
// `python3 scripts/test/visual-tiles3d-data.py`), on no basemap
const small = location.hash === '#small';
const map = await GeoMap.create(element('map'), {
  ...(small ? { center: [2.3488, 48.853] as [number, number], zoom: 17, pitch: 55, bearing: 20 } : CAMERA),
  basemap: small ? 'none' : 'osm-positron',
  projection: 'mercator',
});

const splats = map.addTiles3d({ url: small ? '/data/splats-small/tileset.json' : TILESET });

map.on('render', () => {
  const s = splats.stats();

  if (s) element('splats').textContent = `${(s.splats / 1e6).toFixed(2)} million splats drawn in ${s.drawn} tiles`;
});

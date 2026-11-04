/**
 * A square of Paris captured as 9.98 million Gaussian splats (a SOG file of 137 MB), cut into 3D Tiles with levels of
 * detail by `bun run splats:tiles`: 770 tiles, the coarse levels' splats merged, compressed in SPZ. `addTiles3d` draws
 * the detail the view needs only (under a million splats), sorted on the GPU and blended off the frame's pass. The
 * scene is not georeferenced: no basemap under it.
 */
import { GeoMap } from 'isard';
import { element } from '../shared/page.ts';
import { CAMERA, TILESET } from '../shared/splats-paris.ts';

const map = await GeoMap.create(element('map'), { ...CAMERA, basemap: 'none', projection: 'mercator' });

const splats = map.addTiles3d({ url: TILESET });

map.on('render', () => {
  const s = splats.stats();

  if (s) element('splats').textContent = `${(s.splats / 1e6).toFixed(2)} million splats drawn in ${s.drawn} tiles`;
});

/**
 * 3D Tiles in Draco: a piece of the Lille photomesh (Métropole Européenne de Lille, 2020, 5 cm, Licence Ouverte 2.0)
 * around the Grand Place, its geometry compressed with Draco (`KHR_draco_mesh_compression`), over the IGN orthophoto:
 * 232 small tiles, each decoded by the Draco module in the decoder workers. The data is made by
 * `scripts/dev/draco-tileset.ts`.
 */
import { GeoMap } from 'isard';
import { element } from '../shared/page.ts';

const LILLE_DRACO = 'https://cdn.jsdelivr.net/gh/graffkevin/isard-data@v12/tiles3d/lille-draco/tileset.json';

const map = await GeoMap.create(element('map'), {
  center: [3.0635, 50.6366],
  zoom: 17,
  pitch: 55,
  bearing: 30,
  basemap: 'ign-ortho',
  projection: 'mercator',
});
const mesh = map.addTiles3d({ url: LILLE_DRACO, maxScreenSpaceError: 8 });

map.on('render', () => {
  const s = mesh.stats();

  if (s)
    element('tiles').textContent = `${s.drawn} tiles drawn, ${s.inFlight} loading, ${s.gpuMb.toFixed(0)} MB on the GPU`;
});

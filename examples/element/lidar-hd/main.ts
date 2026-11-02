/**
 * LiDAR HD over France: the IGN's survey of the whole country, finer as the camera comes down. From the whole country
 * to zoom 14, its surface model shaded (a WMTS of the Géoplateforme), each level's pixels half the last's, under the
 * survey's footprints as cartes.gouv.fr shows them (`LIDAR_HD_FOOTPRINTS`: its blocks, then its tiles); from zoom 14,
 * the points of the tiles of a square kilometre around the center (`lidarHd()`: their COPC files from the vector tiles
 * of their footprints, opened as the camera moves, the nearest first, traversed as one), each tile's octree from some
 * metres between points down to all of them. The counters say what is drawn.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the map awaited from
 * it (`ready`).
 */

import { geoplateformeWmts, IGN_ATTRIBUTION, LIDAR_HD_FOOTPRINTS, lidarHd } from 'isard';
import { defineIsardMap } from 'isard/element';
import { level, PLACES, POINTS_ZOOM, SURFACE, SURFACE_SET } from '../../shared/lidar-hd.ts';
import { element, mapElement } from '../../shared/page.ts';

defineIsardMap();

const map = await mapElement().ready;

map.addRaster(geoplateformeWmts(SURFACE, { matrixSet: SURFACE_SET, opacity: 0.85 }));
map.vectorTiles({ style: LIDAR_HD_FOOTPRINTS.blocks, attribution: IGN_ATTRIBUTION }).raster();
map.vectorTiles({ style: LIDAR_HD_FOOTPRINTS.tiles, attribution: IGN_ATTRIBUTION }).raster({ minZoom: 11 });

const cloud = map.addPointCloud(lidarHd({ minZoom: POINTS_ZOOM }));
const status = element('level');

element('places').replaceChildren(
  ...PLACES.map(({ name, ...camera }) => {
    const button = document.createElement('button');

    button.type = 'button';
    button.textContent = name;
    button.addEventListener('click', () => map.flyTo(camera));

    return button;
  }),
);

map.on('render', () => {
  const { center, zoom } = map.getCamera();
  const s = cloud.stats();

  status.textContent = level(zoom, center[1], s && 'files' in s ? s : { points: 0, files: 0 });
});

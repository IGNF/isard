/**
 * LiDAR HD over France: the IGN's survey of the whole country, finer as the camera comes down. From the whole country
 * to zoom 14, one of its models shaded (a WMTS of the Géoplateforme: the surface, the ground or the heights, the
 * buttons change it), each level's pixels half the last's, under the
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
import { level, MODEL_SET, MODELS, PLACES, POINTS_ZOOM } from '../../shared/lidar-hd.ts';
import { element, mapElement } from '../../shared/page.ts';

defineIsardMap();

const map = await mapElement().ready;

/** A model shaded, under the footprints */
const model = (layer: string) => geoplateformeWmts(layer, { matrixSet: MODEL_SET, opacity: 0.85 });
const shaded = { layer: map.addRaster(model(MODELS[0].layer)) };
const blocks = map.vectorTiles({ style: LIDAR_HD_FOOTPRINTS.blocks, attribution: IGN_ATTRIBUTION }).raster();

map.vectorTiles({ style: LIDAR_HD_FOOTPRINTS.tiles, attribution: IGN_ATTRIBUTION }).raster({ minZoom: 11 });

const cloud = map.addPointCloud(lidarHd({ minZoom: POINTS_ZOOM }));
const status = element('level');

/** A button of the panel */
const button = (name: string, click: () => void) => {
  const made = document.createElement('button');

  made.type = 'button';
  made.textContent = name;
  made.addEventListener('click', click);

  return made;
};

const models = MODELS.map(({ name, layer }, i) => {
  const made = button(name, () => {
    // The new model in the place of the last, under the footprints
    shaded.layer.remove();
    shaded.layer = map.addRaster({ ...model(layer), before: blocks });
    models.forEach((other) => {
      other.classList.toggle('on', other === made);
    });
  });

  made.classList.toggle('on', i === 0);

  return made;
});

element('models').replaceChildren(...models);
element('places').replaceChildren(...PLACES.map(({ name, ...camera }) => button(name, () => map.flyTo(camera))));

map.on('render', () => {
  const { center, zoom } = map.getCamera();
  const s = cloud.stats();

  status.textContent = level(zoom, center[1], s && 'files' in s ? s : { points: 0, files: 0 });
});

/**
 * A virtual point cloud: four tiles of the IGN's LiDAR HD in the heart of Paris (4 km², some 64 million points,
 * Licence Ouverte), four COPC files on the Géoplateforme listed in a Virtual Point Cloud (`paris.vpc`: a STAC
 * ItemCollection, as PDAL wrench and QGIS write it, each file with its box). `addPointCloud({ url: 'paris.vpc' })`
 * reads it and opens the files in view, those nearest the center first, traversed as one: one point budget, one
 * level of detail. Colored by class, with Eye-Dome Lighting.
 */
import { GeoMap } from 'isard';
import { element } from '../shared/page.ts';
import { CAMERA, counters } from '../shared/vpc.ts';

const map = await GeoMap.create(element('map'), {
  ...CAMERA,
  basemap: 'ign-ortho',
  terrain: 'ign',
  projection: 'mercator',
});

const cloud = map.addPointCloud({ url: 'paris.vpc', colorBy: 'classification', edl: true });
const stats = element('stats');

map.on('render', () => {
  stats.textContent = counters(cloud.stats());
});

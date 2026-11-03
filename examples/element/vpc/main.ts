/**
 * A virtual point cloud: four tiles of the IGN's LiDAR HD in the heart of Paris (4 km², some 64 million points,
 * Licence Ouverte), four COPC files on the Géoplateforme listed in a Virtual Point Cloud (`paris.vpc`: a STAC
 * ItemCollection, as PDAL wrench and QGIS write it, each file with its box). `addPointCloud({ url })` reads it and
 * opens the files in view, those nearest the center first, traversed as one: one point budget, one level of detail.
 * Colored by class, with Eye-Dome Lighting.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the map awaited from
 * it (`ready`).
 */

import { defineIsardMap } from 'isard/element';
import { element, mapElement } from '../../shared/page.ts';
import { counters } from '../../shared/vpc.ts';

defineIsardMap();

const map = await mapElement().ready;
const cloud = map.addPointCloud({ url: '../../vpc/paris.vpc', colorBy: 'classification', edl: true });
const stats = element('stats');

map.on('render', () => {
  stats.textContent = counters(cloud.stats());
});

/**
 * An EPT point cloud: the USGS's LiDAR of Los Angeles (2016, 75 billion points, 3DEP, public domain), an Entwine Point
 * Tile read by its `ept.json`, its nodes' LAZ files decoded in the workers. Downtown, colored by class.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the map awaited from
 * it (`ready`).
 */

import { defineIsardMap } from 'isard/element';
import { EPT_URL } from '../../shared/ept.ts';
import { mapElement } from '../../shared/page.ts';

defineIsardMap();

const map = await mapElement().ready;

map.addPointCloud({ url: EPT_URL, colorBy: 'classification', edl: true, pointBudget: 2_000_000 });

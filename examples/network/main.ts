/** Travel times on hover: the map, over PLAN.IGN; what is drawn on it is in scene.ts */
import { GeoMap } from 'isard';
import { element } from '../shared/page.ts';
import { show } from './scene.ts';

const map = await GeoMap.create(element('map'), {
  center: [2.425, 48.846],
  zoom: 15,
  basemap: 'ign-plan-grey-vector',
  projection: 'mercator',
});

await show(map);

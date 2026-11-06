/**
 * Models along paths: Cesium's milk trucks going round the Place Charles-de-Gaulle at 30 km/h, each along its path at
 * the map's time (`ModelInstance.path`), turned along it, the clock running a lap again and again (`play`). A truck
 * picked is followed by the camera (`position`, at each `'time'` event).
 */
import { GeoMap } from 'isard';
import { CAMERA, INSTANCES, LAP, TRUCK } from '../shared/model-paths.ts';
import { element } from '../shared/page.ts';

const map = await GeoMap.create(element('map'), { ...CAMERA, time: 0, basemap: 'ign-ortho', projection: 'mercator' });
const trucks = map.addModels({ url: TRUCK, instances: INSTANCES });
let followed: number | undefined;

map.play({ range: [0, LAP], speed: 1 });
map.on('click', async ({ point }) => {
  const hit = await map.pickFeature(point, { layers: [trucks], radius: 6 });

  followed = hit?.index;
  element('info').textContent =
    followed === undefined ? 'Click a truck to follow it' : `Following truck ${followed + 1}`;
});
map.on('time', () => {
  const at = followed === undefined ? undefined : trucks.position(followed);

  if (at) map.setCamera({ center: at.lonLat, bearing: at.heading });
});

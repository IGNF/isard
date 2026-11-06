/**
 * Models along paths: Cesium's milk trucks going round the Place Charles-de-Gaulle at 30 km/h and people walking round
 * the Arc de Triomphe, each along its path at the map's time (`ModelInstance.path`), turned along it, their animations
 * played with the clock (`animation`: the wheels, the steps), the clock running its loop again and again (`play`). A
 * truck picked is followed by the camera (`position`, at each `'time'` event).
 */
import { GeoMap } from 'isard';
import { CAMERA, INSTANCES, LOOP, STRIDE, TRUCK, WALKER, WALKING, WHEELS } from '../shared/model-paths.ts';
import { element } from '../shared/page.ts';

const map = await GeoMap.create(element('map'), { ...CAMERA, time: 0, basemap: 'ign-ortho', projection: 'mercator' });
const trucks = map.addModels({ url: TRUCK, instances: INSTANCES, animation: WHEELS });

map.addModels({ url: WALKER, instances: WALKING, animation: STRIDE });
let followed: number | undefined;

map.play({ range: [0, LOOP], speed: 1 });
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

/**
 * Models along paths: Cesium's milk trucks going round the Place Charles-de-Gaulle at 30 km/h, each along its path at
 * the map's time (`ModelInstance.path`), turned along it, the clock running a lap again and again (`play`). A truck
 * picked is followed by the camera (`position`, at each `'time'` event).
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the map awaited from
 * it (`ready`).
 */
import { defineIsardMap } from 'isard/element';
import { INSTANCES, LAP, TRUCK } from '../../shared/model-paths.ts';
import { element, mapElement } from '../../shared/page.ts';

defineIsardMap();

const map = await mapElement().ready;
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

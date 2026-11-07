/**
 * Models along paths: Cesium's milk trucks driving loops of a few blocks in the 8th arrondissement (OpenStreetMap's
 * streets) and people walking round the Arc de Triomphe, each along its path at the map's time (`ModelInstance.path`),
 * turned along it, their animations played with the clock (`animation`: the wheels, the steps), the clock running its
 * loop again and again (`play`). A truck picked is followed by the camera (`position`, at each `'time'` event). Over a
 * 3D vector map: OpenFreeMap's Liberty style as geometry, its buildings raised (the arch among them), the trees, lamps
 * and street names.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the map awaited from it
 * (`ready`).
 */
import { OPENFREEMAP_STYLES } from 'isard';
import { defineIsardMap } from 'isard/element';
import { CROWN, INSTANCES, LOOP, STRIDE, TRUCK, WALKER, WALKING, WHEELS } from '../../shared/model-paths.ts';
import { element, mapElement } from '../../shared/page.ts';

defineIsardMap();

const map = await mapElement().ready;
const tiles = map.vectorTiles({ style: OPENFREEMAP_STYLES.liberty });

// The city as geometry: the buildings with roofs generated from their outlines, opaque; its trees, lamps and names
tiles.vectors({ roofs: 'generated' }).setPaintProperty('building-3d', 'fill-extrusion-opacity', 1);
tiles.trees({ colors: { crown: CROWN } });
tiles.lamps();
tiles.labels();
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

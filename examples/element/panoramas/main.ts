/**
 * Panoramas: the oriented images of a vehicle's cameras (an immersive sample of Paris, rue Servandoni) projected
 * onto the scene around the panorama shown, the BD TOPO buildings raised to take them. From above, the panorama
 * colors its street; the page starts walking in, the eye at the cameras: the drag turns it, the wheel goes to the
 * nearest panorama ahead (or behind), a click on the street to the one nearest to the point clicked, Z and S to the
 * next and the previous ones.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the map awaited from
 * it (`ready`).
 */

import { bdtopoBuildings } from 'isard';
import { defineIsardMap } from 'isard/element';
import { element, mapElement } from '../../shared/page.ts';

const SAMPLE = 'https://raw.githubusercontent.com/iTowns/iTowns2-sample-data/master/immersive/exampleParis1';

defineIsardMap();

const map = await mapElement().ready;
map.addExtrusions(await bdtopoBuildings([2.331, 48.847, 2.338, 48.853], { defaultHeight: 10 }));

const panoramas = map.addPanoramas({
  url: 'https://www.itowns-project.org/itowns-sample-data-small/images/140616/Paris-140616_0740-{cameraId}-00001_0000{panoId}.jpg',
  orientationsUrl: `${SAMPLE}/panoramicsMetaDataParis.geojson`,
  calibrationUrl: `${SAMPLE}/cameraCalibration.json`,
  backgroundDistance: 1200,
});
// Straight in the street, at the first panorama
await panoramas.enter({ index: 0 });

const walk = element('walk', HTMLButtonElement);
let walking = true;
walk.textContent = 'Leave';
const where = () => {
  const pano = panoramas.current;

  element('where').textContent = pano ? `panorama ${pano.index + 1} of ${panoramas.list.length}` : '';
};
walk.addEventListener('click', async () => {
  walking = !walking;
  walk.textContent = walking ? 'Leave' : 'Walk in';
  if (walking) await panoramas.enter({ index: panoramas.current?.index ?? 0 });
  else {
    // Read before `exit`, which shows none
    const index = panoramas.current?.index ?? 0;

    panoramas.exit();
    await panoramas.show(index);
  }
  where();
});
map.on('click', () => setTimeout(where, 0));
map.getContainer().addEventListener('keyup', where);
where();

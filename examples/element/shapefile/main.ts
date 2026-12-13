/**
 * A Shapefile: the communes around Lyon from the IGN's ADMIN EXPRESS, a zipped Shapefile in Lambert-93
 * (read by the layers from its URL, reprojected from its `.prj`), colored by their population; a Shapefile dropped on the map added
 * the same way.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the map awaited from
 * it (`ready`).
 */

import { IGN_ATTRIBUTION } from 'isard';
import { defineIsardMap } from 'isard/element';
import { mapElement } from '../../shared/page.ts';
import { boundsOf, type Commune, RAMP, shapefilesOf } from '../../shared/shapefile.ts';

const view = mapElement();

view.options = {
  // The communes are the IGN's data
  attributionControl: { customAttribution: IGN_ATTRIBUTION },
};
defineIsardMap();

const map = await view.ready;

const communes = { url: '../../shapefile/communes-lyon.zip', format: 'shapefile' } as const;
const fills = map.addFills<Commune>({ data: communes, color: '#999', opacity: 0.6, ramp: RAMP });

map.addLines({
  data: communes,
  color: '#fff',
  width: [
    [9, 0.5],
    [14, 2],
  ],
});

await fills.whenLoaded();

fills.setValues(Float32Array.from(fills.features(), (f) => f.properties.population));
map.addSymbols({
  data: fills.features(),
  text: (p) => p.nom_offici,
  size: [
    [10, 10],
    [14, 14],
  ],
  color: '#1d2433',
  haloColor: '#fff',
  haloWidth: 1.5,
  minZoom: 10.5,
});

window.addEventListener('dragover', (event) => event.preventDefault());
window.addEventListener('drop', (event) => {
  event.preventDefault();
  shapefilesOf(event.dataTransfer?.files ?? []).forEach(async (read) => {
    const added = map.addFills({ data: await read, color: '#2f7fc4', opacity: 0.35 });

    await added.whenLoaded();

    const bounds = boundsOf(added.features());

    if (bounds) map.fitBounds(bounds, { padding: 40 });
  });
});

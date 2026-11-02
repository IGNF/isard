/**
 * Find a building: an address typed (the Géoplateforme's completion: `geoplateformeGeocode`), the building there found
 * in the BD TOPO (its WFS around the address's point: its footprint, its ground's altitude, its height), framed from
 * its ground to its roof (`fitBounds` with a box in space), the tiles of Bâtiments 3D over it loaded to their finest
 * level, whether in view yet or not (`refine`), the building found in them by its BD TOPO id (`find`) and colored
 * (`featureColor`).
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the others its
 * `options`, the map awaited from it (`ready`).
 */

import { batiments3d, type GeocodedPlace, geoplateformeGeocode } from 'isard';
import { defineIsardMap } from 'isard/element';
import { HIGHLIGHT } from '../../shared/buildings.ts';
import { buildingAt } from '../../shared/find-building.ts';
import { element, mapElement } from '../../shared/page.ts';

const view = mapElement();

view.options = {
  // The ground at its altitude (the IGN's RGE ALTI): the buildings' heights are altitudes
  terrain: { model: 'ign' },
};
defineIsardMap();

const map = await view.ready;
const buildings = map.addTiles3d(batiments3d({ color: '#d0d0d0' }));
const search = element('search', HTMLInputElement);
const places = element('places');
const status = element('status');

/** Frames the building at a place, loads its tiles to their finest level, then finds and colors it */
const show = async ({ label, lonLat }: GeocodedPlace) => {
  search.value = label;
  places.replaceChildren();
  status.textContent = 'Looking for the building…';

  const building = await buildingAt(lonLat, (at) => map.geoidHeight(at));

  if (!building) {
    status.textContent = 'No building of the BD TOPO there.';

    return;
  }

  const isIt = (properties: Record<string, unknown>) => properties.cleabs === building.cleabs;

  status.textContent = `${building.use}, ${building.height.toFixed(0)} m: loading its tiles…`;
  map.fitBounds(building.box, { pitch: 55, padding: 80, fly: true });
  await buildings.refine(building.box);
  buildings.setStyle({ featureColor: (properties) => (isIt(properties) ? HIGHLIGHT : undefined) });
  status.textContent = `${building.use}, ${building.height.toFixed(0)} m: ${buildings.find(isIt) ? 'found' : 'not'} in Bâtiments 3D.`;
};

// The places matching what is typed, the last asked only
const asking: { current?: AbortController } = {};

search.addEventListener('input', () => {
  asking.current?.abort();
  asking.current = new AbortController();
  geoplateformeGeocode(search.value, { count: 6, signal: asking.current.signal })
    .then((found) => {
      places.replaceChildren(
        ...found.map((place) => {
          const item = document.createElement('li');
          const button = document.createElement('button');

          button.type = 'button';
          button.textContent = place.label;
          button.addEventListener('click', () => {
            show(place).catch((error: unknown) => {
              status.textContent = String(error);
            });
          });
          item.append(button);

          return item;
        }),
      );
    })
    .catch(() => undefined);
});

/**
 * OGC API - Features: the municipalities of a district of North Rhine-Westphalia from an OGC API - Features service
 * (the Land's cadastre, Geobasis NRW). The district chosen asks for its municipalities only, filtered by the server (a
 * CQL2 filter, Part 3: `art = 'Gemeinde' AND ueboname = 'Kleve'`), its pages followed by their `next` links
 * (`ogcFeatures`); drawn as fills and their outlines, a municipality clicked giving its properties.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the map awaited from
 * it (`ready`).
 */

import { ogcFeatures } from 'isard';
import { defineIsardMap } from 'isard/element';
import { Popup } from 'isard/ui';
import { COLLECTION, DISTRICTS, MUNICIPALITY_COLOR, municipalitiesOf, NRW_CADASTRE } from '../../shared/ogcapi.ts';
import { element, mapElement } from '../../shared/page.ts';

defineIsardMap();

const map = await mapElement().ready;
const empty = { type: 'FeatureCollection' as const, features: [] };
const fills = map.addFills({ data: empty, color: MUNICIPALITY_COLOR, opacity: 0.45 });
const outlines = map.addLines({ data: empty, color: MUNICIPALITY_COLOR, width: 1 });
const select = element('district', HTMLSelectElement);
const status = element('status');

/** The municipalities of a district, filtered by the server */
const show = async (district: string) => {
  status.textContent = 'Asking the service…';

  const municipalities = await ogcFeatures(NRW_CADASTRE, COLLECTION, { filter: municipalitiesOf(district) });

  fills.setData(municipalities);
  outlines.setData(municipalities);
  status.textContent = `${municipalities.features.length} municipalities in ${district}.`;
};

select.append(...DISTRICTS.map((district) => new Option(district, district)));
select.addEventListener('change', () => {
  show(select.value).catch((error: unknown) => {
    status.textContent = String(error);
  });
});
await show(DISTRICTS[0] ?? 'Hochsauerlandkreis');

const popup = new Popup({ maxWidth: '260px' });

map.on('click', async ({ point, lonLat }) => {
  const hit = await map.pickFeature(point, { layers: [fills] });
  const properties = hit?.feature?.properties;

  if (!properties || !lonLat) {
    popup.remove();

    return;
  }

  const table = document.createElement('table');

  ['name', 'art', 'ags', 'ueboname'].forEach((name) => {
    const value = properties[name];

    if (value === undefined || value === null) return;

    const row = table.insertRow();

    row.insertCell().textContent = name;
    row.insertCell().textContent = String(value);
  });
  popup.setLonLat(lonLat).setDOMContent(table).addTo(map);
});

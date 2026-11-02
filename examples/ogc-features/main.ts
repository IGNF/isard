/**
 * OGC API - Features: the vineyards of Rhineland-Palatinate from an OGC API - Features service (ldproxy's
 * demonstration). The wine region chosen asks for its vineyards only, filtered by the server (a CQL2 filter, Part 3:
 * `region = 'Mosel'`), its pages followed by their `next` links (`ogcFeatures`); drawn as fills and their outlines, a
 * vineyard clicked giving its properties.
 */
import { GeoMap, ogcFeatures, Popup } from 'isard';
import { COLLECTION, REGIONS, VINEYARDS, WINE } from '../shared/ogcapi.ts';
import { element } from '../shared/page.ts';

const map = await GeoMap.create(element('map'), {
  center: [7.45, 49.85],
  zoom: 8.2,
  basemap: 'osm-positron',
  projection: 'mercator',
});
const empty = { type: 'FeatureCollection' as const, features: [] };
const fills = map.addFills({ data: empty, color: WINE, opacity: 0.45 });
const outlines = map.addLines({ data: empty, color: WINE, width: 1 });
const select = element('region', HTMLSelectElement);
const status = element('status');

/** The vineyards of a region, filtered by the server */
const show = async (region: string) => {
  status.textContent = 'Asking the service…';

  const vineyards = await ogcFeatures(VINEYARDS, COLLECTION, { filter: `region = '${region}'` });

  fills.setData(vineyards);
  outlines.setData(vineyards);
  status.textContent = `${vineyards.features.length} vineyards in ${region}.`;
};

select.append(...REGIONS.map((region) => new Option(region, region)));
select.addEventListener('change', () => {
  show(select.value).catch((error: unknown) => {
    status.textContent = String(error);
  });
});
await show(REGIONS[0] ?? 'Mosel');

const popup = new Popup({ maxWidth: '260px' });

map.on('click', async ({ point, lonLat }) => {
  const hit = await map.pickFeature(point, { layers: [fills] });
  const properties = hit?.feature?.properties;

  if (!properties || !lonLat) {
    popup.remove();

    return;
  }

  const table = document.createElement('table');

  ['name', 'village', 'cluster', 'subregion', 'area_ha'].forEach((name) => {
    const value = properties[name];

    if (value === undefined || value === null) return;

    const row = table.insertRow();

    row.insertCell().textContent = name;
    row.insertCell().textContent = String(value);
  });
  popup.setLonLat(lonLat).setDOMContent(table).addTo(map);
});

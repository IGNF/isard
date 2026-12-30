/**
 * Overseas in UTM: a French overseas territory drawn flat in its own grid (`projection: 'EPSG:5490'`, the Antilles'
 * UTM 20 N; French Guiana's, Réunion's, Mayotte's), as iTowns' `PlanarView` draws it: PLAN IGN over the IGN's relief,
 * the grid's kilometres (`addCrsGrid`), the pointer's coordinates in it, the compass facing its north. Another
 * territory, another page (`?territory=reunion`): the map made in its projection.
 */
import { GeoMap } from 'isard';
import { IGN_ATTRIBUTION } from 'isard/geoplateforme';
import { CoordinatesControl, NavigationControl } from 'isard/ui';
import { TERRITORIES, territoryOf } from '../shared/overseas.ts';
import { element } from '../shared/page.ts';

const name = territoryOf(location.search);
const { projection, center, zoom, pitch, bearing } = TERRITORIES[name];
const map = await GeoMap.create(element('map'), {
  center,
  zoom,
  pitch,
  bearing,
  projection,
  basemap: 'ign-plan',
  terrain: { model: 'ign', exaggeration: 1.5 },
  attributionControl: { customAttribution: IGN_ATTRIBUTION },
});

// Its grid: the kilometres, the pointer's coordinates (a click copies them), the compass facing its north
map.addCrsGrid({ crs: projection });
map.addControl(new NavigationControl({ visualizePitch: true, north: projection }), 'top-right');
map.addControl(new CoordinatesControl({ crs: projection }), 'bottom-left');

const select = element('territory');

if (select instanceof HTMLSelectElement) {
  select.value = name;
  select.addEventListener('change', () => {
    location.search = `?territory=${select.value}`;
  });
}

/**
 * Overseas in UTM: Guadeloupe drawn flat in the Antilles' grid (`projection="EPSG:5490"`, UTM 20 N), as iTowns'
 * `PlanarView` draws it: PLAN IGN over the IGN's relief, the grid's kilometres (`addCrsGrid`), the pointer's
 * coordinates in it, the compass facing its north.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the others `options`
 * set before, the map awaited from it (`ready`).
 */

import { defineIsardMap } from 'isard/element';
import { IGN_ATTRIBUTION } from 'isard/geoplateforme';
import { CoordinatesControl, NavigationControl } from 'isard/ui';
import { mapElement } from '../../shared/page.ts';

const view = mapElement();

view.options = {
  terrain: { model: 'ign', exaggeration: 1.5 },
  attributionControl: { customAttribution: IGN_ATTRIBUTION },
};
defineIsardMap();

const map = await view.ready;

map.addCrsGrid({ crs: 'EPSG:5490' });
map.addControl(new NavigationControl({ visualizePitch: true, north: 'EPSG:5490' }), 'top-right');
map.addControl(new CoordinatesControl({ crs: 'EPSG:5490' }), 'bottom-left');

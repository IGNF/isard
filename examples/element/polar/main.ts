/**
 * A polar view (#252): the map drawn flat in NSIDC's north polar stereographic projection, its grid in kilometres,
 * the pointer's coordinates in it, the compass facing its north.
 *
 * As a web component: `<isard-map>` in the page (index.html), its options as attributes (`projection` among them),
 * the map awaited from it (`ready`).
 */

import { defineIsardMap } from 'isard/element';
import { CoordinatesControl, NavigationControl } from 'isard/ui';
import { mapElement } from '../../shared/page.ts';
import { POLAR } from '../../shared/polar.ts';

defineIsardMap();

const map = await mapElement().ready;

map.addCrsGrid({ crs: POLAR });
map.addControl(new NavigationControl({ north: POLAR }), 'top-right');
map.addControl(new CoordinatesControl({ crs: POLAR, label: 'EPSG:3413' }), 'bottom-left');

/**
 * A polar view (#252): the map drawn flat in a polar stereographic projection (`projection: 'EPSG:3413'`, NSIDC's
 * north), Greenland as the Arctic's maps draw it, the meridians running to the pole. Its grid in kilometres
 * (`addCrsGrid`), straight in it; the pointer's coordinates in it; the compass facing its north. The data stays Web
 * Mercator's: past 85° of latitude, the pole left blank.
 */
import { GeoMap } from 'isard';
import { CoordinatesControl, NavigationControl } from 'isard/ui';
import { element } from '../shared/page.ts';
import { CAMERA, POLAR } from '../shared/polar.ts';

const map = await GeoMap.create(element('map'), { ...CAMERA, projection: POLAR });

map.addCrsGrid({ crs: POLAR });
map.addControl(new NavigationControl({ north: POLAR }), 'top-right');
map.addControl(new CoordinatesControl({ crs: POLAR, label: 'EPSG:3413' }), 'bottom-left');

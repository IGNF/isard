/**
 * A time for the map: the IGN's orthophotos through the decades over Marne-la-Vallée, from the fields of the 1950s to
 * Disneyland Paris and the town of Val d'Europe. The raster follows the map's time (`RasterOptions.time`: `{time}` in
 * its URL the period's layer), the time control runs the clock over 76 years (`TimeControl`, `play`); each period's
 * tiles drawn over the last until they are all there.
 */
import { GeoMap, IGN_ATTRIBUTION, TimeControl } from 'isard';
import { element } from '../shared/page.ts';
import { CAMERA, label, ORTHOS, RANGE, SPEED } from '../shared/time-series.ts';

const map = await GeoMap.create(element('map'), { ...CAMERA, time: RANGE[0], projection: 'mercator' });

map.addRaster({ ...ORTHOS, attribution: IGN_ATTRIBUTION });
map.addControl(new TimeControl({ range: RANGE, speed: SPEED, format: label }), 'bottom-left');
map.play();

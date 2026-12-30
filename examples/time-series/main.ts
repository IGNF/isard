/**
 * A time for the map: the IGN's orthophotos through the decades over Marne-la-Vallée, from the fields of the 1950s to
 * Disneyland Paris and the town of Val d'Europe. The raster follows the map's time (`RasterOptions.time`: `{time}` in
 * its URL the period's layer), the time control steps the clock through the periods, each shown in turn (`TimeControl`'s `steps`, `play`); each period's
 * tiles drawn over the last until they are all there.
 */
import { GeoMap, IGN_ATTRIBUTION } from 'isard';
import { TimeControl } from 'isard/ui';
import { element } from '../shared/page.ts';
import { CAMERA, HOLD, label, ORTHOS, START, STEPS } from '../shared/time-series.ts';

const map = await GeoMap.create(element('map'), { ...CAMERA, time: START, projection: 'mercator' });

map.addRaster({ ...ORTHOS, attribution: IGN_ATTRIBUTION });
map.addControl(new TimeControl({ steps: STEPS, hold: HOLD, format: label }), 'bottom-left');
map.play();

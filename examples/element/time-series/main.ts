/**
 * A time for the map: the IGN's orthophotos through the decades over Marne-la-Vallée, from the fields of the 1950s to
 * Disneyland Paris and the town of Val d'Europe. The raster follows the map's time (`RasterOptions.time`: `{time}` in
 * its URL the period's layer), the time control steps the clock through the periods, each shown in turn (`TimeControl`'s `steps`, `play`).
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the map awaited from
 * it (`ready`).
 */
import { IGN_ATTRIBUTION } from 'isard';
import { defineIsardMap } from 'isard/element';
import { TimeControl } from 'isard/ui';
import { mapElement } from '../../shared/page.ts';
import { HOLD, label, ORTHOS, START, STEPS } from '../../shared/time-series.ts';

defineIsardMap();

const map = await mapElement().ready;

map.setTime(START);
map.addRaster({ ...ORTHOS, attribution: IGN_ATTRIBUTION });
map.addControl(new TimeControl({ steps: STEPS, hold: HOLD, format: label }), 'bottom-left');
map.play();

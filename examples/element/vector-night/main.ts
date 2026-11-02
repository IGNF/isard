/**
 * Paris by night: the 3D vector map of OpenFreeMap's Liberty style (`vectors()`, `trees()`, `labels()`) once the sun
 * has set (`setSun` with a date of the night): the scene in the blue of the night, the windows of the buildings lit
 * floor by floor, the streets glowing, the labels over them. A clock goes through the day (its hour hand dragged, or
 * the day let run): the night falls by itself as the sun sets, the lights coming on (or `night` sets it by hand).
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the others its
 * `options`, the map awaited from it (`ready`).
 */

import { OPENFREEMAP_STYLES } from 'isard';
import { defineIsardMap } from 'isard/element';
import { clock } from '../../shared/clock.ts';
import { element, mapElement } from '../../shared/page.ts';

const view = mapElement();

view.options = {
  // The 21st of June, 23:30 in Paris
  sun: { date: new Date('2026-06-21T21:30:00Z') },
};
defineIsardMap();

const map = await view.ready;

// The 21st of June in Paris (UTC + 2) at the clock's hour: the sun where it stands then, the night after it sets
clock(element('clock'), {
  hour: 23.5,
  label: '21 June',
  onChange: (hour) => map.setSun({ date: new Date(Date.UTC(2026, 5, 21, 0, Math.round((hour - 2) * 60))) }),
});
const tiles = map.vectorTiles({ style: OPENFREEMAP_STYLES.liberty });

const city = tiles.vectors({ roofs: 'generated' });

// The buildings opaque: the style's let the streets and their labels show through them (`fill-extrusion-opacity` 0.8)
city.setPaintProperty('building-3d', 'fill-extrusion-opacity', 1);
tiles.trees({ colors: { crown: [0.2, 0.42, 0.12, 1] } });
tiles.lamps();
tiles.furniture();
tiles.labels();

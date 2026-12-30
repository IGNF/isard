/** A map: the default basemap (OpenFreeMap's Positron, OpenStreetMap data), the navigation control, a marker with its
 * popup
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the others its
 * `options`, the map awaited from it (`ready`).
 */

import { defineIsardMap } from 'isard/element';
import { Marker, NavigationControl, Popup } from 'isard/ui';
import { mapElement } from '../../shared/page.ts';

const VINCENNES: [number, number] = [2.4358, 48.8427];

const view = mapElement();

view.options = {
  center: VINCENNES,
};
defineIsardMap();

const map = await view.ready;
map.addControl(new NavigationControl({ visualizePitch: true }), 'top-right');

const popup = new Popup().setHTML('<b>Château de Vincennes</b><br>Drag the marker, or click the map');
const marker = new Marker({ draggable: true }).setLonLat(VINCENNES).setPopup(popup).addTo(map);

// A click elsewhere moves the marker there, a short flight follows it
map.on('click', ({ lonLat }) => {
  if (!lonLat) return;
  marker.setLonLat(lonLat);
  map.easeTo({ center: lonLat }, 500);
});

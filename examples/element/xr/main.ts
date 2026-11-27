/**
 * Immersive views (WebXR): the 3D vector map of Paris in a headset (`map.enterXR('immersive-vr')`) or laid on a table
 * (`'immersive-ar'`), through WebGPU where the browser binds WebXR to it (`XRGPUBinding`).
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the map awaited from it
 * (`ready`).
 */
import { GeoMap, OPENFREEMAP_STYLES } from 'isard';
import { defineIsardMap } from 'isard/element';
import { element, mapElement } from '../../shared/page.ts';
import { SESSIONS, toggle } from '../../shared/xr.ts';

const view = mapElement();

defineIsardMap();

const map = await view.ready;
const tiles = map.vectorTiles({ style: OPENFREEMAP_STYLES.liberty });

tiles.vectors({ roofs: 'generated' }).setPaintProperty('building-3d', 'fill-extrusion-opacity', 1);
tiles.trees();
tiles.labels();

const buttons = element('buttons');
const running = {};

for (const session of SESSIONS) {
  if (!(await GeoMap.xrSupported(session.mode))) continue;

  const button = document.createElement('button');

  button.type = 'button';
  button.textContent = session.label;
  button.addEventListener('click', () => {
    toggle(map, session, running, (text) => {
      button.textContent = text;
    }).catch((error: unknown) => console.error(error));
  });
  buttons.append(button, ' ');
}
if (!buttons.childElementCount) buttons.textContent = 'This browser offers no immersive session.';

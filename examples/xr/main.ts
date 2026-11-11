/**
 * Immersive views (WebXR): the 3D vector map of Paris in a headset (`map.enterXR('immersive-vr')`: standing on the
 * parvis of Notre-Dame, the city round you at 1:1) or laid in the room (`'immersive-ar'`: on a table at 1:2000, through
 * a phone's or a headset's cameras). A session draws through the WebGL2 fallback: the map is made with
 * `renderer: 'webgl2'`. Each button shows where the browser offers its mode (`GeoMap.xrSupported`).
 */
import { GeoMap, OPENFREEMAP_STYLES } from 'isard';
import { element } from '../shared/page.ts';
import { CAMERA, SESSIONS, toggle } from '../shared/xr.ts';

const map = await GeoMap.create(element('map'), {
  ...CAMERA,
  projection: 'mercator',
  basemap: 'none',
  renderer: 'webgl2',
});
const tiles = map.vectorTiles({ style: OPENFREEMAP_STYLES.liberty });

// The city as geometry, its buildings raised, roofed and opaque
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

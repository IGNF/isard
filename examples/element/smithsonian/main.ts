/**
 * A museum piece: the Space Shuttle Discovery as the Smithsonian scanned it (Smithsonian 3D, CC0: a Draco-compressed
 * GLB of 150,000 triangles and textures 2048 pixels across, next to the page), at full size on the apron of the
 * Steven F. Udvar-Hazy Center, in Virginia, whose hangar keeps it; the museum and its surroundings from OpenFreeMap's
 * Liberty style as geometry (`vectors()`), in the light of a spring afternoon. The shuttle under the cursor is
 * picked.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the others its
 * `options`, the map awaited from it (`ready`).
 */

import { OPENFREEMAP_STYLES } from 'isard';
import { defineIsardMap } from 'isard/element';
import { element, mapElement } from '../../shared/page.ts';

const view = mapElement();

view.options = {
  // A spring afternoon in Virginia: the shuttle's shadow on the apron
  sun: { date: new Date('2026-04-12T19:00:00Z') },
};
defineIsardMap();

const map = await view.ready;

const tiles = map.vectorTiles({ style: OPENFREEMAP_STYLES.liberty });

tiles.vectors({ roofs: 'generated' });
tiles.labels();

// The scan stands on its belly along its z axis: pitched up a quarter turn, its nose to the north-east
const shuttle = map.addModels({
  url: '../../smithsonian/discovery.glb',
  instances: [{ lonLat: [-77.4427, 38.91228], heading: 30, pitch: 90 }],
});

map.hoverPicking = { layers: [shuttle], radius: 4 };
map.on('hoverfeature', ({ hit }) => {
  element('info').textContent = hit ? 'Orbiter OV-103, Discovery: 39 flights, 1984 to 2011' : ' ';
});

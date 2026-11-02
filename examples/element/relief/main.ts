/**
 * Relief and a ground shader: the IGN terrain model (RGE ALTI) and PLAN.IGN with its hillshade under the Mont Blanc,
 * from the Géoplateforme, a sky and fog, and a fragment shader of the
 * page run over the ground itself (rings every 500 m around the cursor), so that it lies on the mountains exactly as
 * the basemap does. The shader gets the Mercator offset of each pixel from its anchor, exact at any zoom.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the others its
 * `options`, the map awaited from it (`ready`).
 */

import { defineIsardMap } from 'isard/element';
import { mapElement } from '../../shared/page.ts';

const MONT_BLANC: [number, number] = [6.8652, 45.8326];

const view = mapElement();

view.options = {
  terrain: { model: 'ign', exaggeration: 1.5 },
  atmosphere: {},
};
defineIsardMap();

const map = await view.ready;

const rings = map.addGround({
  anchor: MONT_BLANC,
  code: `
    fn ground(offset: vec2f) -> vec4f {
      // Mercator metres from the cursor, then ground metres (Web Mercator stretches by 1 / cos(latitude))
      let d = length((offset - u.cursor) * ISARD_CIRCUMFERENCE) * u.metres;
      // Distance to the nearest ring, metres; lines two pixels wide whatever the zoom (fwidth: metres per pixel)
      let w = fwidth(d);
      let ring = abs(fract(d / 500.0 + 0.5) - 0.5) * 500.0;
      let line = 1.0 - smoothstep(w, 2.0 * w, ring);
      let fade = max(1.0 - d / 3000.0, 0.0);
      let a = max(line * 0.95, 0.18) * fade;
      return vec4f(vec3f(0.95, 0.35, 0.15) * a, a);
    }`,
  uniforms: { cursor: [0, 0], metres: Math.cos((MONT_BLANC[1] * Math.PI) / 180) },
});

const merc = ([lon, lat]: [number, number]) => [
  (lon + 180) / 360,
  0.5 - Math.log(Math.tan(Math.PI / 4 + (lat * Math.PI) / 360)) / (2 * Math.PI),
];
const [ax, ay] = merc(MONT_BLANC);
map.on('hover', ({ lonLat }) => {
  if (!lonLat) return;

  const [x, y] = merc(lonLat);

  rings.setUniform('cursor', [(x ?? 0) - (ax ?? 0), (y ?? 0) - (ay ?? 0)]);
});

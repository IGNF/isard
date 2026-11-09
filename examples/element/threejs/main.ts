/**
 * three.js in the map: a three.js scene drawn at its place among the layers (`isard/three`), in the '3d' mode: the
 * IGN's BD TOPO buildings (Géoplateforme WFS), raised to their height, hide the objects passing behind them. The scene
 * is laid out in metres around an anchor (x east, y north, z up), the camera the map's at each frame. Through three's
 * WebGPU renderer where the map draws through WebGPU, its WebGL renderer on the WebGL2 fallback. A click names what
 * is under it: the scene's objects picked as the map's features (`map.pickFeature`).
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the others its
 * `options`, the map awaited from it (`ready`).
 */

import { geoplateformeWfs } from 'isard';
import { defineIsardMap } from 'isard/element';
import { addThreeLayer } from 'isard/three';
import { element, mapElement } from '../../shared/page.ts';
import { ANCHOR, BOX, makeScene, pickedName, still } from '../../shared/threejs.ts';

const view = mapElement();

view.options = {
  center: ANCHOR,
};
defineIsardMap();

const map = await view.ready;
const buildings = await geoplateformeWfs<{ hauteur: number | null }>('BDTOPO_V3:batiment', BOX);

map.addExtrusions({ data: buildings, height: (p) => p.hauteur ?? 6, color: '#d9d6cc' });

const { scene, animate } = makeScene();
const three = addThreeLayer(map, { scene, anchor: ANCHOR, id: 'three' });

// What is under a click, named: the scene's objects picked as the map's features, a building before them hiding them
map.on('click', async ({ point }) => {
  element('picked').textContent = pickedName(await map.pickFeature(point), three);
});

// Animated: the scene moved and a frame asked for every frame
const tick = () => {
  animate(performance.now() / 1000);
  map.requestRender();
  requestAnimationFrame(tick);
};
if (!still) requestAnimationFrame(tick);

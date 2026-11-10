/**
 * glTF models: a wind turbine (a small GLB next to the page) drawn at a row of positions on the IGN relief, one
 * instanced draw, each instance standing on the ground and facing the wind; Kenney's van (Car Kit, CC0) from
 * isard-data; Khronos' morphing cube, its morph targets' weights played. Models load with the engine that draws the 3D Tiles; the instance under the cursor is
 * picked.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the others its
 * `options`, the map awaited from it (`ready`).
 */

import type { ModelInstance } from 'isard';
import { defineIsardMap } from 'isard/element';
import { element, mapElement } from '../../shared/page.ts';

const view = mapElement();

view.options = {
  terrain: { model: 'ign', exaggeration: 1.5, maxZoom: 14 },
};
defineIsardMap();

const map = await view.ready;

// A row of turbines across the plateau, 250 m apart, the rotors facing the south-west wind
const turbines: ModelInstance[] = Array.from({ length: 7 }, (_, i) => ({
  lonLat: [2.7955 + i * 0.0025, 44.183 + i * 0.0013],
  heading: 225,
  scale: 0.9 + 0.05 * (i % 3),
}));
const farm = map.addModels({ url: '../../models/wind-turbine.glb', instances: turbines });

const vans = map.addModels({
  url: 'https://cdn.jsdelivr.net/gh/graffkevin/isard-data@v6/van/van.glb',
  instances: [0, 1, 2].map((i) => ({ lonLat: [2.7992 + i * 0.0003, 44.1846 + i * 0.00015], heading: 60, scale: 3 })),
});

// Khronos' morphing cube (CC0): its morph targets' weights played (its faces swelling and flattening)
map.addModels({
  url: 'https://raw.githubusercontent.com/KhronosGroup/glTF-Sample-Assets/main/Models/AnimatedMorphCube/glTF-Binary/AnimatedMorphCube.glb',
  instances: [{ lonLat: [2.8006, 44.1852], heading: 30, scale: 12 }],
  animation: { speed: 1 },
});

map.hoverPicking = { layers: [farm, vans], radius: 4 };
map.on('hoverfeature', ({ hit }) => {
  element('info').textContent = hit ? `${hit.layer === farm ? 'Turbine' : 'Van'} ${hit.index + 1}` : ' ';
});

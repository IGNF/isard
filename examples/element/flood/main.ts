/**
 * Rising water: the Seine rising through Paris, its water painted over the ground by a ground shader from the IGN's
 * terrain model (RGE ALTI, read once as a grid of altitudes) wherever a level stands over it, coloured by its depth,
 * the BD TOPO buildings standing in it. A slider sets the level on the Austerlitz scale, as Paris reads the Seine;
 * buttons take the usual level and the floods of 2016 and 1910. The flooded area and the depth under the cursor come
 * from the same grid. The level is flat (a "bathtub" model, see `shared/flood.ts`).
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the others its
 * `options`, the map awaited from it (`ready`).
 */

import { PLAN_STYLES } from 'isard';
import { defineIsardMap } from 'isard/element';
import { depthAt, depthText, floodedArea, LEVELS, loadTerrain, SCALE_ZERO, waterLayer } from '../../shared/flood.ts';
import { element, mapElement } from '../../shared/page.ts';

const view = mapElement();

view.options = {
  terrain: { model: 'ign' },
};
defineIsardMap();

const map = await view.ready;

// The BD TOPO buildings (bati_surf, which the style draws flat) raised to their height;
// their surfaces without a height (cemeteries, sports grounds) left out
map.vectorTiles({ style: PLAN_STYLES.grey }).vectors({
  layers: () => false,
  extraLayers: [
    {
      id: 'buildings',
      type: 'fill-extrusion',
      'source-layer': 'bati_surf',
      filter: ['>', ['coalesce', ['get', 'hauteur'], 0], 0],
      paint: { 'fill-extrusion-color': '#e4e1d8', 'fill-extrusion-height': ['get', 'hauteur'] },
    },
  ],
});

const terrain = await loadTerrain();
const slider = element('level');
const state = { scale: Number(slider instanceof HTMLInputElement ? slider.value : 6.1) };
const water = map.addGround(waterLayer(terrain, SCALE_ZERO + state.scale));

/** The level shown: the water, its value in words, the area under it */
const show = () => {
  const level = SCALE_ZERO + state.scale;

  water.setUniform('level', level);
  element('scale').textContent = `${state.scale.toFixed(2)} m`;
  element('ngf').textContent = `${level.toFixed(2)} m`;
  element('area').textContent = `${floodedArea(terrain, level).toFixed(1)} km²`;
};

slider.addEventListener('input', () => {
  state.scale = slider instanceof HTMLInputElement ? Number(slider.value) : state.scale;
  show();
});
LEVELS.forEach(({ name, scale }) => {
  const button = document.createElement('button');

  button.type = 'button';
  button.textContent = name;
  button.addEventListener('click', () => {
    state.scale = scale;
    if (slider instanceof HTMLInputElement) slider.value = String(scale);
    show();
  });
  element('levels').append(button);
});
map.on('hover', ({ lonLat }) => {
  const depth = lonLat && depthAt(terrain, lonLat, SCALE_ZERO + state.scale);

  element('depth').textContent = depthText(depth);
});
show();

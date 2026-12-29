/**
 * Measure: lengths, areas and heights in space on what is drawn, the roofs of Bâtiments 3D (3D Tiles) as the IGN
 * relief, around the Tour Montparnasse. A click picks the point the scene shows there (`map.pickSurface`: its
 * position and its height above the relief, whatever the layer); its altitude is the relief's (`map.altitudeAboveSea`)
 * and that height. By mode, the points make a line (each segment's length in space and rise), a polygon (its area on the
 * ground and in space: a sloping roof's own surface, its perimeter) or each one a height (its line down to the
 * ground). What is measured is drawn in space (`addLines` with `altitudeReference: 'ground'`), hidden by the buildings
 * in front of it, and labelled over the map in SVG, placed again at each frame (`map.project` at their height). Built
 * on the map's API alone: an application's tool, not a layer of the engine.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the others its
 * `options`, the map awaited from it (`ready`).
 */

import { batiments3d, OPENFREEMAP_STYLES } from 'isard';
import { defineIsardMap } from 'isard/element';
import { drawLabels, figuresText, type MeasuredPoint, type MeasureMode, pathOf } from '../../shared/measure.ts';
import { element, mapElement } from '../../shared/page.ts';

const view = mapElement();

view.options = {
  // The ground at its altitude (the IGN's RGE ALTI): the buildings' heights are altitudes
  terrain: { model: 'ign' },
};
defineIsardMap();

const map = await view.ready;
const tiles = map.vectorTiles({ style: OPENFREEMAP_STYLES.liberty });

tiles.vectors({ buildings3d: batiments3d({ color: '#ddd8cc' }) });
tiles.labels();

const points: MeasuredPoint[] = [];
const measuring: { mode: MeasureMode } = { mode: 'distance' };

/** What each mode asks for */
const HELP: Record<MeasureMode, string> = {
  distance:
    'Click points on the roofs, the walls or the ground: each segment gives its length in space, and how much it climbs.',
  area: 'Click the corners of a roof, a square or a courtyard: its area on the ground, and in space (a sloping roof).',
  height: 'Click a point: its height above the ground under it. The top of the Tour Montparnasse, a chimney, a tree.',
};
// A line in space, added after the buildings: those in front of it hide it
const line = map.addLines({ data: pathOf(points), color: '#ffcc33', width: 4, altitudeReference: 'ground' });
const found = document.getElementById('overlay');

if (!(found instanceof SVGSVGElement)) throw new Error('#overlay is not an SVG element');

const overlay = found;
/** The labels where the camera now shows the line */
const draw = () => drawLabels(overlay, points, (lonLat, height) => map.project(lonLat, height), measuring.mode);

/** The panel's figures, the line and its labels, after a point is added or taken away */
const update = () => {
  element('figures').textContent = figuresText(points, measuring.mode);
  line.setData(pathOf(points, measuring.mode));
  draw();
};

// A click picks what the scene shows under it: a roof, a wall, the relief (nothing over the sky)
map.on('click', ({ point }) => {
  const hit = map.pickSurface(point);

  if (!hit) return;
  points.push({ ...hit, altitude: (map.altitudeAboveSea(hit.lonLat) ?? 0) + hit.height });
  update();
});
// The labels follow the camera
map.on('render', draw);

element('undo', HTMLButtonElement).addEventListener('click', () => {
  points.pop();
  update();
});
element('clear', HTMLButtonElement).addEventListener('click', () => {
  points.length = 0;
  update();
});
// Another mode: its points start again
(['distance', 'area', 'height'] as const).forEach((mode) => {
  element(mode, HTMLButtonElement).addEventListener('click', () => {
    measuring.mode = mode;
    points.length = 0;
    (['distance', 'area', 'height'] as const).forEach((m) => {
      element(m).className = m === mode ? 'on' : '';
    });
    element('help').textContent = HELP[mode];
    update();
  });
});

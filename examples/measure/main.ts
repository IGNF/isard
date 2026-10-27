/**
 * Measure: lengths in space between points clicked on what is drawn, the roofs of Bâtiments 3D (3D Tiles) as the IGN
 * relief, around the Tour Montparnasse. A click picks the point the scene shows there (`map.pickSurface`: its
 * position and its height above the relief, whatever the layer); its altitude is the relief's (`map.elevationAt`) and
 * that height. The line is a line in space (`addLines` with `altitudeReference: 'ground'`: each point at its height
 * above the relief), hidden by the buildings in front of it; its points and each segment's length and rise are
 * labelled over the map in SVG, placed again at each frame (`map.project` at their height); the panel sums them up.
 * Built on the map's API alone: an application's tool, not a layer of the engine.
 */
import { batiments3d, GeoMap, OPENFREEMAP_STYLES } from 'isard';
import { drawLabels, figuresText, type MeasuredPoint, pathOf } from '../shared/measure.ts';
import { element } from '../shared/page.ts';

const map = await GeoMap.create(element('map'), {
  center: [2.3219, 48.8421],
  zoom: 16,
  pitch: 55,
  bearing: 30,
  basemap: 'none',
  // The ground at its altitude (the IGN's RGE ALTI): the buildings' heights are altitudes
  terrain: { model: 'ign' },
});
const tiles = map.vectorTiles({ style: OPENFREEMAP_STYLES.liberty });

tiles.vectors({ buildings3d: batiments3d({ color: '#ddd8cc' }) });
tiles.labels();

const points: MeasuredPoint[] = [];
// A line in space, added after the buildings: those in front of it hide it
const line = map.addLines({ data: pathOf(points), color: '#ffcc33', width: 4, altitudeReference: 'ground' });
const found = document.getElementById('overlay');

if (!(found instanceof SVGSVGElement)) throw new Error('#overlay is not an SVG element');

const overlay = found;
/** The labels where the camera now shows the line */
const draw = () => drawLabels(overlay, points, (lonLat, height) => map.project(lonLat, height));

/** The panel's figures, the line and its labels, after a point is added or taken away */
const update = () => {
  element('figures').textContent = figuresText(points);
  line.setData(pathOf(points));
  draw();
};

// A click picks what the scene shows under it: a roof, a wall, the relief (nothing over the sky)
map.on('click', ({ point }) => {
  const hit = map.pickSurface(point);

  if (!hit) return;
  points.push({ ...hit, altitude: (map.elevationAt(hit.lonLat) ?? 0) + hit.height });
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

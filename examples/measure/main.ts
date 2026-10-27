/**
 * Measure: lengths in space between points clicked on what is drawn, the roofs of Bâtiments 3D (3D Tiles) as the IGN
 * relief, around the Tour Montparnasse. A click picks the point the scene shows there (`map.pickSurface`: its
 * position and its height above the relief, whatever the layer); its altitude is the relief's (`map.elevationAt`) and
 * that height. The line is a line in space (`addLines` with `altitudeReference: 'ground'`: each point at its height
 * above the relief), hidden by the buildings in front of it; its points and each segment's length and rise are
 * labelled over the map in SVG, placed again at each frame (`map.project` at their height); the panel sums them up.
 * Built on the map's API alone: an application's tool, not a layer of the engine.
 */
import { batiments3d, type FeatureCollection, GeoMap, OPENFREEMAP_STYLES } from 'isard';
import { type MeasuredPoint, measureText, segments, totals } from '../shared/measure.ts';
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
/** The measured line from its points, each at its height above the relief; none under two points */
const pathOf = (measured: readonly MeasuredPoint[]): FeatureCollection => ({
  type: 'FeatureCollection',
  features:
    measured.length > 1
      ? [
          {
            type: 'Feature',
            properties: {},
            geometry: { type: 'LineString', coordinates: measured.map(({ lonLat, height }) => [...lonLat, height]) },
          },
        ]
      : [],
});
// A line in space, added after the buildings: those in front of it hide it
const line = map.addLines({ data: pathOf(points), color: '#ffcc33', width: 4, altitudeReference: 'ground' });
const found = document.getElementById('overlay');

if (!(found instanceof SVGSVGElement)) throw new Error('#overlay is not an SVG element');

const overlay = found;

/** An SVG element with its attributes */
const svg = <K extends keyof SVGElementTagNameMap>(tag: K, attributes: Record<string, string | number>) => {
  const created = document.createElementNS('http://www.w3.org/2000/svg', tag);

  Object.entries(attributes).forEach(([name, value]) => {
    created.setAttribute(name, String(value));
  });

  return created;
};

/** The labels where the camera now shows the line: its points, each segment's length and rise at its middle */
const draw = () => {
  const screen = points.map((p) => map.project(p.lonLat, p.height));
  const title = overlay.querySelector('title');

  overlay.replaceChildren(...(title ? [title] : []));

  const shown = screen.flatMap((s) => (s ? [s] : []));

  segments(points).forEach((s, i) => {
    const [a, b] = [screen[i], screen[i + 1]];

    if (!a || !b) return;

    const label = svg('text', { x: (a[0] + b[0]) / 2, y: (a[1] + b[1]) / 2 - 6 });

    label.textContent =
      Math.abs(s.rise) >= 0.5 ? `${measureText(s.length)} · ↕ ${measureText(s.rise)}` : measureText(s.length);
    overlay.append(label);
  });
  shown.forEach(([x, y]) => {
    overlay.append(svg('circle', { cx: x, cy: y, r: 5 }));
  });
};

/** What the panel says: nothing yet, a point's altitude, or the whole line */
const figures = (): string => {
  const [first] = points;
  const { length, ground, rise } = totals(points);

  if (!first) return 'No point yet';
  if (points.length === 1) {
    return `Altitude ${measureText(first.altitude)} (${measureText(first.height)} above the ground)`;
  }

  return `${measureText(length)} in space · ${measureText(ground)} along the ground · ↕ ${measureText(rise)} from the first point`;
};

/** The panel's figures and the line, after a point is added or taken away */
const update = () => {
  element('figures').textContent = figures();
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

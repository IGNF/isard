/**
 * Elevation profile: the relief along a line, from Chamonix (1,035 m) up to the Aiguille du Midi (3,842 m), over the
 * IGN's orthophotos and relief. The line lies on the relief (`addLines`), its two ends are pins to drag; the relief is
 * sampled along it (`map.altitudeAboveSea`, as fine as the relief tiles loaded there: sampled again when finer ones
 * arrive) and drawn as a chart, with the line's length, its lowest and highest points, what it climbs and descends. The cursor
 * over the chart puts a dot on the map at that point of the line.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the map awaited from
 * it (`ready`).
 */

import type { FeatureCollection, LonLat } from 'isard';
import { defineIsardMap } from 'isard/element';
import { Marker } from 'isard/ui';
import { element, mapElement } from '../../shared/page.ts';
import {
  CHART,
  chart,
  END,
  lengthText,
  type ProfilePoint,
  pointAt,
  START,
  sample,
  summary,
} from '../../shared/profile.ts';

defineIsardMap();

const map = await mapElement().ready;

const ends: [LonLat, LonLat] = [START, END];
const lineOf = ([a, b]: [LonLat, LonLat]): FeatureCollection => ({
  type: 'FeatureCollection',
  features: [{ type: 'Feature', properties: {}, geometry: { type: 'LineString', coordinates: [a, b] } }],
});
const pointOf = (at?: LonLat): FeatureCollection => ({
  type: 'FeatureCollection',
  features: at ? [{ type: 'Feature', properties: {}, geometry: { type: 'Point', coordinates: at } }] : [],
});
const line = map.addLines({ data: lineOf(ends), color: '#ffcc33', width: 4 });
const cursor = map.addCircles({ data: pointOf(), color: '#ffcc33', radius: 7, strokeColor: '#1d2433', strokeWidth: 2 });
const state: { points: ProfilePoint[] } = { points: [] };

/** The profile sampled again and drawn: the chart, the figures */
const draw = () => {
  state.points = sample(ends[0], ends[1], (at) => map.altitudeAboveSea(at));

  const { line: path, area } = chart(state.points);
  const { length, lowest, highest, climb, descent } = summary(state.points);

  part('line').setAttribute('d', path);
  part('area').setAttribute('d', area);
  element('figures').textContent = state.points.length
    ? `${lengthText(length)} · ${Math.round(lowest)} to ${Math.round(highest)} m · ↗ ${Math.round(climb)} m · ↘ ${Math.round(descent)} m`
    : 'Waiting for the relief…';
};

// The ends: pins to drag, the line and the profile following them
ends.forEach((at, i) => {
  const pin = new Marker({ draggable: true }).setLonLat(at).addTo(map);

  pin.on('drag', ({ lonLat }) => {
    ends[i] = lonLat;
    line.setData(lineOf(ends));
  });
  pin.on('dragend', ({ lonLat }) => {
    ends[i] = lonLat;
    draw();
  });
});

/** An element of the chart (SVG, not HTML) */
const part = (id: string): SVGElement => {
  const found = document.getElementById(id);

  if (!(found instanceof SVGElement)) throw new Error(`#${id} is not an SVG element`);

  return found;
};

// The cursor over the chart: its point of the line on the map, its altitude told
const svg = part('chart');

svg.addEventListener('pointermove', (event) => {
  const box = svg.getBoundingClientRect();
  const fraction = ((event.clientX - box.left) / box.width) * CHART.width;
  const point = pointAt(state.points, (fraction - CHART.margin) / (CHART.width - 2 * CHART.margin));

  if (!point) return;

  const { x, y } = chart(state.points);

  cursor.setData(pointOf(point.lonLat));
  part('marker').setAttribute('transform', `translate(${x(point.distance)},${y(point.elevation)})`);
  part('marker').style.display = '';
  element('at').textContent = `${lengthText(point.distance)} along: ${Math.round(point.elevation)} m`;
});
svg.addEventListener('pointerleave', () => {
  cursor.setData(pointOf());
  part('marker').style.display = 'none';
  element('at').textContent = '';
});

// Sampled again as finer relief loads (the map idles once it has)
map.on('idle', draw);
draw();

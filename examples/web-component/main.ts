/**
 * A web component: `<isard-map>` in the page (index.html), its options as attributes, registered by
 * `defineIsardMap()`. Once its map is there (`isard-load`), points added through its API (`element.map`); the camera
 * told as it stops (`isard-moveend`), a point placed where the map is clicked (`isard-click`). The same element in
 * Angular or Vue: see the guide's page.
 */
import type { Feature } from 'isard';
import { defineIsardMap } from 'isard/element';
import { element } from '../shared/page.ts';

defineIsardMap();

const map = document.querySelector('isard-map');
const camera = element('camera');
const points: Feature[] = [];

if (!map) throw new Error('the page has no <isard-map>');

map.addEventListener('isard-load', ({ detail }) => {
  const layer = detail.addCircles({
    data: { type: 'FeatureCollection', features: points },
    radius: 7,
    color: '#e8590c',
  });

  map.addEventListener('isard-click', ({ detail: { lonLat } }) => {
    if (!lonLat) return;
    points.push({ type: 'Feature', geometry: { type: 'Point', coordinates: lonLat }, properties: {} });
    layer.setData({ type: 'FeatureCollection', features: points });
  });
});
map.addEventListener('isard-moveend', ({ detail: { center, zoom } }) => {
  camera.textContent = `${center[0].toFixed(4)}, ${center[1].toFixed(4)}, zoom ${zoom.toFixed(1)}`;
});

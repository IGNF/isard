/**
 * The globe: the IGN orthophotos (Géoplateforme; worldwide imagery at low zoom) on a sphere among the stars, turning slowly until the map is touched; a click flies to
 * the point (van Wijk and Nuij's path, as MapLibre's flyTo), the sphere blending into Web Mercator on the way. The
 * arrows go to the Moon and Mars: the body is set when a map is created, so each is a new map in the same element.
 *
 * As a web component: each body a new `<isard-map>` in place of the last (the map of an element leaving the page is
 * destroyed with it), its options set before it enters the page, the map awaited from it (`ready`).
 */
import type { GeoMap } from 'isard';
import { defineIsardMap } from 'isard/element';
import { BODIES, cameraOf, flightZoom } from '../../shared/globe.ts';
import { element, mapElement } from '../../shared/page.ts';

defineIsardMap();

let map: GeoMap | undefined;
let turning = true;
/** Counts the switches: a map created after a newer switch is thrown away */
let shown = 0;

// Turns a few degrees a second until the first gesture
let last = performance.now();
const turn = (now: number) => {
  if (turning && map) {
    const { center } = map.getCamera();

    map.setCamera({ center: [center[0] + ((now - last) / 1000) * 4, center[1]] });
  }
  last = now;
  requestAnimationFrame(turn);
};
requestAnimationFrame(turn);

const show = async (index: number) => {
  const shownBody = BODIES[index];

  if (!shownBody) return;

  const ticket = ++shown;
  const { body, name, text, mosaic } = shownBody;

  element('name').textContent = name;
  element('text').textContent = text;
  map = undefined;

  const view = document.createElement('isard-map');

  view.id = 'map';
  view.options = {
    body,
    ...cameraOf(shownBody),
    projection: 'globe',
    ...(body === 'earth' && { basemap: 'ign-ortho' as const }),
  };
  // The last element leaves the page, its map with it
  mapElement().replaceWith(view);

  const created = await view.ready;

  // Replaced by a newer switch meanwhile: its map went with it
  if (ticket !== shown) return;
  if (mosaic) created.addRaster({ ...mosaic, grid: 'equirectangular' });
  created.getCanvas().addEventListener('pointerdown', () => {
    turning = false;
  });
  created.on('click', ({ lonLat }) => {
    turning = false;
    if (lonLat) created.flyTo({ center: lonLat, zoom: flightZoom(shownBody), pitch: 45 }, { duration: 5000 });
  });
  map = created;
  turning = true;
};

let current = 0;
(
  [
    ['previous', -1],
    ['next', 1],
  ] as const
).forEach(([id, step]) => {
  element(id).addEventListener('click', () => {
    current = (current + step + BODIES.length) % BODIES.length;
    void show(current);
  });
});
await show(current);

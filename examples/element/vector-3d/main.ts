/**
 * A 3D vector map: Paris drawn from OpenFreeMap's Liberty style entirely as geometry, as Mapbox GL's Standard style
 * shows a city: its fills and lines sharp at any zoom and pitch, its buildings raised from the style's fill-extrusion
 * layer (`vectors()`), the trees of its parks and woods (`trees()`), their shadows on a summer evening (`sun`), its
 * labels over them (`labels()`). A click picks a
 * building, a road or a park and names its style layer.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the others its
 * `options`, the map awaited from it (`ready`).
 */

import { OPENFREEMAP_STYLES } from 'isard';
import { defineIsardMap } from 'isard/element';
import { Popup } from 'isard/ui';
import { mapElement } from '../../shared/page.ts';

/** A feature's name, else its height (a building's) */
const describe = ({ name, render_height: height }: Record<string, unknown>): string => {
  if (typeof name === 'string') return name;

  return typeof height === 'number' ? `${height} m high` : '';
};

const view = mapElement();

view.options = {
  // A summer evening, the 21st of June at 19:15 in Paris: the sun low in the west, the shadows long toward the east
  sun: { date: new Date('2026-06-21T17:15:00Z') },
};
defineIsardMap();

const map = await view.ready;

const tiles = map.vectorTiles({ style: OPENFREEMAP_STYLES.liberty });
// The buildings with roofs generated from their outlines (the tiles have no roof shapes)
const city = tiles.vectors({ roofs: 'generated' });

// The buildings opaque: the style's let the streets and their labels show through them (`fill-extrusion-opacity` 0.8)
city.setPaintProperty('building-3d', 'fill-extrusion-opacity', 1);

tiles.trees({ colors: { crown: [0.2, 0.42, 0.12, 1] } });
tiles.lamps();
tiles.furniture();
tiles.labels();

// What is under a click: the feature's style layer and its name or height
const popup = new Popup();

map.on('click', async ({ point, lonLat }) => {
  const feature = (await map.pickFeature(point, { layers: [city] }))?.feature;

  if (!lonLat || !feature || !('layer' in feature)) {
    popup.remove();

    return;
  }

  const what = describe(feature.properties ?? {});

  popup
    .setLonLat(lonLat)
    .setText(`${feature.layer}${what ? `: ${what}` : ''}`)
    .addTo(map);
});

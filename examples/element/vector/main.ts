/**
 * Vector basemaps: OpenFreeMap's styles drawn from its vector tiles (OpenStreetMap data, the OpenMapTiles schema), and
 * a subset of a style on its own raster layer, restyled: the rivers and water areas in a strong blue, over the basemap
 * (they could go over a flood layer of the application). Or the style's own water layers drawn as geometry
 * (`vectors()`): sharp at any zoom, recolored without cutting the tiles again, a river picked by a click.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the map awaited from
 * it (`ready`).
 */

import { Popup } from 'isard';
import { defineIsardMap } from 'isard/element';
import { element, mapElement } from '../../shared/page.ts';

defineIsardMap();

const map = await mapElement().ready;

// The rivers of the basemap's data, drawn by their own layers (the style's source and its source layers)
const tiles = map.vectorTiles();
const rivers = tiles.raster({
  layers: () => false,
  extraLayers: [
    {
      id: 'water',
      type: 'fill',
      'source-layer': 'water',
      paint: { 'fill-color': '#2f7fc4', 'fill-opacity': 0.55 },
    },
    {
      id: 'rivers',
      type: 'line',
      'source-layer': 'waterway',
      layout: { 'line-cap': 'round', 'line-join': 'round' },
      paint: {
        'line-color': '#2f7fc4',
        'line-width': {
          stops: [
            [10, 1],
            [16, 5],
          ],
        },
      },
    },
  ],
});

// The same rivers as geometry: the style's water layers, recolored at run time
const water = tiles.vectors({ layers: (layer) => ['water', 'waterway'].includes(layer['source-layer'] ?? '') });

water.ready.then(() => {
  water.getStyle().layers.forEach((layer) => {
    water.setPaintProperty(layer.id, layer.type === 'fill' ? 'fill-color' : 'line-color', '#2f7fc4');
  });
});

const geometry = element('geometry', HTMLInputElement);
const shown = element('rivers', HTMLInputElement);
const show = () => {
  rivers.setStyle({ opacity: shown.checked && !geometry.checked ? 1 : 0 });
  water.setVisible(shown.checked && geometry.checked);
};

shown.onchange = show;
geometry.onchange = show;
// Opened at `#geometry`: the rivers as geometry from the start (the visual tests' view of `vectors()`); at `#relief`,
// over the relief with no basemap under them (their water areas lying on a ground no raster layer draws)
geometry.checked = location.hash === '#geometry' || location.hash === '#relief';
if (location.hash === '#relief') {
  map.setBasemap('none');
  map.setTerrain(true);
  map.setCamera({ pitch: 50 });
}
show();

// A river or a lake picked: its name and its style layer
const popup = new Popup();
map.on('click', async ({ point, lonLat }) => {
  const feature = (await map.pickFeature(point, { layers: [water] }))?.feature;
  const name = feature?.properties?.name;

  if (!lonLat || typeof name !== 'string') {
    popup.remove();

    return;
  }
  popup.setLonLat(lonLat).setText(name).addTo(map);
});

const styles = ['positron', 'liberty', 'bright'] as const;
styles.forEach((id) => {
  element(id).onclick = () => {
    map.setBasemap(`osm-${id}`);
    styles.forEach((other) => {
      element(other).classList.toggle('on', other === id);
    });
  };
});

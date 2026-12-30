/**
 * 3D Tiles features: a city of blocks from the 3D Tiles samples (Cesium's, b3dm with batch tables) picked one by
 * one, each with its properties (`pickFeature` on a 3D Tiles layer: the batch table of 3D Tiles 1.0, the property
 * table of `EXT_structural_metadata` in 1.1); the layer tinted by a color (`setStyle({ color })`), or each building
 * colored by its height (`setStyle({ featureColor })`: a thematic map, the color of each feature from its properties).
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the map awaited from
 * it (`ready`).
 */

import { defineIsardMap } from 'isard/element';
import { Popup } from 'isard/ui';
import { element, mapElement } from '../../shared/page.ts';
import { heightColor, heightLegend } from '../../shared/tiles3d.ts';

defineIsardMap();

const map = await mapElement().ready;
const color = element('color', HTMLInputElement);
const city = map.addTiles3d({
  url: 'https://raw.githubusercontent.com/CesiumGS/3d-tiles-samples/main/1.0/TilesetWithRequestVolume/city/tileset.json',
  color: color.value,
});
color.addEventListener('input', () => city.setStyle({ color: color.value }));

const byHeight = element('by-height', HTMLInputElement);
const legend = element('legend');

byHeight.addEventListener('change', () => {
  city.setStyle({ featureColor: byHeight.checked ? heightColor : undefined });
  legend.replaceChildren(
    ...(byHeight.checked ? heightLegend() : []).map(([label, swatch]) => {
      const item = document.createElement('span');
      const mark = document.createElement('i');

      mark.style.background = swatch;
      item.append(mark, label);

      return item;
    }),
  );
});

const popup = new Popup({ maxWidth: '260px' });
map.on('click', async ({ point, lonLat }) => {
  const hit = await map.pickFeature(point, { layers: [city] });

  if (!hit?.feature || !lonLat) {
    popup.remove();

    return;
  }

  const table = document.createElement('table');

  Object.entries(hit.feature.properties ?? {}).forEach(([name, value]) => {
    const row = table.insertRow();

    row.insertCell().textContent = name;
    row.insertCell().textContent = typeof value === 'number' ? String(Math.round(value * 1e6) / 1e6) : String(value);
  });
  popup.setLonLat(lonLat).setDOMContent(table).addTo(map);
});

/** 3D Tiles: the Lille photomesh (Métropole Européenne de Lille, 2020, 5 cm, open data) over the IGN orthophoto
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the map awaited from
 * it (`ready`).
 */

import { defineIsardMap } from 'isard/element';
import { element, mapElement } from '../../shared/page.ts';

defineIsardMap();

const map = await mapElement().ready;

const mesh = map.addTiles3d({
  url: 'https://webimaging.lillemetropole.fr/externe/maillage/2020_mel_5cm/tileset.json',
  maxScreenSpaceError: 8,
});
map.on('render', () => {
  const s = mesh.stats();

  if (s)
    element('tiles').textContent = `${s.drawn} tiles drawn, ${s.inFlight} loading, ${s.gpuMb.toFixed(0)} MB on the GPU`;
});

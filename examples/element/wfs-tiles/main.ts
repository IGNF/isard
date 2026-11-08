/**
 * A WFS followed as the camera moves: the BD TOPO's buildings of Paris (Géoplateforme WFS) asked for tile by tile around
 * the view, as iTowns' `WFSSource` does, raised to their height. Moving the map asks for the tiles it comes to and
 * cancels those it leaves; never the whole city at once.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the map awaited from
 * it (`ready`).
 */

import { defineIsardMap } from 'isard/element';
import { element, mapElement } from '../../shared/page.ts';

type Building = { hauteur: number | null };

defineIsardMap();

const map = await mapElement().ready;
const buildings = map.addExtrusions<Building>({
  data: [],
  height: (p) => p.hauteur ?? 6,
  color: '#d9d6cc',
});
const followed = map.followWfs(buildings, { typeName: 'BDTOPO_V3:batiment', zoom: 16 });

// What is loaded, once the view settles
map.on('idle', () => {
  element('info').textContent = `${followed.data.features.length.toLocaleString('en')} buildings around the view`;
});

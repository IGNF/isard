/**
 * Buildings: the IGN's BD TOPO buildings (Géoplateforme WFS), over PLAN.IGN, raised to their height and colored by it
 * through a ramp, with depth, their roofs generated from their outlines; the building under the cursor described. A
 * tilted view, the relief off.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the map awaited from
 * it (`ready`).
 */

import { type BdTopoBuilding, bdtopoRoofs, geoplateformeWfs } from 'isard';
import { defineIsardMap } from 'isard/element';
import { element, mapElement } from '../../shared/page.ts';

type Building = BdTopoBuilding & { usage_1: string | null; nombre_de_logements: number | null };

defineIsardMap();

const map = await mapElement().ready;

const buildings = await geoplateformeWfs<Building>('BDTOPO_V3:batiment', [2.414, 48.84, 2.432, 48.851]);
const layer = map.addExtrusions({
  data: buildings,
  // Up to their ridge under a roof of its height where the BD TOPO gives it, else to their eaves; the BD TOPO has no
  // roof shapes: hipped or gabled for the houses, a mansard for the middling buildings
  ...bdtopoRoofs(),
  color: '#d9d6cc',
  ramp: [
    [0, '#fde0c5'],
    [12, '#f59e72'],
    [25, '#d0587e'],
    [45, '#6c2167'],
  ],
});
layer.setValues(Float32Array.from(buildings.features, (f) => f.properties.hauteur ?? Number.NaN));

map.hoverPicking = { layers: [layer] };
map.on('hoverfeature', ({ hit }) => {
  const p = hit && layer.featureAt(hit.index)?.properties;

  element('info').textContent = p
    ? `${p.usage_1 ?? 'Building'}, ${p.hauteur ?? '?'} m${p.nombre_de_logements ? `, ${p.nombre_de_logements} homes` : ''}`
    : ' ';
});

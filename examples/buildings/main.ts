/**
 * Buildings: the IGN's BD TOPO buildings (Géoplateforme WFS), over PLAN.IGN, raised to their height and colored by it
 * through a ramp, with depth, their roofs generated from their outlines; the building under the cursor described. A
 * tilted view, the relief off.
 */
import { type BdTopoBuilding, bdtopoRoofs, GeoMap, geoplateformeWfs } from 'isard';
import { element } from '../shared/page.ts';

type Building = BdTopoBuilding & { usage_1: string | null; nombre_de_logements: number | null };

// The buildings are asked for while the map is made: they do not wait for its basemap
const [map, buildings] = await Promise.all([
  GeoMap.create(element('map'), {
    center: [2.4225, 48.8452],
    zoom: 16.4,
    pitch: 60,
    bearing: -25,
    basemap: 'ign-plan-grey-vector',
    projection: 'mercator',
  }),
  geoplateformeWfs<Building>('BDTOPO_V3:batiment', [2.414, 48.84, 2.432, 48.851]),
]);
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

/**
 * Globe IGN: the IGN's data on the globe, as iTowns' globe examples show it. The orthophotos over the relief (RGE
 * ALTI), PLAN IGN's vector tiles drawn over them without their land fills (its roads, water and lines; the buildings,
 * the relief's and the parcels' layers left out) and their labels, the BD TOPO buildings around the centre raised to
 * their height; a scale, a minimap, the navigation buttons and a search of the Géoplateforme's places.
 */
import {
  bdtopoBuildings,
  GeoMap,
  MinimapControl,
  NavigationControl,
  PLAN_STYLES,
  ScaleControl,
  SearchControl,
  type StyleLayer,
} from 'isard';
import { element } from '../shared/page.ts';

const map = await GeoMap.create(element('map'), {
  center: [2.351323, 48.856712],
  zoom: 15.5,
  pitch: 45,
  preset: 'ign-ortho-3d',
});

/** What PLAN IGN draws over the orthophotos: its lines, water and labels, not its land fills nor these layers */
const LEFT_OUT = ['bati_surf', 'oro_', 'routier_ponc', 'parcellaire'];
const overOrtho = (layer: StyleLayer) =>
  !LEFT_OUT.some((name) => layer['source-layer']?.includes(name)) &&
  layer.type !== 'background' &&
  (layer.type !== 'fill' || (layer['source-layer']?.includes('hydro') ?? false));

const plan = map.vectorTiles({ style: PLAN_STYLES.standard });

plan.raster({ layers: overOrtho });
plan.labels({ layers: overOrtho });

map.addControl(new SearchControl(), 'top-right');
map.addControl(new NavigationControl({ visualizePitch: true }), 'top-right');
map.addControl(new ScaleControl(), 'bottom-left');
map.addControl(new MinimapControl(), 'bottom-right');

// The buildings around the centre, at their height (BD TOPO, the Géoplateforme's WFS)
map.addExtrusions(await bdtopoBuildings([2.338, 48.849, 2.365, 48.864], { defaultHeight: 8 }));

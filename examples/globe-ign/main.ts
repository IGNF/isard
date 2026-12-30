/**
 * Globe IGN: the IGN's data on the globe. The orthophotos over the relief (RGE ALTI), PLAN IGN's vector tiles drawn
 * over them as geometry, not images (`vectors()`: its roads, water and lines stay vectors, sharp at any zoom and pitch
 * on the relief; its land fills, the buildings, the relief's and the parcels' layers left out) and their labels, their buildings raised to their height wherever the
 * map goes (a `fill-extrusion` layer of the same vector tiles); a scale, a minimap, the navigation buttons and a search of the
 * Géoplateforme's places.
 */
import { GeoMap, PLAN_STYLES, type StyleLayer } from 'isard';
import { MinimapControl, NavigationControl, ScaleControl, SearchControl } from 'isard/ui';
import { element } from '../shared/page.ts';

const map = await GeoMap.create(element('map'), {
  center: [2.351323, 48.856712],
  zoom: 15.5,
  pitch: 45,
  preset: 'ign-ortho-3d',
  // On the globe: the preset's map is flat (Web Mercator), the options given go over it
  projection: 'globe',
});

/** What PLAN IGN draws over the orthophotos: its lines, water and labels, not its land fills nor these layers */
const LEFT_OUT = ['bati_surf', 'oro_', 'routier_ponc', 'parcellaire'];
const overOrtho = (layer: StyleLayer) =>
  !LEFT_OUT.some((name) => layer['source-layer']?.includes(name)) &&
  layer.type !== 'background' &&
  (layer.type !== 'fill' || (layer['source-layer']?.includes('hydro') ?? false));

/** The buildings of the same tiles (bati_surf, which the style draws flat) raised to their height, under the labels;
 * their surfaces without a height (cemeteries, sports grounds) left out */
const BUILDINGS: StyleLayer = {
  id: 'buildings',
  type: 'fill-extrusion',
  'source-layer': 'bati_surf',
  filter: ['>', ['coalesce', ['get', 'hauteur'], 0], 0],
  paint: { 'fill-extrusion-color': '#e4e1d8', 'fill-extrusion-height': ['get', 'hauteur'] },
};

const plan = map.vectorTiles({ style: PLAN_STYLES.standard });

plan.vectors({ layers: overOrtho, extraLayers: [BUILDINGS] });
plan.labels({ layers: overOrtho });

// #region brick: Controls / Search a place
map.addControl(new SearchControl(), 'top-right');
// #endregion
// #region brick: Controls / Navigation buttons
map.addControl(new NavigationControl({ visualizePitch: true }), 'top-right');
// #endregion
// #region brick: Controls / Scale bar
map.addControl(new ScaleControl(), 'bottom-left');
// #endregion
// #region brick: Controls / Minimap
map.addControl(new MinimapControl(), 'bottom-right');
// #endregion

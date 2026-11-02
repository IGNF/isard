/**
 * Globe IGN: the IGN's data on the globe. The orthophotos over the relief (RGE ALTI), PLAN IGN's vector tiles drawn
 * over them as geometry, not images (`vectors()`: its roads, water and lines stay vectors, sharp at any zoom and pitch
 * on the relief; its land fills, the buildings, the relief's and the parcels' layers left out) and their labels, their buildings raised to their height wherever the
 * map goes (`extrusions`, from the same vector tiles); a scale, a minimap, the navigation buttons and a search of the
 * Géoplateforme's places.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the map awaited from
 * it (`ready`).
 */

import { MinimapControl, NavigationControl, PLAN_STYLES, ScaleControl, SearchControl, type StyleLayer } from 'isard';
import { defineIsardMap } from 'isard/element';
import { mapElement } from '../../shared/page.ts';

defineIsardMap();

const map = await mapElement().ready;

/** What PLAN IGN draws over the orthophotos: its lines, water and labels, not its land fills nor these layers */
const LEFT_OUT = ['bati_surf', 'oro_', 'routier_ponc', 'parcellaire'];
const overOrtho = (layer: StyleLayer) =>
  !LEFT_OUT.some((name) => layer['source-layer']?.includes(name)) &&
  layer.type !== 'background' &&
  (layer.type !== 'fill' || (layer['source-layer']?.includes('hydro') ?? false));

const plan = map.vectorTiles({ style: PLAN_STYLES.standard });

plan.vectors({ layers: overOrtho });
// The buildings of the same tiles (bati_surf), at their height, under the labels
plan.extrusions<{ hauteur?: number }>({
  height: (p) => p.hauteur ?? 0,
  // The buildings: their surfaces without a height (cemeteries, sports grounds) left out
  filter: (p) => (p.hauteur ?? 0) > 0,
  color: '#e4e1d8',
});
plan.labels({ layers: overOrtho });

map.addControl(new SearchControl(), 'top-right');
map.addControl(new NavigationControl({ visualizePitch: true }), 'top-right');
map.addControl(new ScaleControl(), 'bottom-left');
map.addControl(new MinimapControl(), 'bottom-right');

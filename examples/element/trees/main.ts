/**
 * Trees: the woods of the forest of Fontainebleau as 3D trees over the relief, the vector map to walk through as
 * Mapbox GL's Standard style shows it. The basemap workers scatter the trees over the style's woods and grass
 * (`vectorTiles().trees()`), the same ones whenever a tile comes back; the engine draws them in one instanced draw,
 * dense around the view's center and fewer and fewer away from it.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the map awaited from
 * it (`ready`).
 */

import { defineIsardMap } from 'isard/element';
import { mapElement } from '../../shared/page.ts';

defineIsardMap();

const map = await mapElement().ready;

// The trees of the basemap's data, a lighter green than the default
map.vectorTiles().trees({ colors: { crown: [0.2, 0.42, 0.12, 1] } });

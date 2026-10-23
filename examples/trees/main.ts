/**
 * Trees: the woods of the forest of Fontainebleau as 3D trees over the relief, the vector map to walk through as
 * Mapbox GL's Standard style shows it. The basemap workers scatter the trees over the style's woods and parks
 * (`vectorTiles().trees()`), the same ones whenever a tile comes back; the engine draws them in one instanced draw,
 * dense around the view's center and fewer and fewer away from it.
 */
import { GeoMap } from 'isard';
import { element } from '../shared/page.ts';

const map = await GeoMap.create(element('map'), {
  center: [2.6615, 48.4045],
  zoom: 16.3,
  pitch: 72,
  bearing: 20,
  basemap: 'osm-liberty',
  terrain: true,
});

// The trees of the basemap's data, a lighter green than the default
map.vectorTiles().trees({ colors: { crown: [0.2, 0.42, 0.12, 1] } });

/** The basemaps by name: OpenFreeMap's vector styles (OpenStreetMap data, worldwide) and the Géoplateforme's (IGN,
 * France), the credits of the sources, and the relief of each body */

import type { BasemapName } from '../types.ts';
import { geoplateformeWmts } from './geoplateforme.ts';
import type { RasterOptions } from './raster.api.ts';
import { IGN_ATTRIBUTION, OPENFREEMAP_ATTRIBUTION } from './vectortiles/styles.api.ts';

export { IGN_ATTRIBUTION, OPENFREEMAP_ATTRIBUTION };

const PLAN = 'GEOGRAPHICALGRIDSYSTEMS.PLANIGNV2';

/** The raster basemaps of the Géoplateforme (WMTS, Web Mercator), crediting the IGN */
export const BASEMAPS: Record<'ign-plan' | 'ign-plan-grey' | 'ign-ortho', RasterOptions> = {
  'ign-plan': geoplateformeWmts(PLAN),
  'ign-plan-grey': geoplateformeWmts(PLAN, { saturation: 0 }),
  'ign-ortho': geoplateformeWmts('ORTHOIMAGERY.ORTHOPHOTOS', { format: 'image/jpeg' }),
};

/** The former names of the Géoplateforme basemaps (before 0.5), and their names now: an error tells it */
export const RENAMED_BASEMAPS: Record<string, BasemapName> = {
  plan: 'ign-plan',
  'plan-grey': 'ign-plan-grey',
  ortho: 'ign-ortho',
  'plan-vector': 'ign-plan-vector',
  'plan-grey-vector': 'ign-plan-grey-vector',
};

/** IGN hillshade, grey on transparent, zooms 6 to 17 */
export const HILLSHADE: RasterOptions = geoplateformeWmts('IGNF_ELEVATION.ELEVATIONGRIDCOVERAGE.SHADOW', {
  minZoom: 6,
  maxZoom: 17,
});

/** Sea color of each basemap, for the globe under the tiles (polar caps), RGB 0-1 */
export const SEA: Record<BasemapName, [r: number, g: number, b: number]> = {
  'osm-positron': [0.761, 0.784, 0.792],
  'osm-liberty': [0.62, 0.741, 1],
  'osm-bright': [0.682, 0.812, 0.886],
  'osm-dark': [0.106, 0.106, 0.114],
  'ign-plan': [0.667, 0.835, 0.914],
  'ign-plan-grey': [0.792, 0.792, 0.792],
  'ign-plan-vector': [0.667, 0.835, 0.914],
  'ign-plan-grey-vector': [0.792, 0.792, 0.792],
  'ign-ortho': [0.039, 0.231, 0.349],
  none: [0.85, 0.85, 0.83],
};

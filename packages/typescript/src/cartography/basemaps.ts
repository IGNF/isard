/** The basemaps by name: the Géoplateforme's rasters (IGN, France; declared in Rust), the former names, the sea's color
 * under each and the credits of the sources */

import { rasterBasemapLook, rasterBasemapTemplate } from '../map/module.api.ts';
import type { BasemapName } from '../types.ts';
import type { RasterOptions } from './raster.api.ts';
import { IGN_ATTRIBUTION, OPENFREEMAP_ATTRIBUTION } from './vectortiles/styles.api.ts';

export { IGN_ATTRIBUTION, OPENFREEMAP_ATTRIBUTION };

/** The Géoplateforme's raster basemap `name` (`ign-plan`, `ign-plan-grey`, `ign-ortho`) or its hillshade
 * (`hillshade`) as raster options, crediting the IGN (`isard_layers::xyz::geoplateforme`); undefined for another name */
export const rasterBasemap = (name: string): RasterOptions | undefined => {
  const url = rasterBasemapTemplate(name);

  if (url === undefined) return undefined;

  const { minZoom, maxZoom, saturation } = rasterBasemapLook(name);

  return { url, minZoom, maxZoom, saturation, attribution: IGN_ATTRIBUTION };
};

/** The former names of the Géoplateforme basemaps (before 0.5), and their names now: an error tells it */
export const RENAMED_BASEMAPS: Record<string, BasemapName> = {
  plan: 'ign-plan',
  'plan-grey': 'ign-plan-grey',
  ortho: 'ign-ortho',
  'plan-vector': 'ign-plan-vector',
  'plan-grey-vector': 'ign-plan-grey-vector',
};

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

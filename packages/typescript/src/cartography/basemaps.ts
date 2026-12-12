/** The basemaps by name: the Géoplateforme's rasters (IGN, France), the sea's color under each (both declared in Rust)
 * and the credits of the sources */

import { basemapSea, rasterBasemapLook, rasterBasemapTemplate } from '../map/module.api.ts';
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

/** The globe's color under the basemap `name`'s tiles (its sea, seen past them: the polar caps), RGB 0-1
 * (`isard_layers::xyz::basemaps`) */
export const seaOf = (name: BasemapName): [r: number, g: number, b: number] => {
  const { r, g, b } = basemapSea(name);

  return [r, g, b];
};

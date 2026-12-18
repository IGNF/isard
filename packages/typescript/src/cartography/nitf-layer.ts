/** NITF files on the map (`map.addNitf`, declared in `isard-layers`' `xyz::api`): each image of the file as the
 * NITF module describes it (`isard-layers`' `xyz::nitf`: its tiles' URL template, its grid, its corners), added as
 * a raster layer the engine plans. The pictures of its tiles are made by that module in a worker of the map
 * (`nitf.ts`' `nitfTilePicture`, which a worker imports without the map) */

import type { GeoMap } from '../map.ts';
import type { NitfOptions } from '../types.api.ts';
import { nitfLayers as layersOfNitf } from '../wasm/isard_nitf.js';
import { absoluteUrl } from './archives.ts';
import { withNitf } from './nitf.ts';
import type { RasterLayer, RasterOptions } from './raster.api.ts';

/** An image of a file as `addRaster` takes it, as the NITF module writes it; null for an image without corners */
type ImageLayer = Required<Pick<RasterOptions, 'url' | 'grid' | 'corners'>> | null;

/** @internal `map.addNitf`: the images of the file at `options.url` (those of `options.images`, by default all those
 * with corners), each a raster layer */
export const nitfLayers = async (map: GeoMap, options: NitfOptions): Promise<RasterLayer[]> => {
  const url = absoluteUrl(options.url);
  const described: unknown = JSON.parse(await withNitf(url, () => layersOfNitf(url)));
  const layers: ImageLayer[] = Array.isArray(described) ? described : [];
  const { images = layers.map((_, index) => index), opacity, attribution, before } = options;

  return images.flatMap((index) => {
    const layer = layers[index];

    return layer
      ? [
          map.addRaster({
            ...layer,
            ...(opacity === undefined ? {} : { opacity }),
            ...(attribution ? { attribution } : {}),
            ...(before ? { before } : {}),
          }),
        ]
      : [];
  });
};

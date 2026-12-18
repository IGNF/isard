/** NITF files on the map (`map.addNitf`, declared in `isard-layers`' `xyz::api`): each image of the file as the
 * archives module describes it (`isard-layers`' `xyz::nitf`: its tiles' URL template, its grid, its corners), added as
 * a raster layer the engine plans; and the picture of one of its tiles, made by that module in a worker of the map */

import type { Priority } from '../decoding/basemap/protocol.ts';
import type { GeoMap } from '../map.ts';
import type { NitfOptions } from '../types.api.ts';
import { nitfLayers as layersOfNitf, readNitfTile } from '../wasm/isard_archives.js';
import { absoluteUrl, withArchives } from './archives.ts';
import type { RasterLayer, RasterOptions } from './raster.api.ts';

/** An image of a file as `addRaster` takes it, as the archives module writes it; null for an image without corners */
type ImageLayer = Required<Pick<RasterOptions, 'url' | 'grid' | 'corners'>> | null;

/** Whether a URL names a tile of a NITF file's image (`nitf://<file>/<image>/{z}/{x}/{y}`) */
export const isNitfTile = (url: string): boolean => url.startsWith('nitf://');

/** The picture of the tile at `url` (`nitf://<file>/<image>/{z}/{x}/{y}`), undefined past its image: made by the
 * archives module where this is called, which reads the file whole the first time */
export const nitfTilePicture = (
  url: string,
  priority: Priority,
  signal: AbortSignal,
): Promise<Uint8Array<ArrayBuffer> | undefined> => withArchives(url, () => readNitfTile(url, priority, signal));

/** @internal `map.addNitf`: the images of the file at `options.url` (those of `options.images`, by default all those
 * with corners), each a raster layer */
export const nitfLayers = async (map: GeoMap, options: NitfOptions): Promise<RasterLayer[]> => {
  const url = absoluteUrl(options.url);
  const described: unknown = JSON.parse(await withArchives(url, () => layersOfNitf(url)));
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

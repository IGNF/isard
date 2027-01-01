/** NITF files on the map (`map.addNitf`, declared in `isard-layers`' `xyz::api`): each image of the file as the
 * NITF module describes it (`isard-layers`' `xyz::nitf`: its tiles' URL template, its grid, its corners), added as
 * a raster layer the engine plans. The pictures of its tiles are made by that module in a worker of the map
 * (`nitf.ts`' `nitfTilePicture`, which a worker imports without the map) */

import type { RasterLayer, RasterOptions } from '../generated/cartography/raster.ts';
import type { NitfOptions } from '../generated/types.ts';
import { nitfLayers as layersOfNitf } from '../generated/wasm/isard_nitf.js';
import type { GeoMap } from '../map.ts';
import { absoluteUrl } from '../util/absolute-url.ts';
import { withNitf } from './nitf.ts';

/** The images of a file to draw, as the NITF module writes them: each as `addRaster` takes it, and a sentence on those
 * left out for their compression */
interface ImageLayers {
  layers: Required<Pick<RasterOptions, 'url' | 'grid' | 'corners'>>[];
  unread: string | null;
}

/** @internal `map.addNitf`: the images of the file at `options.url` (those of `options.images`, by default all those
 * with corners), each a raster layer */
export const nitfLayers = async (map: GeoMap, options: NitfOptions): Promise<RasterLayer[]> => {
  const url = absoluteUrl(options.url);
  const { images, opacity, attribution, before } = options;
  const asked = images && Uint32Array.from(images);
  const { layers, unread }: ImageLayers = JSON.parse(await withNitf(url, () => layersOfNitf(url, asked)));

  if (unread) console.warn(`isard: ${url}: ${unread}`);

  return layers.map((layer) =>
    map.addRaster({
      ...layer,
      ...(opacity === undefined ? {} : { opacity }),
      ...(attribution ? { attribution } : {}),
      ...(before ? { before } : {}),
    }),
  );
};

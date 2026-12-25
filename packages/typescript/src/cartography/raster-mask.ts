/**
 * A raster layer's mask from a vector tiles' source layer (`RasterOptions.mask`'s `vectorTiles`): each tile's mask is
 * an image of the tile, the layer's polygons drawn white by the vector tiles' workers, read before the tile: wholly
 * out of the mask, the tile is not fetched; wholly in it, drawn as it is; else its pixels out of the mask cleared (a
 * canvas, `destination-in` or `-out`). The other masks are the engine's: GeoJSON polygons (`setRasterMask`), another
 * raster layer's tiles (`setRasterDataMask`).
 */

import type { RasterMask } from '../types.ts';
import { request } from '../util/fetch.ts';
import { tileUrl } from '../util/geo.ts';
import { isArchiveUrl, tileBytes } from './archives.ts';

/** Draws a tile `z`/`x`/`y`: its image, null where there is none */
export type TileDraw = (z: number, x: number, y: number, signal: AbortSignal) => Promise<ImageBitmap | null>;

/** The id of the style layer a vector tiles' mask is drawn with */
const MASK_LAYER = 'isard-raster-mask';

/** A mask of the polygons of a vector tiles' source layer */
export type VectorTilesMask = Extract<RasterMask, { vectorTiles: unknown }>;

/** Whether a mask is the polygons of a vector tiles' source layer, cutting the tiles in the page as they load */
export const isVectorTilesMask = (mask: RasterMask | undefined): mask is VectorTilesMask =>
  mask !== undefined && 'vectorTiles' in mask;

/** The images of a mask's tiles, `size` pixels a side */
export const maskTiles = ({ vectorTiles, layer, filter }: VectorTilesMask, size: number): TileDraw =>
  vectorTiles.tileLoader(
    () => false,
    [
      {
        id: MASK_LAYER,
        type: 'fill',
        'source-layer': layer,
        ...(filter === undefined ? {} : { filter }),
        paint: { 'fill-color': '#ffffff' },
      },
    ],
    size,
  );

/** An image fetched and decoded as the engine decodes its tiles (straight alpha, its colors as they are), the page's
 * request rules on it; null where there is none (404, 204) */
const fetchImage = async (url: string, signal: AbortSignal): Promise<ImageBitmap | null> => {
  const response = await request(url, { signal });

  if (response.status === 404 || response.status === 204) return null;
  if (!response.ok) throw new Error(`isard: ${url}: ${response.status}`);

  return createImageBitmap(await response.blob(), { premultiplyAlpha: 'none', colorSpaceConversion: 'none' });
};

/** An image of a tile of a file (`pmtiles://<file>/{z}/{x}/{y}`, `mbtiles://…`), read by the archives module and
 * decoded as `fetchImage` decodes; null where the file has none */
const archivedImage = async (url: string, signal: AbortSignal): Promise<ImageBitmap | null> => {
  const bytes = await tileBytes(url, 'auto', signal);

  return bytes
    ? createImageBitmap(new Blob([bytes]), { premultiplyAlpha: 'none', colorSpaceConversion: 'none' })
    : null;
};

/** The tiles of URL template `url` ({z}, {x}, {y}), or of a file (`pmtiles://`, `mbtiles://`), read by the page */
export const urlTiles =
  (url: string): TileDraw =>
  (z, x, y, signal) =>
    isArchiveUrl(url) ? archivedImage(`${url}/${z}/${x}/${y}`, signal) : fetchImage(tileUrl(url, z, x, y), signal);

/** How much of a mask's tile its alpha covers: none, all, or part (its pixels read) */
const coverage = (mask: ImageBitmap): 'none' | 'all' | 'part' => {
  const canvas = new OffscreenCanvas(mask.width, mask.height);
  const context = canvas.getContext('2d', { willReadFrequently: true });

  if (!context) return 'part';
  context.drawImage(mask, 0, 0);

  const pixels = context.getImageData(0, 0, mask.width, mask.height).data;
  let [any, all] = [false, true];

  for (let k = 3; k < pixels.length; k += 4) {
    const alpha = pixels[k] as number;

    any ||= alpha > 0;
    all &&= alpha === 255;
    if (any && !all) return 'part';
  }

  if (all) return 'all';

  return any ? 'part' : 'none';
};

/**
 * The tiles of `draw` within the mask of `mask` (outside it with `outside`), `size` pixels a side: the mask's tile read
 * first, the tile not fetched where the mask leaves it all out
 */
export const maskedTiles =
  (draw: TileDraw, mask: TileDraw, outside: boolean, size: number): TileDraw =>
  async (z, x, y, signal) => {
    const tile = await mask(z, x, y, signal);
    // No mask tile: nothing of the mask there
    const covered = tile ? coverage(tile) : 'none';
    const left = outside ? { none: 'all', all: 'none', part: 'part' }[covered] : covered;

    if (left === 'none') {
      tile?.close();

      return null;
    }

    const image = await draw(z, x, y, signal);

    if (!image || left === 'all' || !tile) {
      tile?.close();

      return image;
    }

    const canvas = new OffscreenCanvas(size, size);
    const context = canvas.getContext('2d');

    if (!context) return image;
    context.drawImage(image, 0, 0, size, size);
    context.globalCompositeOperation = outside ? 'destination-out' : 'destination-in';
    context.drawImage(tile, 0, 0, size, size);
    image.close();
    tile.close();

    return canvas.transferToImageBitmap();
  };

/**
 * A raster layer's mask from data on the map (`RasterOptions.mask`): the polygons of a vector tiles' source layer, or
 * the alpha of another raster layer. Each tile's mask is an image of the tile (the vector tiles' polygons drawn white
 * by their workers, the other raster's tile), read before the tile: wholly out of the mask, the tile is not fetched;
 * wholly in it, drawn as it is; else its pixels out of the mask cleared (a canvas, `destination-in` or `-out`). The
 * GeoJSON polygons' masks are the engine's (`setRasterMask`).
 */

import type { PngEncoding, RasterMask } from '../types.ts';
import { request } from '../util/fetch.ts';
import { tileUrl } from '../util/geo.ts';
import { isArchiveUrl, tileBytes } from './archives.ts';

/** Draws a tile `z`/`x`/`y`: its image, null where there is none */

/** Altitudes (metres) of RGBA pixels in an encoding (the relief's own reading is the engine's,
 * `isard_layers::relief::encodings`; this one stays with the masks until the rasters are ported) */
const decodeHeights = (
  rgba: Uint8ClampedArray | Uint8Array,
  encoding: PngEncoding,
  floor = Number.NEGATIVE_INFINITY,
): Float32Array => {
  const n = rgba.length >> 2;
  const out = new Float32Array(n);

  // A loop per encoding, without allocations: 65 536 pixels a tile
  if (encoding === 'terrarium') {
    for (let i = 0, j = 0; i < n; i += 1, j += 4) {
      const h = (rgba[j] as number) * 256 + (rgba[j + 1] as number) + (rgba[j + 2] as number) / 256 - 32768;

      out[i] = h > floor ? h : floor;
    }
  } else {
    for (let i = 0, j = 0; i < n; i += 1, j += 4) {
      const h = -10000 + ((rgba[j] as number) * 65536 + (rgba[j + 1] as number) * 256 + (rgba[j + 2] as number)) * 0.1;

      out[i] = h > floor ? h : floor;
    }
  }

  return out;
};

export type TileDraw = (z: number, x: number, y: number, signal: AbortSignal) => Promise<ImageBitmap | null>;

/** The id of the style layer a vector tiles' mask is drawn with */
const MASK_LAYER = 'isard-raster-mask';

/** Whether a mask is made of data on the map (a vector tiles' layer, another raster), not of GeoJSON polygons */
export const isDataMask = (mask: RasterMask | undefined): mask is Exclude<RasterMask, { polygons: unknown }> =>
  mask !== undefined && !('polygons' in mask);

/** The images of a mask's tiles, `size` pixels a side */
export const maskTiles = (mask: Exclude<RasterMask, { polygons: unknown }>, size: number): TileDraw => {
  if ('raster' in mask) {
    const { raster, range, encoding = 'terrarium' } = mask;

    return range
      ? async (z, x, y, signal) => {
          const image = await raster.tileImage(z, x, y, signal);

          return image && inRange(image, range, encoding);
        }
      : (z, x, y, signal) => raster.tileImage(z, x, y, signal);
  }

  const { vectorTiles, layer, filter } = mask;

  return vectorTiles.tileLoader(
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
};

/** A mask of a relief tile: opaque where its altitudes lie in `[min, max]` */
const inRange = async (
  image: ImageBitmap,
  [min, max]: [number, number],
  encoding: PngEncoding,
): Promise<ImageBitmap | null> => {
  const canvas = new OffscreenCanvas(image.width, image.height);
  const context = canvas.getContext('2d', { willReadFrequently: true });

  if (!context) return null;
  context.drawImage(image, 0, 0);
  image.close();

  const pixels = context.getImageData(0, 0, canvas.width, canvas.height);
  const heights = decodeHeights(pixels.data, encoding);
  // A pixel a word: white and opaque, or nothing
  const words = new Uint32Array(pixels.data.buffer);

  heights.forEach((h, k) => {
    words[k] = h >= min && h <= max ? 0xffffffff : 0;
  });
  context.putImageData(pixels, 0, 0);

  return createImageBitmap(canvas);
};

/** An image fetched and decoded as the engine decodes its tiles (straight alpha, its colors as they are), the page's
 * request rules on it; null where there is none (404, 204) */
export const fetchImage = async (url: string, signal: AbortSignal): Promise<ImageBitmap | null> => {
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

/** The image of a raster layer's tile, past its deepest level its ancestor's quarter there (`tiles` its own) */
export const ancestorTiles =
  (tiles: TileDraw, maxZoom: number): TileDraw =>
  async (z, x, y, signal) => {
    if (z <= maxZoom) return tiles(z, x, y, signal);

    const shift = z - maxZoom;
    const image = await tiles(maxZoom, x >> shift, y >> shift, signal);

    if (!image) return null;

    const part = 2 ** shift;
    const [w, h] = [image.width / part, image.height / part];
    const [col, row] = [x - ((x >> shift) << shift), y - ((y >> shift) << shift)];
    const cropped = await createImageBitmap(image, col * w, row * h, w, h, {
      premultiplyAlpha: 'none',
      colorSpaceConversion: 'none',
    });

    image.close();

    return cropped;
  };

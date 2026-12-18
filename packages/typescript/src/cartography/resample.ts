/**
 * Raster reprojection, the source images of a tile: a Web Mercator tile's sources (tiles of another grid, or one image
 * of a WMS) fetched and laid side by side into a mosaic, in a worker of the map (OffscreenCanvas) or in the page when
 * the map has no workers. The page plans each tile (`grid.ts`): which images, where they go in the mosaic, and a mesh
 * of control points giving, for the corners of 16 × 16 cells of the tile, the mosaic pixel under them. The GPU draws
 * the tile from the mosaic through the mesh (`isard_scene::raster::mask::Job::Reproject`); `resample` draws it on the
 * CPU only for the page's own readers of a tile's image (a data mask, a raster masking another, until slice 15). The
 * fetching moves to the engine with slice 13.3. This code knows no projection.
 */

import { httpError, request } from '../util/fetch.ts';
import { Lru } from '../util/lru.ts';
import { isArchiveUrl, tileBytes } from './archives.ts';
import { cogImage } from './cog.ts';
import { geoPackageTile } from './geopackage-tiles.ts';
import { nitfTile } from './nitf-tiles.ts';
import type { CogDecoding } from './tiff.ts';

/** Source images kept decoded (by the page, or shared by the workers of a pool): the neighbours of a tile share them */
export const SOURCE_CACHE = 96;

/** A source image and the rectangle of the mosaic it covers (pixels) */
export interface Placed {
  url: string;
  x: number;
  y: number;
  w: number;
  h: number;
  /** A tile of a COG: where its bytes are in the file, and how many */
  range?: [offset: number, length: number];
  /** Its pixels within the image, from its top-left (a COG's tiles at the right and bottom edges go beyond) */
  valid?: [width: number, height: number];
}

/** How to draw a Mercator tile of `size` pixels: the mosaic of the source images, and the mesh of `n` × `n` cells
 * ((n + 1)² points, rows from the north, x then y): the mosaic position of each corner, NaN where the source CRS has
 * none */
export interface Job {
  size: number;
  width: number;
  height: number;
  sources: Placed[];
  n: number;
  mesh: Float32Array;
  /** The sources are tiles of a COG, decoded so */
  cog?: CogDecoding;
}

/** A tile of another grid as the engine draws it: the mosaic of its source images, and its plan's mesh */
export interface Mosaic {
  image: ImageBitmap;
  mesh: Float32Array;
}

/**
 * Samples the pixels of a `size` × `size` tile (RGBA, straight alpha) from a mosaic of `width` × `height` (RGBA,
 * straight alpha) through the mesh of a job. Pixels whose position falls outside the mosaic, or on a NaN, stay
 * transparent; the mosaic's edge fades over half a pixel
 */
export const resample = (
  source: Uint8ClampedArray,
  width: number,
  height: number,
  mesh: Float32Array,
  n: number,
  size: number,
): Uint8ClampedArray<ArrayBuffer> => {
  const out = new Uint8ClampedArray(size * size * 4);
  const cell = size / n;
  const stride = n + 1;

  for (let row = 0; row < size; row += 1) {
    const fy = (row + 0.5) / cell;
    const j = Math.min(n - 1, Math.floor(fy));
    const ty = fy - j;

    for (let col = 0; col < size; col += 1) {
      const fx = (col + 0.5) / cell;
      const i = Math.min(n - 1, Math.floor(fx));
      const tx = fx - i;
      const a = 2 * (j * stride + i);
      const b = a + 2 * stride;
      // The corners of the cell, then the position in it
      const w00 = (1 - tx) * (1 - ty);
      const w10 = tx * (1 - ty);
      const w01 = (1 - tx) * ty;
      const w11 = tx * ty;
      const u =
        w00 * (mesh[a] as number) +
        w10 * (mesh[a + 2] as number) +
        w01 * (mesh[b] as number) +
        w11 * (mesh[b + 2] as number);
      const v =
        w00 * (mesh[a + 1] as number) +
        w10 * (mesh[a + 3] as number) +
        w01 * (mesh[b + 1] as number) +
        w11 * (mesh[b + 3] as number);
      // Pixel centers at half pixels: the four around (u, v)
      const sx = u - 0.5;
      const sy = v - 0.5;

      if (!(sx > -1 && sy > -1 && sx < width && sy < height)) continue;

      const x0 = Math.floor(sx);
      const y0 = Math.floor(sy);
      const kx = sx - x0;
      const ky = sy - y0;
      let r = 0;
      let g = 0;
      let bl = 0;
      let alpha = 0;

      for (let k = 0; k < 4; k += 1) {
        const x = x0 + (k & 1);
        const y = y0 + (k >> 1);

        if (x < 0 || y < 0 || x >= width || y >= height) continue;

        const p = 4 * (y * width + x);
        const wa = (k & 1 ? kx : 1 - kx) * (k >> 1 ? ky : 1 - ky) * (source[p + 3] as number);

        r += wa * (source[p] as number);
        g += wa * (source[p + 1] as number);
        bl += wa * (source[p + 2] as number);
        alpha += wa;
      }
      if (alpha <= 0) continue;

      const q = 4 * (row * size + col);

      out[q] = r / alpha;
      out[q + 1] = g / alpha;
      out[q + 2] = bl / alpha;
      out[q + 3] = alpha;
    }
  }

  return out;
};

/** Lays a planned tile's source images into its mosaic: null where the source has nothing; rejects on errors */
export type DrawJob = (job: Job, signal: AbortSignal) => Promise<ImageBitmap | null>;

/** A tile's image drawn from its mosaic on the CPU (`resample`), for the page's own readers of its image (a data mask,
 * a raster masking another; the engine draws it on the GPU) */
export const mosaicTile = async ({ image, mesh }: Mosaic, size: number): Promise<ImageBitmap> => {
  const { width, height } = image;
  const context = new OffscreenCanvas(width, height).getContext('2d', { willReadFrequently: true });

  if (!context) throw new Error('isard: no 2D canvas to reproject the tiles');
  context.drawImage(image, 0, 0);
  image.close();

  const pixels = resample(context.getImageData(0, 0, width, height).data, width, height, mesh, MESH_CELLS, size);

  return createImageBitmap(new ImageData(pixels, size, size), { premultiplyAlpha: 'none' });
};

/** Cells of a plan's mesh along each side (`isard_layers::xyz::reprojection::CELLS`) */
const MESH_CELLS = 16;

/**
 * Lays planned tiles' source images into their mosaics, keeping `cached` source images decoded. A missing source image (404, 204, 410) leaves its part
 * empty; a tile with no source at all is missing; other errors reject (retried by the engine). In the page, or in a
 * worker of the map (`close` frees the images kept)
 */
export const resampler = (cached = SOURCE_CACHE): { draw: DrawJob; close: () => void; cache: { capacity: number } } => {
  type Image = Promise<ImageBitmap | null>;

  /** Tiles being drawn from each source image: an evicted one is closed once none is */
  const users = new Map<Image, number>();
  const evicted = new Set<Image>();
  const close = (image: Image) => {
    evicted.delete(image);
    image.then(
      (bitmap) => bitmap?.close(),
      () => undefined,
    );
  };
  /** Freed now, or once the tiles drawing from it are done */
  const drop = (image: Image) => {
    if (users.has(image)) evicted.add(image);
    else close(image);
  };
  // Source images by URL: a request is shared by the tiles that need it, its signal is not theirs
  const cache = new Lru<string, Image>(cached, drop);
  const release = (image: Image) => {
    const count = (users.get(image) ?? 1) - 1;

    if (count > 0) users.set(image, count);
    else {
      users.delete(image);
      if (evicted.has(image)) close(image);
    }
  };
  const fetchImage = (s: Placed, cog: CogDecoding | undefined): Image => {
    const { url } = s;
    const key = s.range ? `${url}#${s.range[0]}` : url;
    const load = (): Image => {
      const loading = (async () => {
        if (cog) return cogImage(s, cog);

        // A tile of a NITF image's grid, drawn from its blocks
        const drawn = nitfTile(url);

        if (drawn) return (await drawn) ?? null;

        // A tile of a file that holds them (a GeoPackage's tile table in its own grid, a PMTiles or MBTiles archive)
        const archived = isArchiveUrl(url) ? tileBytes(url) : geoPackageTile(url);

        if (archived) {
          const bytes = await archived;

          return bytes ? createImageBitmap(new Blob([bytes])) : null;
        }

        const response = await request(url);

        if (response.status === 404 || response.status === 204 || response.status === 410) return null;
        if (!response.ok) throw httpError(url, response.status);

        return createImageBitmap(await response.blob());
      })();

      // A failure is not kept: the engine's retry fetches again
      loading.catch(() => cache.delete(key));
      cache.set(key, loading);

      return loading;
    };
    const image = cache.get(key) ?? load();

    users.set(image, (users.get(image) ?? 0) + 1);

    return image;
  };
  const draw: DrawJob = async (job, signal) => {
    const pending = job.sources.map((s) => [s, fetchImage(s, job.cog)] as const);

    try {
      const images = await Promise.all(pending.map(async ([s, image]) => [s, await image] as const));

      signal.throwIfAborted();
      if (!images.some(([, image]) => image)) return null;

      const canvas = new OffscreenCanvas(job.width, job.height);
      // Drawn by the CPU: a mosaic drawn by the GPU of the 2D canvases (another device) cannot be copied into the
      // engine's on every adapter (Dawn on SwiftShader refuses it as an invalid texture)
      const context = canvas.getContext('2d', { willReadFrequently: true });

      if (!context) throw new Error('isard: no 2D canvas to reproject the tiles');
      images.forEach(([s, image]) => {
        if (!image) return;
        if (s.valid) {
          // A COG's tile: its part within the image only
          const [w, h] = s.valid;

          context.drawImage(image, 0, 0, w, h, s.x, s.y, w, h);
        } else context.drawImage(image, s.x, s.y, s.w, s.h);
      });

      return canvas.transferToImageBitmap();
    } finally {
      pending.forEach(([, image]) => {
        release(image);
      });
    }
  };

  return {
    draw,
    cache,
    close: () => {
      [...cache.values()].forEach(drop);
      cache.clear();
    },
  };
};

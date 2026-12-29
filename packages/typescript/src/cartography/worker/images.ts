/**
 * A raster tile's image as a task worker reads it (`decoding/task-runner.ts`), off the page's main thread: decoded by
 * the browser at the tile's size, its four edges' pixels read (the orthophotos padded with white), or all its pixels
 * as data (a relief's altitudes in their colors).
 */

import type { Answer, Running } from '../../decoding/task-modules.ts';

/** The canvas the raster tiles' edges are read from, of the last tiles' side */
let edgesCanvas: OffscreenCanvasRenderingContext2D | undefined;

/** An image's four edges, `size` RGBA8 pixels each: the top and bottom rows from the left, the left and right columns
 * from the top (`raster::blank::edges`, which the engine reads) */
const imageEdges = (bitmap: ImageBitmap, size: number): Uint8Array<ArrayBuffer> => {
  if (edgesCanvas?.canvas.width !== size) {
    edgesCanvas = new OffscreenCanvas(size, size).getContext('2d', { willReadFrequently: true }) ?? undefined;
  }
  if (!edgesCanvas) throw new Error('isard: no 2D context');

  const g = edgesCanvas;
  const last = size - 1;
  const edges = new Uint8Array(size * 16);

  // The former tile's pixels replaced, transparent ones included
  g.globalCompositeOperation = 'copy';
  g.drawImage(bitmap, 0, 0);
  const rows = [
    g.getImageData(0, 0, size, 1),
    g.getImageData(0, last, size, 1),
    g.getImageData(0, 0, 1, size),
    g.getImageData(last, 0, 1, size),
  ];

  rows.forEach((edge, i) => {
    edges.set(edge.data, i * size * 4);
  });

  return edges;
};

/** A raster tile's image decoded at `size` × `size` as the engine decodes it in the page, and its four edges' pixels,
 * read here rather than on the page's main thread */
export const decodeImage = async (blob: Blob, size: number, { signal }: Running): Promise<Answer> => {
  const bitmap = await createImageBitmap(blob, {
    premultiplyAlpha: 'none',
    colorSpaceConversion: 'none',
    resizeWidth: size,
    resizeHeight: size,
  });

  try {
    if (signal.aborted) throw new DOMException('image aborted', 'AbortError');

    const edges = imageEdges(bitmap, size);

    return [{ task: 'image', attached: { bitmap, edges } }, [bitmap, edges.buffer]];
  } catch (error) {
    bitmap.close();
    throw error;
  }
};

/** The canvas images are read back from as pixels, of the last images' side */
let pixelsCanvas: OffscreenCanvasRenderingContext2D | undefined;

/**
 * An image's pixels at `size` × `size`, read as data (a relief's altitudes in their colors, unpacked by the engine):
 * straight alpha, its colors as they are where it is opaque (a canvas keeps them premultiplied), another size resized
 * to the nearest pixel (an interpolated color is no value)
 */
export const decodePixels = async (blob: Blob, size: number, { signal }: Running): Promise<Answer> => {
  const bitmap = await createImageBitmap(blob, {
    premultiplyAlpha: 'none',
    colorSpaceConversion: 'none',
    resizeWidth: size,
    resizeHeight: size,
    resizeQuality: 'pixelated',
  });

  try {
    if (signal.aborted) throw new DOMException('image aborted', 'AbortError');
    if (pixelsCanvas?.canvas.width !== size) {
      pixelsCanvas = new OffscreenCanvas(size, size).getContext('2d', { willReadFrequently: true }) ?? undefined;
    }
    if (!pixelsCanvas) throw new Error('isard: no 2D context');

    pixelsCanvas.globalCompositeOperation = 'copy';
    pixelsCanvas.drawImage(bitmap, 0, 0);

    const pixels = new Uint8Array(pixelsCanvas.getImageData(0, 0, size, size).data.buffer);

    return [{ task: 'pixels', attached: pixels }, [pixels.buffer]];
  } finally {
    bitmap.close();
  }
};

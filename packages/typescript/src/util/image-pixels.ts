/**
 * An image's pixels as the page decodes it: the web's own image decoding, the colors as the file has them where it is
 * opaque (a canvas keeps them premultiplied)
 */

import { fetchOk } from './fetch.ts';

/** The RGBA pixels of the image at `url`, row after row, and its size */
export const imagePixels = async (url: string | URL, init?: RequestInit): Promise<ImageData> => {
  const response = await fetchOk(url, init);
  const bitmap = await createImageBitmap(await response.blob(), { colorSpaceConversion: 'none' });
  const { width, height } = bitmap;
  const g = new OffscreenCanvas(width, height).getContext('2d', { willReadFrequently: true });

  if (!g) throw new Error('isard: no 2D canvas to read an image');
  g.drawImage(bitmap, 0, 0);
  bitmap.close();

  return g.getImageData(0, 0, width, height);
};

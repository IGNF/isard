/**
 * NITF images on the map (#267): an image's pixels placed by its four corners, drawn as a raster layer the map
 * reprojects as it does a WMTS in another CRS. Its grid is in its own pixels (x its columns, y minus its rows), the
 * corners mapping them to longitudes and latitudes bilinearly; level 0 its pixels, each coarser level half as fine, a
 * tile of 256 × 256 made from the blocks it covers (decoded once, kept) and drawn smaller. A tile URL
 * `nitf://<file>/<image>/{z}/{x}/{y}` names a tile for the workers, which read the file (whole, once) as the page does.
 */

import { blockPixels, jpegBlock, type NitfFile, parseNitf } from '../data/nitf.ts';
import { Lru } from '../util/lru.ts';

/** Pixels a tile side */
export const TILE = 256;

/** A file read whole and parsed, its decoded blocks kept */
interface OpenFile {
  bytes: Uint8Array;
  file: NitfFile;
  blocks: Lru<string, Promise<ImageBitmap | undefined>>;
}

/** The files opened, by URL */
const files = new Lru<string, Promise<OpenFile>>(8);

/** A NITF file of a URL (a `blob:` URL of a dropped file too), read whole once, shared */
export const openNitf = (url: string): Promise<OpenFile> => {
  const cached = files.get(url);

  if (cached) return cached;

  const opened = fetch(url).then(async (response) => {
    if (!response.ok) throw new Error(`isard: NITF ${url}: ${response.status}`);

    const bytes = new Uint8Array(await response.arrayBuffer());

    return { bytes, file: parseNitf(bytes), blocks: new Lru<string, Promise<ImageBitmap | undefined>>(64) };
  });

  opened.catch(() => files.delete(url));
  files.set(url, opened);

  return opened;
};

/** A block of an image as an image, undefined where it is missing */
const blockImage = (open: OpenFile, index: number, block: number): Promise<ImageBitmap | undefined> => {
  const key = `${index}/${block}`;
  const cached = open.blocks.get(key);

  if (cached) return cached;

  const image = open.file.images[index];
  const decoded = (async () => {
    if (!image || block >= image.blockOffsets.length) return undefined;
    if (image.compression === 'C3' || image.compression === 'M3') {
      const jpeg = jpegBlock(open.bytes, image, block);

      return jpeg ? createImageBitmap(new Blob([new Uint8Array(jpeg)], { type: 'image/jpeg' })) : undefined;
    }
    if (image.blockOffsets[block] === undefined) return undefined;

    return createImageBitmap(new ImageData(blockPixels(open.bytes, image, block), image.blockWidth, image.blockHeight));
  })();

  open.blocks.set(key, decoded);

  return decoded;
};

/** A tile of an image's grid: level `z`'s tile (`x`, `y`) of 256 × 256, its blocks drawn into it smaller; undefined
 * past the image */
export const nitfTileOf = async (open: OpenFile, index: number, z: number, x: number, y: number) => {
  const image = open.file.images[index];

  if (!image) return undefined;

  const scale = 2 ** z;
  const [x0, y0] = [x * TILE * scale, y * TILE * scale];

  if (x0 >= image.columns || y0 >= image.rows) return undefined;

  const { blockWidth: bw, blockHeight: bh } = image;
  const canvas = new OffscreenCanvas(TILE, TILE);
  const context = canvas.getContext('2d');

  if (!context) return undefined;
  context.imageSmoothingQuality = 'high';

  const [c0, c1] = [Math.floor(x0 / bw), Math.min(image.blocksPerRow - 1, Math.floor((x0 + TILE * scale - 1) / bw))];
  const [r0, r1] = [Math.floor(y0 / bh), Math.min(image.blocksPerColumn - 1, Math.floor((y0 + TILE * scale - 1) / bh))];
  const draws: Promise<void>[] = [];

  for (let r = r0; r <= r1; r += 1) {
    for (let c = c0; c <= c1; c += 1) {
      draws.push(
        blockImage(open, index, r * image.blocksPerRow + c).then((block) => {
          if (block) context.drawImage(block, (c * bw - x0) / scale, (r * bh - y0) / scale, bw / scale, bh / scale);
        }),
      );
    }
  }
  await Promise.all(draws);

  return canvas.transferToImageBitmap();
};

/** A tile URL `nitf://<file>/<image>/{z}/{x}/{y}` (its numbers in) drawn from its file; `false` for another URL */
export const nitfTile = (url: string): Promise<ImageBitmap | undefined> | false => {
  const match = /^nitf:\/\/(.+)\/(\d+)\/(\d+)\/(\d+)\/(\d+)$/.exec(url);

  if (!match) return false;

  const [, file = '', index, z, x, y] = match;

  return openNitf(file).then((open) => nitfTileOf(open, Number(index), Number(z), Number(x), Number(y)));
};

/**
 * Cloud-Optimized GeoTIFF, the reading of its head: the TIFF (or BigTIFF) header and image file directories, read by
 * range requests (the first 64 KiB, where a COG keeps them, then any array beyond), into what a raster needs to draw
 * it: its levels (the full image and its overviews, tiled), how its tiles are compressed and laid out, and where it
 * stands (its CRS's EPSG code and its pixels' place in it, from the GeoTIFF keys). The tiles themselves are decoded by
 * `basemap/cog.ts`.
 */

import { fetchOk } from '../util/fetch.ts';
import { withHeaders } from '../util/requests.ts';

/** The bytes read first: a COG's directories come before its tiles */
const HEAD = 64 * 1024;

/** One level of a COG, tiled: the full image or an overview */
export interface CogLevel {
  width: number;
  height: number;
  tileWidth: number;
  tileHeight: number;
  /** Where each tile's bytes are, and how many, rows of tiles from the north; 0 bytes for a tile left out */
  offsets: number[];
  counts: number[];
}

/** How a COG's tiles are decoded: the same for all of them (the page sends it to the workers with the tiles) */
export interface CogDecoding {
  /** TIFF's codes: 1 none, 5 LZW, 7 JPEG, 8 and 32946 Deflate, 50001 WebP */
  compression: number;
  /** 1 none, 2 horizontal differencing, 3 floating point */
  predictor: number;
  /** Bits of a sample: 8, 16, 32 or 64 */
  bits: number;
  format: 'uint' | 'int' | 'float';
  /** Samples a pixel, interleaved */
  samples: number;
  /** TIFF's photometric interpretation: 1 grey, 2 RGB, 6 YCbCr (JPEG)… */
  photometric: number;
  /** The tiles' bytes are little-endian */
  little: boolean;
  /** The JPEG tables the tiles share */
  jpegTables?: Uint8Array;
  /** The value of no data (GDAL's) */
  nodata?: number;
  /** The colors of one sample's values (`RasterOptions.ramp`): 256 texels RGBA from `min` to `max` */
  colors?: { rgba: Uint8Array; min: number; max: number };
}

/** A COG's head: its levels (the finest first), their decoding, and where its pixels stand */
export interface Cog {
  url: string;
  levels: CogLevel[];
  decoding: CogDecoding;
  /** The EPSG code of its CRS, from its GeoTIFF keys; undefined for one of its own */
  epsg: number | undefined;
  /** The top-left corner of its top-left pixel, CRS units */
  origin: [x: number, y: number];
  /** The size of a pixel of the full image, CRS units */
  resolution: [x: number, y: number];
}

/** Bytes of each TIFF field type */
const SIZES: Record<number, number> = { 1: 1, 2: 1, 3: 2, 4: 4, 5: 8, 6: 1, 7: 1, 8: 2, 9: 4, 10: 8, 11: 4, 12: 8 };
const BIG_SIZES: Record<number, number> = { 16: 8, 17: 8, 18: 8 };

const TAGS = {
  subfileType: 254,
  width: 256,
  height: 257,
  bits: 258,
  compression: 259,
  photometric: 262,
  samples: 277,
  planar: 284,
  predictor: 317,
  tileWidth: 322,
  tileHeight: 323,
  tileOffsets: 324,
  tileCounts: 325,
  sampleFormat: 339,
  jpegTables: 347,
  pixelScale: 33550,
  tiepoint: 33922,
  transformation: 34264,
  geoKeys: 34735,
  nodata: 42113,
} as const;

/** TIFF's sample formats */
const FORMATS: Record<number, CogDecoding['format']> = { 1: 'uint', 2: 'int', 3: 'float' };

/** A directory's fields: their values as numbers, or the bytes of those of bytes and text */
type Fields = Map<number, number[] | Uint8Array>;

/** Reads bytes of the file: within the head read first, else asked by a range request */
type Read = (offset: number, length: number) => Promise<DataView>;

const reader = (url: string, head: ArrayBuffer, signal: AbortSignal | undefined): Read => {
  return async (offset, length) => {
    if (offset + length <= head.byteLength) return new DataView(head, offset, length);

    const response = await fetchOk(url, rangeInit(url, offset, length, signal));
    const bytes = await response.arrayBuffer();

    // A server that sends the whole file
    return response.status === 206 ? new DataView(bytes) : new DataView(bytes, offset, length);
  };
};

/** The request of `length` bytes from `offset` of `url`, with the page's headers for it */
export const rangeInit = (url: string, offset: number, length: number, signal?: AbortSignal): RequestInit =>
  withHeaders(url, { headers: { Range: `bytes=${offset}-${offset + length - 1}` }, ...(signal ? { signal } : {}) });

/** A number of a field's type at `at` */
const valueAt = (view: DataView, at: number, type: number, little: boolean): number => {
  switch (type) {
    case 3:
      return view.getUint16(at, little);
    case 4:
      return view.getUint32(at, little);
    case 5:
      return view.getUint32(at, little) / view.getUint32(at + 4, little);
    case 6:
      return view.getInt8(at);
    case 8:
      return view.getInt16(at, little);
    case 9:
      return view.getInt32(at, little);
    case 10:
      return view.getInt32(at, little) / view.getInt32(at + 4, little);
    case 11:
      return view.getFloat32(at, little);
    case 12:
      return view.getFloat64(at, little);
    case 16:
    case 18:
      return Number(view.getBigUint64(at, little));
    case 17:
      return Number(view.getBigInt64(at, little));
    default:
      return view.getUint8(at);
  }
};

/** The fields of the directory at `offset` and the offset of the next (0: none) */
const readDirectory = async (
  read: Read,
  offset: number,
  little: boolean,
  big: boolean,
): Promise<{ fields: Fields; next: number }> => {
  const countView = await read(offset, big ? 8 : 2);
  const count = big ? Number(countView.getBigUint64(0, little)) : countView.getUint16(0, little);
  const entry = big ? 20 : 12;
  const start = offset + (big ? 8 : 2);
  const view = await read(start, count * entry + (big ? 8 : 4));
  const fields: Fields = new Map();

  await Promise.all(
    Array.from({ length: count }, async (_, i) => {
      const at = i * entry;
      const tag = view.getUint16(at, little);
      const type = view.getUint16(at + 2, little);
      const n = big ? Number(view.getBigUint64(at + 4, little)) : view.getUint32(at + 4, little);
      const size = SIZES[type] ?? BIG_SIZES[type];

      if (size === undefined) return;

      const inline = n * size <= (big ? 8 : 4);
      const valueAt0 = at + (big ? 12 : 8);
      const values = inline
        ? new DataView(view.buffer, view.byteOffset + valueAt0, n * size)
        : await read(big ? Number(view.getBigUint64(valueAt0, little)) : view.getUint32(valueAt0, little), n * size);

      fields.set(
        tag,
        type === 1 || type === 2 || type === 7
          ? new Uint8Array(values.buffer, values.byteOffset, n)
          : Array.from({ length: n }, (_, k) => valueAt(values, k * size, type, little)),
      );
    }),
  );

  const nextAt = count * entry;
  const next = big ? Number(view.getBigUint64(nextAt, little)) : view.getUint32(nextAt, little);

  return { fields, next };
};

/** A field's numbers (none for bytes or text) */
const numbers = (fields: Fields, tag: number): number[] => {
  const value = fields.get(tag);

  return Array.isArray(value) ? value : [];
};

/** A field's first number, else `fallback` */
const first = (fields: Fields, tag: number, fallback: number): number => numbers(fields, tag)[0] ?? fallback;

/** A field's text (ASCII, its final NUL left out) */
const text = (fields: Fields, tag: number): string | undefined => {
  const value = fields.get(tag);

  return value instanceof Uint8Array ? new TextDecoder().decode(value).replace(/\0+$/, '') : undefined;
};

/** The GeoTIFF keys of a directory: key → its number (those stored in other fields left out) */
const geoKeys = (fields: Fields): Map<number, number> => {
  const directory = numbers(fields, TAGS.geoKeys);
  const count = directory[3] ?? 0;

  return new Map(
    Array.from({ length: count }, (_, i) => directory.slice(4 + 4 * i, 8 + 4 * i))
      .filter(([, location]) => location === 0)
      .map(([key = 0, , , value = 0]) => [key, value]),
  );
};

/** Where the pixels stand: the corner of the top-left pixel and the pixels' size, CRS units */
const placement = (
  fields: Fields,
  pixelIsPoint: boolean,
): { origin: [number, number]; resolution: [number, number] } => {
  const matrix = numbers(fields, TAGS.transformation);
  const [i = 0, j = 0, , x = 0, y = 0] = numbers(fields, TAGS.tiepoint);
  const [sx, sy] = matrix.length >= 16 ? [matrix[0] ?? 1, -(matrix[5] ?? -1)] : numbers(fields, TAGS.pixelScale);

  if (sx === undefined || sy === undefined) throw new Error('isard: a GeoTIFF without its place (no pixel scale)');
  if (matrix.length >= 16 && (matrix[1] !== 0 || matrix[4] !== 0)) {
    throw new Error('isard: a rotated GeoTIFF is not read');
  }

  const [ox, oy] = matrix.length >= 16 ? [matrix[3] ?? 0, matrix[7] ?? 0] : [x - i * sx, y + j * sy];
  // A point's coordinates are those of its pixel's center
  const shift = pixelIsPoint ? 0.5 : 0;

  return { origin: [ox - shift * sx, oy + shift * sy], resolution: [sx, sy] };
};

/** A level of the directory, tiled; undefined for a striped image */
const level = (fields: Fields): CogLevel | undefined => {
  const tileWidth = first(fields, TAGS.tileWidth, 0);
  const tileHeight = first(fields, TAGS.tileHeight, 0);

  if (tileWidth === 0 || tileHeight === 0) return undefined;

  return {
    width: first(fields, TAGS.width, 0),
    height: first(fields, TAGS.height, 0),
    tileWidth,
    tileHeight,
    offsets: numbers(fields, TAGS.tileOffsets),
    counts: numbers(fields, TAGS.tileCounts),
  };
};

/** How the tiles of the full image's directory decode */
const decodingOf = (fields: Fields, little: boolean): CogDecoding => {
  const format = first(fields, TAGS.sampleFormat, 1);
  const tables = fields.get(TAGS.jpegTables);
  const nodata = Number.parseFloat(text(fields, TAGS.nodata) ?? '');

  if (first(fields, TAGS.planar, 1) !== 1) throw new Error('isard: a GeoTIFF of separate planes is not read');

  return {
    compression: first(fields, TAGS.compression, 1),
    predictor: first(fields, TAGS.predictor, 1),
    bits: first(fields, TAGS.bits, 8),
    format: FORMATS[format] ?? 'uint',
    samples: first(fields, TAGS.samples, 1),
    photometric: first(fields, TAGS.photometric, 1),
    little,
    ...(tables instanceof Uint8Array ? { jpegTables: tables.slice() } : {}),
    ...(Number.isNaN(nodata) ? {} : { nodata }),
  };
};

/**
 * The head of the Cloud-Optimized GeoTIFF at `url`: its levels (the full image and its overviews; masks left out), how
 * its tiles decode, its CRS and its pixels' place. Rejects for a file not tiled, of separate planes, or rotated
 */
export const readCog = async (url: string, signal?: AbortSignal): Promise<Cog> => {
  const response = await fetchOk(url, rangeInit(url, 0, HEAD, signal));
  const head = await response.arrayBuffer();
  const start = new DataView(head);
  const order = start.getUint16(0, false);

  if (order !== 0x4949 && order !== 0x4d4d) throw new Error(`isard: ${url} is no TIFF`);

  const little = order === 0x4949;
  const big = start.getUint16(2, little) === 43;
  const read = reader(url, head, signal);
  const directories: Fields[] = [];

  for (
    let offset = big ? Number(start.getBigUint64(8, little)) : start.getUint32(4, little);
    offset !== 0 && directories.length < 64;
  ) {
    const { fields, next } = await readDirectory(read, offset, little, big);

    directories.push(fields);
    offset = next;
  }

  const [full] = directories;

  if (!full) throw new Error(`isard: ${url} has no image`);

  // The full image, then its reduced images that are not masks (bit 1: reduced, bit 4: a mask)
  const levels = directories
    .filter((fields, i) => i === 0 || (first(fields, TAGS.subfileType, 0) & 5) === 1)
    .map(level)
    .filter((found) => found !== undefined)
    .sort((a, b) => b.width - a.width);

  if (levels.length === 0) throw new Error(`isard: ${url} is not tiled (no COG)`);

  const keys = geoKeys(full);
  const code = keys.get(3072) ?? keys.get(2048);

  return {
    url,
    levels,
    decoding: decodingOf(full, little),
    epsg: code === undefined || code === 32767 ? undefined : code,
    ...placement(full, keys.get(1025) === 2),
  };
};

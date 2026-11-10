/**
 * Cloud-Optimized GeoTIFF, the decoding of its tiles: each tile's bytes (a range request) decompressed (LZW, Deflate;
 * JPEG and WebP by the browser), its predictor undone, its samples read as the file stores them, then turned into an
 * image (RGB, or one sample colored by a ramp) for a raster, or into values (the first sample) for the relief. Run in
 * a worker of the map, or in the page without workers. The values of a Mercator tile are sampled from its mosaic as
 * `resample` does the colors.
 */

import type { CogDecoding } from '../data/tiff.ts';
import { rangeInit } from '../data/tiff.ts';
import { httpError, request } from '../util/fetch.ts';
import { Lru } from '../util/lru.ts';
import type { Job, Placed } from './resample.ts';

/** A tile's samples as the file stores them, interleaved */
type Samples =
  | Uint8Array
  | Int8Array
  | Uint16Array
  | Int16Array
  | Uint32Array
  | Int32Array
  | Float32Array
  | Float64Array;

/** Source tiles of values kept decoded, as `SOURCE_CACHE` */
const VALUES_CACHE = 96;

/** TIFF's LZW: codes of 9 to 12 bits, most significant bit first, the width growing a code early; `size` bytes out */
export const lzw = (input: Uint8Array, size: number): Uint8Array => {
  const out = new Uint8Array(size);
  const prefix = new Int32Array(4096);
  const suffix = new Uint8Array(4096);
  const length = new Uint16Array(4096);
  const head = new Uint8Array(4096);

  for (let i = 0; i < 256; i += 1) {
    suffix[i] = i;
    head[i] = i;
    length[i] = 1;
  }

  let [next, width, bit, previous, at] = [258, 9, 0, -1, 0];
  /** Writes the bytes of code `code` */
  const write = (code: number) => {
    const n = length[code] as number;

    if (at + n > size) return;
    for (let c = code, k = at + n - 1; k >= at; k -= 1) {
      out[k] = suffix[c] as number;
      c = prefix[c] as number;
    }
    at += n;
  };
  const add = (code: number, byte: number) => {
    if (next >= 4096) return;
    prefix[next] = code;
    suffix[next] = byte;
    head[next] = head[code] as number;
    length[next] = (length[code] as number) + 1;
    next += 1;
  };

  while (bit + width <= input.length * 8) {
    const byte = bit >>> 3;
    const word = ((input[byte] ?? 0) << 16) | ((input[byte + 1] ?? 0) << 8) | (input[byte + 2] ?? 0);
    const code = (word >>> (24 - (bit & 7) - width)) & ((1 << width) - 1);

    bit += width;
    if (code === 257) break;
    if (code === 256) {
      [next, width, previous] = [258, 9, -1];
      continue;
    }
    if (previous < 0) write(code);
    else if (code < next) {
      write(code);
      add(previous, head[code] as number);
    } else {
      add(previous, head[previous] as number);
      write(next - 1);
    }
    previous = code;
    if (next + 1 >= 1 << width && width < 12) width += 1;
  }

  return out;
};

/** Deflate (zlib) undone by the browser */
const inflate = async (bytes: Uint8Array<ArrayBuffer>): Promise<Uint8Array> =>
  new Uint8Array(
    await new Response(new Blob([bytes]).stream().pipeThrough(new DecompressionStream('deflate'))).arrayBuffer(),
  );

/** The floating point predictor undone, row by row (bytes differenced, then a value's bytes, most significant first,
 * spread over the row): the values little-endian */
const undoFloatPredictor = (bytes: Uint8Array, width: number, height: number, d: CogDecoding): Uint8Array => {
  const size = d.bits / 8;
  const n = width * d.samples;
  const row = n * size;
  const out = new Uint8Array(row * height);

  for (let r = 0; r < height; r += 1) {
    const start = r * row;

    for (let k = start + 1; k < start + row; k += 1) bytes[k] = ((bytes[k] as number) + (bytes[k - 1] as number)) & 255;
    for (let k = 0; k < n; k += 1) {
      for (let b = 0; b < size; b += 1) out[start + k * size + (size - 1 - b)] = bytes[start + b * n + k] as number;
    }
  }

  return out;
};

/** Integer samples as unsigned ones of their size */
const unsignedOf = (buffer: ArrayBufferLike, size: number, count: number): Uint8Array | Uint16Array | Uint32Array => {
  if (size === 2) return new Uint16Array(buffer, 0, count);

  return size === 4 ? new Uint32Array(buffer, 0, count) : new Uint8Array(buffer, 0, count);
};

/** The samples of a tile's bytes decompressed: big-endian ones swapped, the horizontal predictor undone */
const samplesOf = (bytes: Uint8Array, width: number, height: number, d: CogDecoding): Samples => {
  const size = d.bits / 8;
  const floatPredicted = d.predictor === 3;
  const data = floatPredicted ? undoFloatPredictor(bytes, width, height, d) : bytes.slice();

  if (!d.little && !floatPredicted && size > 1) {
    for (let k = 0; k + size <= data.length; k += size) data.subarray(k, k + size).reverse();
  }

  const buffer = data.buffer;
  const count = Math.floor(data.length / size);
  // The integers as unsigned, of their size: the differencing wraps as they do
  const differenced = d.format === 'float' ? undefined : unsignedOf(buffer, size, count);

  // Horizontal differencing, each sample from the one of the pixel before (wrapping, as the integers do)
  if (d.predictor === 2 && differenced) {
    const n = width * d.samples;

    for (let r = 0; r < height; r += 1) {
      for (let k = r * n + d.samples; k < (r + 1) * n; k += 1) {
        differenced[k] = (differenced[k] as number) + (differenced[k - d.samples] as number);
      }
    }
  }
  if (d.format === 'float') return size === 8 ? new Float64Array(buffer, 0, count) : new Float32Array(buffer, 0, count);
  if (d.format === 'int') {
    if (size === 1) return new Int8Array(buffer, 0, count);

    return size === 2 ? new Int16Array(buffer, 0, count) : new Int32Array(buffer, 0, count);
  }

  return differenced ?? new Uint8Array(buffer, 0, count);
};

/** The bytes of a tile, decompressed (LZW, Deflate or none) */
const decompress = async (bytes: Uint8Array<ArrayBuffer>, width: number, height: number, d: CogDecoding) => {
  if (d.compression === 1) return bytes;
  if (d.compression === 5) return lzw(bytes, width * height * d.samples * (d.bits / 8));
  if (d.compression === 8 || d.compression === 32946) return inflate(bytes);

  throw new Error(`isard: a GeoTIFF of compression ${d.compression} is not read (none, LZW, Deflate, JPEG, WebP)`);
};

/** A value that is no data: NaN or the file's no-data value */
const missing = (v: number, d: CogDecoding) => Number.isNaN(v) || v === d.nodata;

/**
 * A tile's pixels as RGBA: RGB (and its alpha) of 8 or 16 bits, or the first sample (grey and its alpha) colored by
 * `colors`, else grey if of a byte. No data transparent
 */
export const rgbaOf = (samples: Samples, pixels: number, d: CogDecoding): Uint8ClampedArray<ArrayBuffer> => {
  const out = new Uint8ClampedArray(pixels * 4);
  const s = d.samples;
  const shift = d.bits === 16 ? 8 : 0;

  if (s >= 3 && d.photometric !== 1) {
    for (let p = 0; p < pixels; p += 1) {
      const [r, g, b] = [samples[p * s] as number, samples[p * s + 1] as number, samples[p * s + 2] as number];

      if (missing(r, d) && missing(g, d) && missing(b, d)) continue;
      out[4 * p] = r >> shift;
      out[4 * p + 1] = g >> shift;
      out[4 * p + 2] = b >> shift;
      out[4 * p + 3] = s >= 4 ? (samples[p * s + 3] as number) >> shift : 255;
    }

    return out;
  }

  const colors = d.colors;
  const scale = colors ? 255 / (colors.max - colors.min || 1) : 1;

  for (let p = 0; p < pixels; p += 1) {
    const v = samples[p * s] as number;

    if (missing(v, d)) continue;

    const alpha = s === 2 ? (samples[p * s + 1] as number) >> shift : 255;

    if (colors) {
      const t = 4 * Math.max(0, Math.min(255, Math.round((v - colors.min) * scale)));

      out[4 * p] = colors.rgba[t] as number;
      out[4 * p + 1] = colors.rgba[t + 1] as number;
      out[4 * p + 2] = colors.rgba[t + 2] as number;
      out[4 * p + 3] = ((colors.rgba[t + 3] as number) * alpha) / 255;
    } else {
      out[4 * p] = v >> shift;
      out[4 * p + 1] = v >> shift;
      out[4 * p + 2] = v >> shift;
      out[4 * p + 3] = alpha;
    }
  }

  return out;
};

/** A tile's values: its first sample, NaN where there is no data */
export const valuesOf = (samples: Samples, pixels: number, d: CogDecoding): Float32Array => {
  const out = new Float32Array(pixels);

  for (let p = 0; p < pixels; p += 1) {
    const v = samples[p * d.samples] as number;

    out[p] = missing(v, d) ? Number.NaN : v;
  }

  return out;
};

/** The bytes of a source tile (a range of the file); null where the file has none */
const tileBytes = async (s: Placed, signal?: AbortSignal): Promise<Uint8Array<ArrayBuffer> | null> => {
  const [offset, length] = s.range ?? [0, 0];

  if (length === 0) return null;

  const response = await request(s.url, rangeInit(offset, length, signal));

  if (!response.ok) throw httpError(s.url, response.status);

  const bytes = new Uint8Array(await response.arrayBuffer());

  // A server that sends the whole file
  return response.status === 206 ? bytes : bytes.slice(offset, offset + length);
};

/** The samples of a source tile (LZW, Deflate or none) */
export const tileSamples = async (s: Placed, d: CogDecoding, signal?: AbortSignal): Promise<Samples | null> => {
  const bytes = await tileBytes(s, signal);

  return bytes && samplesOf(await decompress(bytes, s.w, s.h, d), s.w, s.h, d);
};

/** A source tile as an image: JPEG (with the file's tables) and WebP decoded by the browser, the others here */
export const cogImage = async (s: Placed, d: CogDecoding): Promise<ImageBitmap | null> => {
  if (d.compression === 7 || d.compression === 50001) {
    const bytes = await tileBytes(s);

    if (!bytes) return null;

    // The tables (their SOI to their EOI) before the tile's markers (after its SOI)
    const tables = d.jpegTables;
    const jpeg = d.compression === 7 && tables ? new Blob([tables.slice(0, -2), bytes.slice(2)]) : new Blob([bytes]);

    return createImageBitmap(jpeg);
  }

  const samples = await tileSamples(s, d);

  return samples && createImageBitmap(new ImageData(rgbaOf(samples, s.w * s.h, d), s.w, s.h));
};

/**
 * Samples the values of a `size` × `size` tile from a mosaic of `width` × `height` values through the mesh of a job,
 * as `resample` does the colors: bilinear between the values there, NaN where there are none
 */
export const resampleValues = (
  source: Float32Array,
  width: number,
  height: number,
  mesh: Float32Array,
  n: number,
  size: number,
): Float32Array => {
  const out = new Float32Array(size * size).fill(Number.NaN);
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
      const w00 = (1 - tx) * (1 - ty);
      const w10 = tx * (1 - ty);
      const w01 = (1 - tx) * ty;
      const w11 = tx * ty;
      const sx =
        w00 * (mesh[a] as number) +
        w10 * (mesh[a + 2] as number) +
        w01 * (mesh[b] as number) +
        w11 * (mesh[b + 2] as number) -
        0.5;
      const sy =
        w00 * (mesh[a + 1] as number) +
        w10 * (mesh[a + 3] as number) +
        w01 * (mesh[b + 1] as number) +
        w11 * (mesh[b + 3] as number) -
        0.5;

      if (!(sx > -1 && sy > -1 && sx < width && sy < height)) continue;

      const x0 = Math.floor(sx);
      const y0 = Math.floor(sy);
      const kx = sx - x0;
      const ky = sy - y0;
      let sum = 0;
      let weight = 0;

      for (let k = 0; k < 4; k += 1) {
        const x = Math.max(0, Math.min(width - 1, x0 + (k & 1)));
        const y = Math.max(0, Math.min(height - 1, y0 + (k >> 1)));
        const v = source[y * width + x] as number;
        const w = (k & 1 ? kx : 1 - kx) * (k >> 1 ? ky : 1 - ky);

        if (Number.isNaN(v) || w <= 0) continue;
        sum += w * v;
        weight += w;
      }
      if (weight > 0) out[row * size + col] = sum / weight;
    }
  }

  return out;
};

/** Draws the values of a planned tile of a COG (its first sample): null where it has none */
export type DrawValues = (job: Job, signal: AbortSignal) => Promise<Float32Array | null>;

/** Draws the values of planned tiles of COGs, keeping `cached` source tiles decoded (by the page, or a worker) */
export const valuesResampler = (cached = VALUES_CACHE): { draw: DrawValues; cache: { capacity: number } } => {
  const cache = new Lru<string, Promise<Float32Array | null>>(cached);
  const values = (s: Placed, d: CogDecoding): Promise<Float32Array | null> => {
    const key = `${s.url}#${s.range?.[0] ?? 0}`;
    const kept = cache.get(key);

    if (kept) return kept;

    const loading = tileSamples(s, d).then((samples) => samples && valuesOf(samples, s.w * s.h, d));

    // A failure is not kept: the engine's retry fetches again
    loading.catch(() => cache.delete(key));
    cache.set(key, loading);

    return loading;
  };
  const draw: DrawValues = async (job, signal) => {
    const d = job.cog;

    if (!d) return null;

    const tiles = await Promise.all(job.sources.map(async (s) => [s, await values(s, d)] as const));

    signal.throwIfAborted();
    if (!tiles.some(([, v]) => v)) return null;

    // The mosaic of the source tiles, their parts beyond the image (`valid`) left out
    const mosaic = new Float32Array(job.width * job.height).fill(Number.NaN);

    tiles.forEach(([s, v]) => {
      if (!v) return;

      const [w, h] = s.valid ?? [s.w, s.h];

      for (let row = 0; row < h; row += 1) {
        mosaic.set(v.subarray(row * s.w, row * s.w + w), (s.y + row) * job.width + s.x);
      }
    });

    const out = resampleValues(mosaic, job.width, job.height, job.mesh, job.n, job.size);

    return out.some((v) => !Number.isNaN(v)) ? out : null;
  };

  return { draw, cache };
};

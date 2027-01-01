/**
 * The files a feature layer is given (`data: { url | bytes | parts, format }`): GeoJSON, KML, GPX, CSV, TopoJSON and
 * Shapefile, read by the features module (`bindings/features` on `isard_data::features::formats`) into the layer's
 * columns, in the decoding worker (the page's compiled module sent with the job), or in the page without workers. A
 * zipped Shapefile's parts are inflated by the browser (`DecompressionStream`), then read by the module. What the page
 * does with the columns (their CRS, Mercator) is in `features.ts`.
 */

import type { FeatureFile } from '../generated/data/files.ts';
import {
  type FileFeatures,
  initSync,
  readFile,
  readShapefile,
  readsEncoding,
  shapefileInZip,
} from '../generated/wasm/isard_features.js';
import embedded from '../generated/wasm/isard_features_wasm.js';
import { bytesOfBase64 } from '../util/base64.ts';
import { fetchOk, httpError, request } from '../util/fetch.ts';
import type { AttributeColumn, GeometryKind } from './columns.ts';

/** A Shapefile's parts given one by one (files dropped together): its `.shp`, and as far as given its attributes
 * (`.dbf`), CRS (`.prj`'s WKT) and encoding (`.cpg`: `UTF-8`, `1252`, any label the browser decodes) */
export interface ShapefileParts {
  shp: Uint8Array;
  dbf?: Uint8Array | undefined;
  prj?: string | undefined;
  cpg?: string | undefined;
}

/** A file of features as the worker reads it: where its bytes are and how to read them (what the page keeps of
 * `FeatureFile`, the CRS, stays on the page) */
export type FeatureFileSource = Omit<FeatureFile, 'crs'>;

/** A file's features as the worker read them: their geometry in the file's CRS (Mercator is the page's), the CRS the
 * file names (a GeoJSON's `crs` member, a Shapefile's `.prj`), their attributes a column each */
export interface FeatureFileRead {
  positions: Float64Array;
  heights: Float64Array | undefined;
  offsets: Uint32Array[];
  /** The name of the CRS a GeoJSON names */
  crs: string | undefined;
  /** A Shapefile's `.prj`: its CRS's WKT */
  prj: string | undefined;
  attributes: [string, AttributeColumn][];
}

/** The buffers of a read file, moved to the page rather than copied */
export const transfersOf = (read: FeatureFileRead): ArrayBuffer[] => {
  const buffers: ArrayBufferLike[] = [read.positions.buffer, ...read.offsets.map((o) => o.buffer)];

  if (read.heights) buffers.push(read.heights.buffer);
  for (const [, column] of read.attributes) {
    if (column.type === 'numbers') buffers.push(column.values.buffer);
    if (column.type === 'strings') buffers.push(column.offsets.buffer, column.bytes.buffer);
    if (column.type !== 'values' && column.valid) buffers.push(column.valid.buffer);
  }

  return [...new Set(buffers)].filter((b) => b instanceof ArrayBuffer);
};

// ── The features module ──

/** The features module compiled on the page from the package's bytes, sent to the workers with their jobs */
let compiled: WebAssembly.Module | undefined;

/** Whether the features module is instantiated in this thread */
const instance: { ready: boolean; memory?: WebAssembly.Memory } = { ready: false };

/** The features module compiled, on the page: with the first table or file a layer is given or the first expression
 * the page evaluates (`style/values.ts`) */
export const compiledFeaturesModule = (): WebAssembly.Module => {
  if (compiled) return compiled;
  if (embedded === undefined) throw new Error("isard: the features module is the page's, not a worker's");
  compiled = new WebAssembly.Module(bytesOfBase64(embedded));

  return compiled;
};

/** The features module instantiated in this thread, once: from the module the page compiled */
export const featuresModule = (module: WebAssembly.Module = compiledFeaturesModule()): void => {
  if (instance.ready) return;
  instance.memory = initSync({ module }).memory;
  instance.ready = true;
};

/** The bytes the features module takes in this thread */
export const featuresBytes = (): number => instance.memory?.buffer.byteLength ?? 0;

// ── Reading ──

/** The geometry kinds as the features module numbers them */
export const KIND_NUMBERS: Record<GeometryKind, number> = { points: 0, lines: 1, polygons: 2 };

const utf8 = new TextDecoder();

/** The bytes at a URL, with the page's request rules */
const bytesAt = async (url: string, signal: AbortSignal | undefined): Promise<Uint8Array> =>
  new Uint8Array(await (await fetchOk(url, signal ? { signal } : {})).arrayBuffer());

/** The statuses of a part that is not there: 403 too, an object store's answer for a missing file */
const MISSING = [403, 404, 410];

/** A part beside a `.shp` (its `.dbf`, `.prj`, `.cpg`): undefined when missing. A server's failure is an error (without
 * its `.prj`, the file would be placed elsewhere); a request the browser refuses is said and taken as missing: a 404
 * without CORS headers looks the same */
const besideShp = async (url: string, extension: string, signal: AbortSignal | undefined) => {
  const part = url.replace(/\.shp(?=[?#]|$)/i, `.${extension}`);
  const response = await request(part, signal ? { signal } : {}).catch((error: unknown) => {
    if (signal?.aborted) throw error;
    console.warn(`isard: ${part} could not be read: the Shapefile read without it`, error);

    return undefined;
  });

  if (!response || MISSING.includes(response.status)) return undefined;
  if (!response.ok) throw httpError(part, response.status);

  return new Uint8Array(await response.arrayBuffer());
};

/** Deflated bytes inflated by the browser, up to `limit` bytes: a small archive may hold gigabytes of zeros */
const inflate = async (bytes: Uint8Array, limit: number): Promise<Uint8Array> => {
  const reader = new Blob([bytes as Uint8Array<ArrayBuffer>])
    .stream()
    .pipeThrough(new DecompressionStream('deflate-raw'))
    .getReader();
  const chunks: Uint8Array<ArrayBuffer>[] = [];
  let length = 0;

  for (let read = await reader.read(); !read.done; read = await reader.read()) {
    length += read.value.length;
    if (length > limit) {
      await reader.cancel();
      throw new Error('isard: the zip file is not read: a part of its Shapefile inflates out of proportion');
    }
    chunks.push(read.value);
  }

  return new Uint8Array(await new Blob(chunks).arrayBuffer());
};

/** The parts of the Shapefile of base name `name` in a zip archive: found by the module, inflated by the browser */
const partsInZip = async (archive: Uint8Array, name: string | undefined): Promise<ShapefileParts> => {
  // For the .shp, .dbf, .prj and .cpg: start, end, compression and the most bytes inflated, -1 for one missing
  const places = shapefileInZip(archive, name ?? '');
  const part = (index: number): Promise<Uint8Array | undefined> => {
    const [start = -1, end = -1, method = -1, limit = 0] = places.subarray(4 * index, 4 * index + 4);

    if (start < 0) return Promise.resolve(undefined);

    const bytes = archive.subarray(start, end);

    return method === 0 ? Promise.resolve(bytes) : inflate(bytes, limit);
  };
  const [shp, dbf, prj, cpg] = await Promise.all([0, 1, 2, 3].map(part));

  if (!shp) throw new Error('isard: no .shp in the archive');

  return { shp, dbf, prj: prj && utf8.decode(prj), cpg: cpg && utf8.decode(cpg) };
};

/** A Shapefile's parts: given, beside its `.shp`'s URL, or in its zip archive */
const shapefileParts = async (file: FeatureFileSource, signal: AbortSignal | undefined): Promise<ShapefileParts> => {
  if (file.parts) return file.parts;

  const { url } = file;

  if (url !== undefined && /\.shp(?:[?#].*)?$/i.test(url)) {
    const [shp, dbf, prj, cpg] = await Promise.all([
      bytesAt(url, signal),
      ...['dbf', 'prj', 'cpg'].map((extension) => besideShp(url, extension, signal)),
    ]);

    return { shp: shp ?? new Uint8Array(), dbf, prj: prj && utf8.decode(prj), cpg: cpg && utf8.decode(cpg) };
  }

  return partsInZip(await fileBytes(file, signal), file.name);
};

/** A file's bytes: given, or fetched */
const fileBytes = async (file: FeatureFileSource, signal: AbortSignal | undefined): Promise<Uint8Array> => {
  if (file.bytes) return file.bytes instanceof Uint8Array ? file.bytes : new Uint8Array(file.bytes);
  if (file.url === undefined) throw new Error(`isard: a ${file.format} file without its url nor its bytes`);

  return bytesAt(file.url, signal);
};

/** The decoder of an encoding as a `.cpg` names it (`1251`, `ANSI_1251`, `KOI8-R`); undefined for one the browser
 * does not know */
const decoderOf = (label: string): TextDecoder | undefined => {
  const name = label.trim().replace(/^ansi_/i, '');

  try {
    return new TextDecoder(/^\d+$/.test(name) ? `windows-${name}` : name);
  } catch {
    return undefined;
  }
};

/** A text the module read as Latin-1 (each byte a character), decoded again */
const textAgain = (latin1: string, decoder: TextDecoder): string =>
  decoder.decode(Uint8Array.from(latin1, (c) => c.charCodeAt(0)));

/** A column of texts the module read as Latin-1 (each byte a character), decoded again in the `.cpg`'s encoding */
const decodedAgain = (column: AttributeColumn, decoder: TextDecoder): AttributeColumn => {
  if (column.type !== 'strings') return column;

  const length = column.offsets.length - 1;
  const values = Array.from({ length }, (_, i) => {
    if (column.valid && column.valid[i] === 0) return null;

    return textAgain(utf8.decode(column.bytes.subarray(column.offsets[i], column.offsets[i + 1])), decoder);
  });

  return { type: 'values', values };
};

/** Column `index` of a read file, as the layer's columns hold it */
const columnOf = (features: FileFeatures, index: number): AttributeColumn => {
  const type = features.columnType(index);

  if (type === 0) return { type: 'numbers', values: features.numbers(index), valid: features.valid(index) };
  if (type === 1) {
    const offsets = features.textOffsets(index);

    return {
      type: 'strings',
      offsets: new Int32Array(offsets.buffer, offsets.byteOffset, offsets.length),
      bytes: features.textBytes(index),
      valid: features.valid(index),
    };
  }

  return { type: 'values', values: JSON.parse(features.values(index)) as unknown[] };
};

/** What the module read, taken out of it (then freed): a file, or a WFS followed's tiles */
export const takenOut = (features: FileFeatures, prj: string | undefined): FeatureFileRead => {
  try {
    return {
      positions: features.positions(),
      heights: features.heights(),
      offsets: Array.from({ length: features.levels() }, (_, level) => features.offsets(level)),
      crs: features.crs(),
      prj,
      attributes: features.names().map((name, index) => [name, columnOf(features, index)]),
    };
  } finally {
    features.free();
  }
};

/** A Shapefile read: its texts in the encoding its `.cpg` names, the browser decoding those the module does not */
const readShapefileParts = (parts: ShapefileParts, kind: GeometryKind): FeatureFileRead => {
  const cpg = parts.cpg?.trim() ?? '';
  const decoder = cpg !== '' && !readsEncoding(cpg) ? decoderOf(cpg) : undefined;
  // Another encoding read byte for byte (Latin-1), then decoded by the browser
  const read = takenOut(
    readShapefile(parts.shp, parts.dbf, decoder ? 'ISO-8859-1' : cpg, KIND_NUMBERS[kind]),
    parts.prj,
  );

  if (!decoder) return read;

  return {
    ...read,
    attributes: read.attributes.map(([name, column]) => [textAgain(name, decoder), decodedAgain(column, decoder)]),
  };
};

/** A file's features in one kind, read by the features module (instantiated here from `module`, the page's) */
export const readFeatureFile = async (
  file: FeatureFileSource,
  kind: GeometryKind,
  module: WebAssembly.Module,
  signal?: AbortSignal,
): Promise<FeatureFileRead> => {
  featuresModule(module);
  if (file.format === 'shapefile') return readShapefileParts(await shapefileParts(file, signal), kind);

  const bytes = await fileBytes(file, signal);
  const { lon = '', lat = '', wkt = '', delimiter = '', name = '' } = file;

  return takenOut(readFile(file.format, bytes, KIND_NUMBERS[kind], lon, lat, wkt, delimiter, name), undefined);
};

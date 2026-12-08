/**
 * Shapefile to GeoJSON, for the feature layers: its geometries (`.shp`), attributes (`.dbf`, in the encoding its
 * `.cpg` or `.cst` names) and CRS (`.prj`), reprojected to longitudes and latitudes.
 *
 * ```ts
 * map.addFills({ data: await loadShapefile('batiments.zip') });
 * ```
 */

import type { CrsLike } from '../geodesy/geodesy.api.ts';
import { prepareGeodesy } from '../geodesy/module.ts';
import { crsOfWkt } from '../geodesy/wkt.ts';
import { request } from '../util/fetch.ts';
import type { Feature, FeatureCollection, Geometry, Position, Properties } from './features.ts';
import { reproject } from './reproject.ts';
import { unzip } from './zip.ts';

/** The parts of a Shapefile: its geometries, and as far as given its attributes, CRS and encoding */
export interface ShapefileParts {
  shp: ArrayBuffer;
  dbf?: ArrayBuffer;
  /** The `.prj`: its CRS's WKT */
  prj?: string;
  /** The `.cpg` (or GeoServer's `.cst`): the attributes' encoding (`UTF-8`, `1252`, `ISO-8859-1`) */
  cpg?: string;
}

export interface ShapefileOptions {
  /** The CRS of the coordinates, over the `.prj`'s (one it cannot place: `registerCrs` names it, then its name) */
  crs?: CrsLike;
}

/** A logical field's values (`?` or blank: unknown) */
const LOGICAL: Record<string, boolean> = { T: true, Y: true, F: false, N: false };

/** The decoder of an encoding as a `.cpg` names it; undefined for one the browser does not know */
const decoderOf = (label: string): TextDecoder | undefined => {
  const l = label.trim().replace(/^ansi_/i, '');

  try {
    return new TextDecoder(/^\d{3,4}$/.test(l) ? `windows-${l}` : l);
  } catch {
    return undefined;
  }
};

/** The attributes of a `.dbf` (dBase III and its kin), record by record; strings in `encoding`, else UTF-8 when it
 * reads as such, else Windows-1252 */
const readDbf = (buffer: ArrayBuffer, encoding: string | undefined): Properties[] => {
  const view = new DataView(buffer);
  const bytes = new Uint8Array(buffer);
  const count = view.getUint32(4, true);
  const headerLength = view.getUint16(8, true);
  const recordLength = view.getUint16(10, true);
  const fields: { name: string; type: string; offset: number; length: number; decimals: number }[] = [];
  const ascii = new TextDecoder('latin1');

  for (let at = 32, offset = 1; at + 32 <= headerLength && bytes[at] !== 0x0d; at += 32) {
    const name = ascii.decode(bytes.subarray(at, at + 11)).replace(/\0.*$/s, '');
    const length = bytes[at + 16] ?? 0;

    fields.push({
      name,
      type: String.fromCharCode(bytes[at + 11] ?? 0x43),
      offset,
      length,
      decimals: bytes[at + 17] ?? 0,
    });
    offset += length;
  }

  const declared = encoding === undefined ? undefined : decoderOf(encoding);
  const utf8 = new TextDecoder('utf-8', { fatal: true });
  const strings =
    declared ??
    (() => {
      try {
        utf8.decode(bytes.subarray(headerLength, headerLength + count * recordLength));

        return new TextDecoder('utf-8');
      } catch {
        return new TextDecoder('windows-1252');
      }
    })();

  return Array.from({ length: count }, (_, i) => {
    const start = headerLength + i * recordLength;
    const record: Properties = {};

    fields.forEach((field) => {
      const raw = bytes.subarray(start + field.offset, start + field.offset + field.length);
      const text = () => strings.decode(raw).replace(/\0+$/, '').trim();

      switch (field.type) {
        case 'N':
        case 'F': {
          const n = Number(ascii.decode(raw).trim());

          record[field.name] = ascii.decode(raw).trim() === '' || !Number.isFinite(n) ? null : n;
          break;
        }
        case 'I':
          record[field.name] = view.getInt32(start + field.offset, true);
          break;
        case 'L': {
          const c = ascii.decode(raw).trim().toUpperCase();

          record[field.name] = LOGICAL[c] ?? null;
          break;
        }
        case 'D': {
          const d = ascii.decode(raw).trim();

          record[field.name] = /^\d{8}$/.test(d) ? `${d.slice(0, 4)}-${d.slice(4, 6)}-${d.slice(6)}` : null;
          break;
        }
        default: {
          const s = text();

          record[field.name] = s === '' ? null : s;
        }
      }
    });

    return record;
  });
};

/** Twice the signed area of a ring: positive counter-clockwise */
const area = (ring: Position[]) =>
  ring.reduce((sum, p, i) => {
    const q = ring[(i + 1) % ring.length] ?? p;

    return sum + p[0] * q[1] - q[0] * p[1];
  }, 0);

/** Whether a point lies inside a ring (even-odd) */
const inside = ([x, y]: Position, ring: Position[]) =>
  ring.reduce((odd, p, i) => {
    const q = ring[(i + ring.length - 1) % ring.length] ?? p;

    return p[1] > y !== q[1] > y && x < ((q[0] - p[0]) * (y - p[1])) / (q[1] - p[1]) + p[0] ? !odd : odd;
  }, false);

/** A Shapefile's rings as polygons: its outer rings are clockwise, its holes counter-clockwise, each hole in the outer
 * ring holding it; in GeoJSON's order (outer rings counter-clockwise) */
const polygons = (rings: Position[][]): Position[][][] => {
  const outers: Position[][][] = [];
  const holes: Position[][] = [];

  rings.forEach((ring) => {
    if (ring.length < 4) return;
    if (area(ring) <= 0) outers.push([[...ring].reverse()]);
    else holes.push([...ring].reverse());
  });
  holes.forEach((hole) => {
    const first = hole[0];
    const outer = first && outers.find(([shell]) => shell && inside(first, shell));

    // A hole in no outer ring: a ring of its own, wound the other way by its writer
    if (outer) outer.push(hole);
    else outers.push([[...hole].reverse()]);
  });

  return outers;
};

/** An altitude, none for a no-data one: ESRI's (under -10³⁸) or the IGN's -1000 m of a BD TOPO object without Z */
const altitude = (z: number): number[] => (z > -999 ? [z] : []);

/** The geometry of a `.shp` record at `at` (its content, past the record header); null for a null shape */
const readShape = (view: DataView, at: number): Geometry | null => {
  const type = view.getInt32(at, true);
  const point = (p: number): Position => [view.getFloat64(p, true), view.getFloat64(p + 8, true)];
  const withZ = type >= 11 && type <= 18;

  switch (type) {
    case 1:
    case 11:
    case 21: {
      const p = point(at + 4);

      return { type: 'Point', coordinates: withZ ? [...p, ...altitude(view.getFloat64(at + 20, true))] : p };
    }
    case 8:
    case 18:
    case 28: {
      const n = view.getInt32(at + 36, true);
      const zAt = at + 40 + 16 * n + 16;
      const points = Array.from({ length: n }, (_, i): Position => {
        const p = point(at + 40 + 16 * i);

        return withZ ? [...p, ...altitude(view.getFloat64(zAt + 8 * i, true))] : p;
      });

      return { type: 'MultiPoint', coordinates: points };
    }
    case 3:
    case 13:
    case 23:
    case 5:
    case 15:
    case 25: {
      const parts = view.getInt32(at + 36, true);
      const n = view.getInt32(at + 40, true);
      const pointsAt = at + 44 + 4 * parts;
      const zAt = pointsAt + 16 * n + 16;
      const starts = Array.from({ length: parts }, (_, i) => view.getInt32(at + 44 + 4 * i, true));
      const lines = starts.map((start, i) =>
        Array.from({ length: (starts[i + 1] ?? n) - start }, (_, j): Position => {
          const k = start + j;
          const p = point(pointsAt + 16 * k);

          return withZ ? [...p, ...altitude(view.getFloat64(zAt + 8 * k, true))] : p;
        }),
      );

      if (type % 10 === 3) {
        return lines.length === 1 && lines[0]
          ? { type: 'LineString', coordinates: lines[0] }
          : { type: 'MultiLineString', coordinates: lines };
      }

      const shapes = polygons(lines);

      return shapes.length === 1 && shapes[0]
        ? { type: 'Polygon', coordinates: shapes[0] }
        : { type: 'MultiPolygon', coordinates: shapes };
    }
    default:
      return null;
  }
};

/**
 * A Shapefile's features in longitudes and latitudes: its geometries (points, lines, polygons, with their altitudes
 * when it has Z), each with the attributes of its record, reprojected from its `.prj` (Lambert-93, the UTM zones,
 * other Lambert Conformal Conic and Transverse Mercator projections; `options.crs` for another). Throws for a file
 * that is not a Shapefile, or a `.prj` it cannot place
 */
export const parseShapefile = <P = Properties>(
  parts: ShapefileParts,
  options: ShapefileOptions = {},
): FeatureCollection<P> => {
  const view = new DataView(parts.shp);

  if (parts.shp.byteLength < 100 || view.getInt32(0, false) !== 9994) throw new Error('isard: not a Shapefile');

  const records = parts.dbf ? readDbf(parts.dbf, parts.cpg) : [];
  const features: Feature<P>[] = [];

  for (let at = 100, i = 0; at + 8 <= parts.shp.byteLength; i += 1) {
    const length = view.getInt32(at + 4, false) * 2;

    features.push({ type: 'Feature', geometry: readShape(view, at + 8), properties: (records[i] ?? {}) as P });
    at += 8 + length;
  }

  // Its .prj's axes honoured: the IGN's ADMIN EXPRESS in EPSG:4326 writes its shapes latitude first, as they say
  const crs = options.crs ?? (parts.prj === undefined ? undefined : crsOfWkt(parts.prj, { axisOrder: true }));

  if (crs === undefined && parts.prj !== undefined) {
    throw new Error("isard: a Shapefile's .prj names a CRS isard does not make: registerCrs it, then { crs }");
  }

  return reproject(features, crs);
};

/** The parts of a Shapefile of `name` (its base name, any folder) among files by name */
const partsOf = async (
  files: Map<string, () => Promise<Uint8Array>>,
  name: string | undefined,
): Promise<ShapefileParts> => {
  const shps = [...files.keys()].filter((f) => /\.shp$/i.test(f));
  const shp = name === undefined ? shps[0] : shps.find((f) => f.replace(/^.*\//, '').replace(/\.shp$/i, '') === name);

  if (!shp) throw new Error(`isard: no Shapefile${name === undefined ? '' : ` ${name}`} in the archive`);

  const base = shp.slice(0, -4);
  const part = (extension: string) =>
    [...files.entries()].find(([f]) => f.toLowerCase() === `${base}.${extension}`.toLowerCase())?.[1];
  const buffer = (bytes: Uint8Array) => bytes.slice().buffer;
  const text = async (extension: string) => {
    const bytes = await part(extension)?.();

    return bytes && new TextDecoder().decode(bytes);
  };
  const [shpBytes, dbf, prj, cpg] = await Promise.all([
    files.get(shp)?.() ?? Promise.reject(new Error('isard: no .shp')),
    part('dbf')?.(),
    text('prj'),
    text('cpg').then(async (c) => c ?? text('cst')),
  ]);

  return {
    shp: buffer(shpBytes),
    ...(dbf ? { dbf: buffer(dbf) } : {}),
    ...(prj === undefined ? {} : { prj }),
    ...(cpg === undefined ? {} : { cpg }),
  };
};

/**
 * Loads a Shapefile: a zip archive of its parts (a URL, its bytes, a `File` dropped), or the URL of its `.shp`, the
 * `.dbf`, `.prj` and `.cpg` beside it fetched too (those missing left out). `name`: the Shapefile of that base name in
 * an archive holding several (default the first). See `parseShapefile`
 */
export const loadShapefile = async <P = Properties>(
  source: string | ArrayBuffer | Blob,
  options: ShapefileOptions & { name?: string } = {},
): Promise<FeatureCollection<P>> => {
  const { name, ...parse } = options;

  if (typeof source === 'string' && /\.shp(?:[?#].*)?$/i.test(source)) {
    const sibling = async (extension: string) => {
      const response = await request(source.replace(/\.shp(?=[?#]|$)/i, `.${extension}`)).catch(() => undefined);

      return response?.ok ? new Uint8Array(await response.arrayBuffer()) : undefined;
    };
    const downloads = Promise.all(['shp', 'dbf', 'prj', 'cpg'].map(sibling));

    // Its .prj read by the geodesy modules: compiled while its parts download, once their requests are sent
    void prepareGeodesy();

    const parts = await downloads;
    const files = new Map(
      ['a.shp', 'a.dbf', 'a.prj', 'a.cpg'].flatMap((f, i) => {
        const bytes = parts[i];

        return bytes ? [[f, () => Promise.resolve(bytes)] as const] : [];
      }),
    );

    return parseShapefile(await partsOf(files, undefined), parse);
  }

  const bytes = async (): Promise<ArrayBuffer> => {
    if (typeof source === 'string') return (await request(source)).arrayBuffer();

    return source instanceof Blob ? source.arrayBuffer() : source;
  };
  const download = bytes();

  // Its .prj read by the geodesy modules: compiled while it downloads, once its request is sent
  void prepareGeodesy();

  const archive = await download;
  const files = new Map(unzip(archive).map((entry) => [entry.name, entry.bytes] as const));

  return parseShapefile(await partsOf(files, name), parse);
};

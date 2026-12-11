/**
 * The feature file formats characterized before their readers move to Rust: for each case of
 * `tests/fixtures/feature-formats.json` (a KML, GPX, CSV, TopoJSON, Shapefile or WKB input), the GeoJSON today's
 * TypeScript readers (`data/kml.ts`, `gpx.ts`, `csv.ts`, `topojson.ts`, `shapefile.ts`, `wkb.ts`) return. The Rust
 * readers must give the same, an intended difference written in the fixture's `stated`.
 *
 *   ISARD_RECORD_FEATURE_FORMATS=1 bun test test/data/feature-formats.test.ts    records the fixture again
 */
import { describe, expect, test } from 'bun:test';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { parseCsv } from '../../src/data/csv.ts';
import { parseGpx } from '../../src/data/gpx.ts';
import { parseKml } from '../../src/data/kml.ts';
import { parseShapefile } from '../../src/data/shapefile.ts';
import { parseTopoJson, type Topology } from '../../src/data/topojson.ts';
import { parseGeoPackageGeometry, parseWkb } from '../../src/data/wkb.ts';
import { unzip } from '../../src/data/zip.ts';
import { crsOfWkt } from '../../src/geodesy/wkt.ts';

const ROOT = join(import.meta.dir, '../../../..');
const PATH = join(ROOT, 'tests/fixtures/feature-formats.json');
const TOLERANCE = 1e-9;
/** A Shapefile's expected output over this many bytes of JSON is cut to its first `LIMIT` features */
const LIMIT_BYTES = 200_000;
const LIMIT = 20;

interface FileCase {
  name: string;
  format: 'kml' | 'gpx' | 'csv' | 'topojson' | 'shapefile';
  files: string[];
  options: Record<string, unknown>;
  prj?: string;
  crs?: string;
  limit?: number;
  expected: unknown;
}

interface WkbCase {
  name: string;
  format: 'wkb';
  hex: string[];
  expected: unknown[];
}

type Case = FileCase | WkbCase;

const text = (path: string) => readFileSync(join(ROOT, path), 'utf8');

/** The parts of a Shapefile zip, by extension */
const shapefileParts = async (path: string) => {
  const archive = readFileSync(join(ROOT, path));
  const entries = unzip(archive.buffer.slice(archive.byteOffset, archive.byteOffset + archive.byteLength));
  const named = new Map(entries.map((entry) => [entry.name.replace(/.*\./, '').toLowerCase(), entry]));
  const bytes = async (extension: string) => (await named.get(extension)?.bytes())?.slice().buffer;
  const [shp, dbf, prj, cpg] = await Promise.all(['shp', 'dbf', 'prj', 'cpg'].map(bytes));
  const decode = (buffer: ArrayBuffer | undefined) => (buffer ? new TextDecoder().decode(buffer) : undefined);

  if (!shp) throw new Error(`no .shp in ${path}`);

  return { shp, dbf, prj: decode(prj), cpg: decode(cpg) };
};

/** Each case's reading: what today's reader returns for its files and options */
const read = async (c: Omit<FileCase, 'expected'>): Promise<{ expected: unknown; prj?: string; crs?: string }> => {
  const [file = ''] = c.files;

  if (c.format === 'kml') return { expected: parseKml(text(file)) };
  if (c.format === 'gpx') return { expected: parseGpx(text(file)) };
  if (c.format === 'csv') return { expected: parseCsv(text(file), c.options) };

  if (c.format === 'topojson') {
    const name = typeof c.options.object === 'string' ? c.options.object : undefined;

    return { expected: parseTopoJson(JSON.parse(text(file)) as Topology, name) };
  }

  const { shp, dbf, prj, cpg } = await shapefileParts(file);
  const crs = prj === undefined ? undefined : crsOfWkt(prj, { axisOrder: true });
  const collection = parseShapefile(
    { shp, ...(dbf && { dbf }), ...(prj && { prj }), ...(cpg && { cpg }) },
    { crs: 'EPSG:4326' },
  );
  const cut = JSON.stringify(collection).length > LIMIT_BYTES;

  return {
    expected: cut ? { ...collection, features: collection.features.slice(0, LIMIT) } : collection,
    ...(prj !== undefined && { prj }),
    ...(typeof crs === 'string' && { crs }),
    ...(cut && { limit: LIMIT }),
  } as { expected: unknown; prj?: string; crs?: string };
};

const fileCases: Omit<FileCase, 'expected'>[] = [
  { name: 'kml placemarks', format: 'kml', files: ['tests/fixtures/features/placemarks.kml'], options: {} },
  { name: 'gpx walk', format: 'gpx', files: ['tests/fixtures/features/walk.gpx'], options: {} },
  { name: 'csv stations', format: 'csv', files: ['tests/fixtures/features/stations.csv'], options: {} },
  { name: 'csv communes', format: 'csv', files: ['tests/fixtures/features/communes.csv'], options: {} },
  { name: 'csv wkt', format: 'csv', files: ['tests/fixtures/features/shapes.csv'], options: { wkt: 'WKT' } },
  { name: 'topojson first object', format: 'topojson', files: ['tests/fixtures/features/topology.json'], options: {} },
  {
    name: 'topojson plain',
    format: 'topojson',
    files: ['tests/fixtures/features/topology.json'],
    options: { object: 'plain' },
  },
  {
    name: 'shapefile admin express',
    format: 'shapefile',
    files: ['packages/typescript/test/data/fixtures/shapefile/admin-express-commune.zip'],
    options: {},
  },
  {
    name: 'shapefile bdtopo',
    format: 'shapefile',
    files: ['packages/typescript/test/data/fixtures/shapefile/bdtopo-batiment.zip'],
    options: {},
  },
];

const hex = (bytes: Uint8Array) => Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');
const fromHex = (value: string) => Uint8Array.from(value.match(/../g) ?? [], (pair) => Number.parseInt(pair, 16));

/** A little DataView writer: numbers in the byte order asked, then the bytes */
const writer = (little: boolean) => {
  const parts: number[][] = [];
  const push = (size: number, set: (view: DataView) => void) => {
    const view = new DataView(new ArrayBuffer(size));

    set(view);
    parts.push(Array.from(new Uint8Array(view.buffer)));
  };

  return {
    byte: (value: number) => push(1, (v) => v.setUint8(0, value)),
    u32: (value: number) => push(4, (v) => v.setUint32(0, value, little)),
    f64: (...values: number[]) => {
      values.forEach((value) => {
        push(8, (v) => v.setFloat64(0, value, little));
      });
    },
    bytes: () => Uint8Array.from(parts.flat()),
  };
};

/** A WKB geometry of one type code with its header byte order and its body written by `body` */
const wkb = (little: boolean, type: number, body: (w: ReturnType<typeof writer>) => void, srid?: number) => {
  const w = writer(little);

  w.byte(little ? 1 : 0);
  w.u32(type);
  if (srid !== undefined) w.u32(srid);
  body(w);

  return w.bytes();
};

const ring = (w: ReturnType<typeof writer>, ...coords: number[][]) => {
  w.u32(coords.length);
  coords.forEach((c) => {
    w.f64(...c);
  });
};

/** A GeoPackage blob: `GP`, version, flags, srs id, an envelope of `envelope` doubles, then the WKB */
const geoPackage = (flags: number, envelope: number[], body: Uint8Array) => {
  const w = writer(true);

  w.byte(0x47);
  w.byte(0x50);
  w.byte(0);
  w.byte(flags);
  w.u32(4326);
  w.f64(...envelope);

  return Uint8Array.from([...w.bytes(), ...body]);
};

const LINE_XY = wkb(true, 2, (w) => ring(w, [0, 0], [1, 2], [3, 4]));

/** The WKB inputs: ISO and EWKB, both byte orders, Z and M, GeoPackage blobs */
const wkbBlobs: { label: string; bytes: Uint8Array; geoPackage?: boolean }[] = [
  { label: 'point, little endian', bytes: wkb(true, 1, (w) => w.f64(2.35, 48.85)) },
  { label: 'point, big endian', bytes: wkb(false, 1, (w) => w.f64(2.35, 48.85)) },
  { label: 'ISO point Z', bytes: wkb(true, 1001, (w) => w.f64(2.35, 48.85, 35)) },
  { label: 'ISO point M', bytes: wkb(true, 2001, (w) => w.f64(2.35, 48.85, 7)) },
  { label: 'ISO point ZM', bytes: wkb(true, 3001, (w) => w.f64(2.35, 48.85, 35, 7)) },
  { label: 'EWKB point Z with an SRID', bytes: wkb(true, 0xa0000001, (w) => w.f64(652000, 6862000, 35), 2154) },
  { label: 'EWKB big endian linestring', bytes: wkb(false, 2, (w) => ring(w, [0, 0], [1, 2], [3, 4])) },
  {
    label: 'polygon with a hole',
    bytes: wkb(true, 3, (w) => {
      w.u32(2);
      ring(w, [0, 0], [10, 0], [10, 10], [0, 0]);
      ring(w, [2, 2], [4, 2], [4, 4], [2, 2]);
    }),
  },
  {
    label: 'multipoint',
    bytes: wkb(true, 4, (w) => {
      w.u32(2);
      [
        [1, 2],
        [3, 4],
      ].forEach((p) => {
        w.byte(1);
        w.u32(1);
        w.f64(...p);
      });
    }),
  },
  { label: 'GeoPackage blob with an XY envelope', bytes: geoPackage(0x03, [0, 3, 0, 4], LINE_XY), geoPackage: true },
  { label: 'GeoPackage blob, no envelope', bytes: geoPackage(0x01, [], LINE_XY), geoPackage: true },
  { label: 'GeoPackage empty blob', bytes: geoPackage(0x11, [], LINE_XY), geoPackage: true },
  { label: 'not a GeoPackage blob', bytes: Uint8Array.from([1, 2, 3, 4]), geoPackage: true },
];

const readWkb = (blob: Uint8Array, isGeoPackage?: boolean) =>
  isGeoPackage ? parseGeoPackageGeometry(blob) : parseWkb(blob);

/** Deep equality with the numbers within the tolerance */
const same = (actual: unknown, expected: unknown, path = '$'): string[] => {
  if (typeof expected === 'number' && typeof actual === 'number') {
    return Math.abs(actual - expected) <= TOLERANCE ? [] : [`${path}: ${actual} != ${expected}`];
  }

  if (Array.isArray(expected) && Array.isArray(actual)) {
    return expected.length === actual.length
      ? expected.flatMap((value, i) => same(actual[i], value, `${path}[${i}]`))
      : [`${path}: length ${actual.length} != ${expected.length}`];
  }

  if (expected && actual && typeof expected === 'object' && typeof actual === 'object') {
    const keys = new Set([...Object.keys(expected), ...Object.keys(actual)]);

    return [...keys].flatMap((key) =>
      same((actual as Record<string, unknown>)[key], (expected as Record<string, unknown>)[key], `${path}.${key}`),
    );
  }

  return actual === expected ? [] : [`${path}: ${JSON.stringify(actual)} != ${JSON.stringify(expected)}`];
};

/** The Shapefile's features cut as the fixture cut them, when it says so */
const cutTo = (value: unknown, limit?: number) => {
  const collection = value as { features: unknown[] };

  return limit === undefined ? value : { ...collection, features: collection.features.slice(0, limit) };
};

if (process.env.ISARD_RECORD_FEATURE_FORMATS) {
  test('records tests/fixtures/feature-formats.json', async () => {
    const recorded: Case[] = await Promise.all(
      fileCases.map(async (c) => {
        const { expected, ...extra } = await read(c);

        return { ...c, ...extra, expected } as FileCase;
      }),
    );
    const blobs: WkbCase = {
      name: 'wkb geopackage',
      format: 'wkb',
      hex: wkbBlobs.map((b) => hex(b.bytes)),
      expected: wkbBlobs.map((b) => readWkb(b.bytes, b.geoPackage)),
    };
    const fixture = {
      about:
        'What the TypeScript feature readers (KML, GPX, CSV, TopoJSON, Shapefile, WKB) return for the inputs of tests/fixtures/features/, recorded from them; re-record with ISARD_RECORD_FEATURE_FORMATS=1 bun test test/data/feature-formats.test.ts (in packages/typescript).',
      tolerance: TOLERANCE,
      stated: [],
      cases: [...recorded, blobs],
    };

    writeFileSync(PATH, `${JSON.stringify(fixture)}\n`);
  });
} else {
  const fixture = JSON.parse(readFileSync(PATH, 'utf8')) as { tolerance: number; cases: Case[] };

  describe('feature formats', () => {
    fixture.cases.forEach((c) => {
      test(c.name, async () => {
        if (c.format === 'wkb') {
          const blobs = c.hex.map(fromHex);

          // The GeoPackage blobs are the ones that start with `GP` (the last four of the fixture)
          const actual = blobs.map((blob, i) => readWkb(blob, wkbBlobs[i]?.geoPackage));

          expect(same(actual, c.expected)).toEqual([]);

          return;
        }

        const { expected } = await read(c);

        expect(same(cutTo(expected, c.limit), c.expected)).toEqual([]);
      });
    });
  });
}

/**
 * The feature file formats against the readers they had in TypeScript: for each case of
 * `tests/fixtures/feature-formats.json` (a KML, GPX, CSV, TopoJSON or Shapefile input), the GeoJSON the TypeScript
 * readers returned before they moved to Rust (`isard_data::features::formats`, read here as a layer reads them:
 * `data/files.ts`, a zip inflated by the platform), compared in each kind with that GeoJSON read by the same module.
 * The WKB blobs are read by `data/wkb.ts`, which stays until the GeoPackage moves too. The Rust side of the contract:
 * `crates/technique/data/tests/feature_formats.rs`.
 */
import { describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { type AttributeColumn, attributeAt, type GeometryKind } from '../../src/data/columns.ts';
import { compiledFeaturesModule, type FeatureFileRead, readFeatureFile } from '../../src/data/files.ts';
import { parseGeoPackageGeometry, parseWkb } from '../../src/data/wkb.ts';

const ROOT = join(import.meta.dir, '../../../..');
const PATH = join(ROOT, 'tests/fixtures/feature-formats.json');
const TOLERANCE = 1e-9;
const KINDS: GeometryKind[] = ['points', 'lines', 'polygons'];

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

const optionOf = (c: FileCase, name: string) => (typeof c.options[name] === 'string' ? c.options[name] : undefined);

/** A case's file read as a layer reads it, in a kind */
const readCase = (c: FileCase, kind: GeometryKind): Promise<FeatureFileRead> =>
  readFeatureFile(
    {
      format: c.format,
      bytes: new Uint8Array(readFileSync(join(ROOT, c.files[0] ?? ''))),
      wkt: optionOf(c, 'wkt'),
      name: optionOf(c, 'object'),
    },
    kind,
    compiledFeaturesModule(),
  );

/** The GeoJSON recorded, read by the same module in a kind */
const readGeoJson = (expected: unknown, kind: GeometryKind): Promise<FeatureFileRead> =>
  readFeatureFile(
    { format: 'geojson', bytes: new TextEncoder().encode(JSON.stringify(expected)) },
    kind,
    compiledFeaturesModule(),
  );

/** Each feature of a reading: its coordinates nested as its offsets nest them, its properties */
const featuresOf = (read: FeatureFileRead) => {
  const { positions, offsets, attributes } = read;
  const nested = (level: number, i: number): unknown => {
    const from = offsets[level]?.[i] ?? 0;
    const to = offsets[level]?.[i + 1] ?? from;

    return Array.from({ length: to - from }, (_, k) =>
      level === offsets.length - 1
        ? [positions[2 * (from + k)], positions[2 * (from + k) + 1]]
        : nested(level + 1, from + k),
    );
  };
  const count = (offsets[0]?.length ?? 1) - 1;
  const properties = (i: number) =>
    Object.fromEntries(attributes.map(([name, column]: [string, AttributeColumn]) => [name, attributeAt(column, i)]));

  return Array.from({ length: count }, (_, i) => ({ coordinates: nested(0, i), properties: properties(i) }));
};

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

      for (const kind of KINDS) {
        const [actual, reference] = await Promise.all([readCase(c, kind), readGeoJson(c.expected, kind)]);
        const count = c.limit ?? featuresOf(reference).length;

        expect(featuresOf(actual).length).toBeGreaterThanOrEqual(count);
        expect(same(featuresOf(actual).slice(0, count), featuresOf(reference).slice(0, count))).toEqual([]);
        expect(actual.prj).toBe(c.prj);
      }
    });
  });
});

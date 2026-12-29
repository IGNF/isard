/**
 * The feature file formats read as GeoJSON: for each case of `tests/fixtures/feature-formats.json` (a KML, GPX, CSV,
 * TopoJSON or Shapefile input and the GeoJSON it says, recorded from another implementation of the readers), the file
 * read as a layer reads it (`data/files.ts`, a zip inflated by the platform; `isard_data::features::formats`), compared
 * in each kind with that GeoJSON read by the same module.
 * The Rust side of the contract, with its WKB blobs: `crates/technique/data/tests/feature_formats.rs`.
 */
import { describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { type AttributeColumn, attributeAt, type GeometryKind } from '../../src/data/columns.ts';
import { compiledFeaturesModule, type FeatureFileRead, readFeatureFile } from '../../src/data/files.ts';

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

const fixture = JSON.parse(readFileSync(PATH, 'utf8')) as {
  tolerance: number;
  cases: (FileCase | { format: 'wkb' })[];
};

describe('feature formats', () => {
  fixture.cases.forEach((c) => {
    if (c.format === 'wkb') return;
    test(c.name, async () => {
      for (const kind of KINDS) {
        const [actual, reference] = await Promise.all([readCase(c, kind), readGeoJson(c.expected, kind)]);
        const count = c.limit ?? featuresOf(reference).length;

        // A case cut at `limit` compares the first features of a longer file
        if (c.limit === undefined) expect(featuresOf(actual).length).toBe(count);
        else expect(featuresOf(actual).length).toBeGreaterThanOrEqual(count);
        expect(same(featuresOf(actual).slice(0, count), featuresOf(reference).slice(0, count))).toEqual([]);
        expect(actual.prj).toBe(c.prj);
      }
    });
  });
});

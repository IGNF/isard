/**
 * The relief's loaders against `tests/fixtures/relief-loaders.json`, recorded from them by
 * `scripts/test/relief-loaders-fixture.ts` before their port into isard-layers: the same values again
 */
import { describe, expect, test } from 'bun:test';
import { join } from 'node:path';
import {
  composedSources,
  fromBase64,
  type GridSpec,
  runs,
  type SourceSpec,
  summarize,
  type TileSummary,
} from '../../../../scripts/test/relief-loaders-fixture.ts';
import { composedTerrainLoader, coverage } from '../../src/relief/composed.ts';
import { dtedHeight, parseDted } from '../../src/relief/dted.ts';
import { dtedMaxZoom, dtedTile, isDted } from '../../src/relief/dted-relief.ts';
import { decodeHeights, type PngEncoding } from '../../src/relief/terrain.ts';

type Mask = NonNullable<Parameters<typeof coverage>[0]['mask']>;
type Bounds = [number, number, number, number];
type Value = number | null;

interface Fixture {
  tolerance: number;
  encodings: { encoding: PngEncoding; floor: number | null; rgba: number[]; heights: number[] }[];
  dted: {
    cells: {
      name: string;
      bytes: string;
      read: {
        west: number;
        south: number;
        lonInterval: number;
        latInterval: number;
        columns: number;
        rows: number;
        heights: Value[];
      };
    }[];
    errors: { name: string; bytes: string; error: string }[];
    heights: { cell: string; lon: number; lat: number; height: Value }[];
    tiles: { cell: string; z: number; x: number; y: number; tile: TileSummary | null }[];
    urls: { url: string; isDted: boolean; maxZoom: number }[];
  };
  grids: Record<string, GridSpec>;
  coverage: { bounds?: Bounds; mask?: Mask; z: number; x: number; y: number; cover: boolean | [number, number][] }[];
  composed: {
    name: string;
    below: number;
    sources: SourceSpec[];
    z: number;
    x: number;
    y: number;
    loaded: string[];
    tile: TileSummary | null;
  }[];
}

const path = join(import.meta.dir, '../../../../tests/fixtures/relief-loaders.json');
const fixture = (await Bun.file(path).json()) as Fixture;
const { tolerance } = fixture;
const signal = new AbortController().signal;

/** A value as the fixture writes it: null for NaN */
const asValue = (h: number): Value => (Number.isNaN(h) ? null : h);

const close = (actual: Value, expected: Value, what: string) => {
  if (expected === null || actual === null) {
    expect(actual, what).toBe(expected);
  } else {
    expect(Math.abs(actual - expected), `${what}: ${actual} instead of ${expected}`).toBeLessThanOrEqual(tolerance);
  }
};

const sameTile = (actual: Float32Array | null, expected: TileSummary | null, what: string) => {
  const got = summarize(actual);

  if (expected === null || got === null) {
    expect(got === null, `${what}: ${got === null ? 'no tile' : 'a tile'} instead of the other`).toBe(
      expected === null,
    );

    return;
  }

  expect(got.nan, `${what}: NaN count`).toBe(expected.nan);
  expected.samples.forEach((line, r) => {
    line.forEach((value, c) => {
      close(got.samples[r]?.[c] ?? null, value, `${what}: sample ${r},${c}`);
    });
  });
  // Each of the 65 536 pixels may be a tolerance off
  expect(Math.abs(got.sum - expected.sum), `${what}: sum ${got.sum} instead of ${expected.sum}`).toBeLessThanOrEqual(
    tolerance * 65_536,
  );
};

const cellOf = (name: string) => {
  const found = fixture.dted.cells.find((cell) => cell.name === name);

  if (!found) throw new Error(`no cell ${name} in the fixture`);

  return parseDted(fromBase64(found.bytes));
};

describe('relief loaders against their recorded values', () => {
  test('encodings', () => {
    fixture.encodings.forEach(({ encoding, floor, rgba, heights }) => {
      const out = decodeHeights(Uint8Array.from(rgba), encoding, floor ?? undefined);

      expect(out.length, `${encoding} floor ${floor}`).toBe(heights.length);
      heights.forEach((h, i) => {
        close(out[i] as number, h, `${encoding} floor ${floor} pixel ${i}`);
      });
    });
  });

  test('DTED cells read', () => {
    fixture.dted.cells.forEach(({ name, bytes, read }) => {
      const got = parseDted(fromBase64(bytes));

      (['west', 'south', 'lonInterval', 'latInterval', 'columns', 'rows'] as const).forEach((key) => {
        close(got[key], read[key], `cell ${name}: ${key}`);
      });
      expect(got.heights.length, `cell ${name}: posts`).toBe(read.heights.length);
      read.heights.forEach((h, i) => {
        close(asValue(got.heights[i] as number), h, `cell ${name}: post ${i}`);
      });
    });
  });

  test('DTED errors', () => {
    fixture.dted.errors.forEach(({ name, bytes, error }) => {
      expect(() => parseDted(fromBase64(bytes)), name).toThrow(error);
    });
  });

  test('DTED heights between the posts', () => {
    fixture.dted.heights.forEach(({ cell, lon, lat, height }) => {
      close(asValue(dtedHeight(cellOf(cell), lon, lat)), height, `cell ${cell} at ${lon}, ${lat}`);
    });
  });

  test('DTED tiles', () => {
    fixture.dted.tiles.forEach(({ cell, z, x, y, tile }) => {
      sameTile(dtedTile(cellOf(cell), z, x, y), tile, `cell ${cell} tile ${z}/${x}/${y}`);
    });
  });

  test('DTED URLs', () => {
    fixture.dted.urls.forEach(({ url, isDted: dted, maxZoom }) => {
      expect(isDted(url), `isDted ${url}`).toBe(dted);
      expect(dtedMaxZoom(url), `maxZoom ${url}`).toBe(maxZoom);
    });
  });

  test('coverage', () => {
    fixture.coverage.forEach(({ bounds, mask, z, x, y, cover }, i) => {
      expect(runs(coverage({ bounds, mask }, z, x, y)), `coverage ${i} at ${z}/${x}/${y}`).toEqual(cover);
    });
  });

  test('composed relief', async () => {
    let previous: { key: string; load: ReturnType<typeof composedTerrainLoader>; loaded: string[] } | undefined;

    for (const { name, below, sources, z, x, y, loaded, tile } of fixture.composed) {
      // Consecutive cases with the same sources share one loader
      const key = JSON.stringify([below, sources]);
      const reused = previous?.key === key ? previous : undefined;
      const calls: string[] = reused?.loaded ?? [];
      const load = reused?.load ?? composedTerrainLoader(composedSources(sources, fixture.grids, calls), below);

      previous = { key, load, loaded: calls };
      calls.length = 0;

      const out = await load(z, x, y, signal);

      expect([...calls], `${name}: the loaders' calls`).toEqual(loaded);
      sameTile(out, tile, name);
    }
  });
});

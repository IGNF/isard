/**
 * The SDK's MGRS, `.prj` reading and coordinate grids against the shared fixtures, which the Rust tests read too
 * (`crates/domain/geodesy/tests/mgrs.rs`, `wkt.rs`; `crates/domain/layers/tests/coordinate_grids.rs`): UTM as PROJ
 * gives it, a WKT's projection placing a point where PROJ does, and the grids as recorded before their port.
 */
import { describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { addCrsGrid } from '../../src/cartography/crs-grid.ts';
import { addMgrsGrid } from '../../src/cartography/mgrs-grid.ts';
import type { Feature } from '../../src/data/features.ts';
import { getCrs } from '../../src/geodesy/crs.ts';
import { fromMgrs, toMgrs, toUtm, utmZone } from '../../src/geodesy/mgrs.ts';
import { crsOfWkt } from '../../src/geodesy/prj.ts';

const read = <T>(name: string): T =>
  JSON.parse(readFileSync(join(import.meta.dir, '../../../../tests/fixtures', name), 'utf8')) as T;

interface MgrsFixture {
  positions: {
    place: string;
    lon: number;
    lat: number;
    zone: number;
    hemisphere: 'N' | 'S';
    easting: number;
    northing: number;
    mgrs: string[];
  }[];
  texts: { text: string; lon: number; lat: number; precision: number }[];
  invalid: string[];
  outOfRange: [number, number][];
}

describe('MGRS against tests/fixtures/mgrs.json', () => {
  const fixture = read<MgrsFixture>('mgrs.json');

  test("each position's zone, and its easting and northing within a millimetre of PROJ's", () => {
    fixture.positions.forEach((p) => {
      const utm = toUtm([p.lon, p.lat]);

      expect([p.place, utmZone([p.lon, p.lat]), utm.hemisphere]).toEqual([p.place, p.zone, p.hemisphere]);
      expect(Math.abs(utm.easting - p.easting)).toBeLessThan(1e-3);
      expect(Math.abs(utm.northing - p.northing)).toBeLessThan(1e-3);
    });
  });

  test('each position written with 0 to 5 digits', () => {
    fixture.positions.forEach((p) => {
      expect(p.mgrs.map((_, digits) => toMgrs([p.lon, p.lat], digits))).toEqual(p.mgrs);
    });
    fixture.outOfRange.forEach((lonLat) => {
      expect(() => toMgrs(lonLat)).toThrow();
    });
  });

  test('each text read back to the middle of its square; the others refused', () => {
    fixture.texts.forEach(({ text, lon, lat, precision }) => {
      const position = fromMgrs(text);

      expect(position.precision).toBe(precision);
      expect(Math.abs(position.lonLat[0] - lon)).toBeLessThan(1e-9);
      expect(Math.abs(position.lonLat[1] - lat)).toBeLessThan(1e-9);
    });
    fixture.invalid.forEach((text) => {
      expect(() => fromMgrs(text)).toThrow();
    });
  });
});

interface WktFixture {
  cases: { what: string; wkt: string; read: string | null; lon: number; lat: number; x?: number; y?: number }[];
}

describe('.prj reading against tests/fixtures/wkt.json', () => {
  test('each WKT read as recorded; a projection made from it places its point within a millimetre of PROJ', () => {
    for (const c of read<WktFixture>('wkt.json').cases) {
      const crs = crsOfWkt(c.wkt);

      if (c.read === null || typeof crs === 'string' || crs === undefined) {
        expect([c.what, crs]).toEqual([c.what, c.read ?? undefined]);
        continue;
      }

      const [x = Number.NaN, y = Number.NaN] = getCrs(crs).forward([c.lon, c.lat]);

      if (c.read === 'latitude-first') {
        expect([x, y]).toEqual([c.lat, c.lon]);
        continue;
      }
      expect(c.read).toBe('projection');
      expect([c.what, Math.hypot(x - (c.x ?? 0), y - (c.y ?? 0)) < 1e-3]).toEqual([c.what, true]);
    }
  });
});

type Bounds = [number, number, number, number];
interface Label {
  at: [number, number];
  text: string;
  name?: boolean;
  anchor?: string;
}
interface GridFixture {
  mgrs: { what: string; bounds: Bounds; perPixel: number; spacing: number; lines: number[][][]; labels: Label[] }[];
  crs: {
    what: string;
    bounds: Bounds;
    perPixel: number;
    options: Record<string, unknown>;
    spacing: number;
    area: number[] | null;
    lines: number[][][];
    labels: Label[];
    footprint: { shade: number[][][][]; edge: number[][][] } | null;
  }[];
}

/** A map over `bounds`, its layers recording their first data */
const host = (bounds: Bounds, perPixel: number) => {
  const drawn: { lines: Feature[][]; labels: Feature[][]; fills: Feature[][] } = { lines: [], labels: [], fills: [] };
  const layer = (kind: 'lines' | 'labels' | 'fills') => (o: { data: Feature[] }) => {
    drawn[kind].push(o.data);

    return { setData: () => undefined, remove: () => undefined };
  };
  const map = {
    getBounds: () => bounds,
    metersPerPixel: () => perPixel,
    addLines: layer('lines'),
    addSymbols: layer('labels'),
    addFills: layer('fills'),
    on: () => () => undefined,
  };

  return { map: map as unknown as Parameters<typeof addCrsGrid>[0], drawn };
};

/** The largest gap (degrees) between two lists of points, Infinity when their shapes differ */
const gap = (a: unknown, b: unknown): number => {
  if (typeof a === 'number' && typeof b === 'number') return Math.abs(a - b);
  if (!Array.isArray(a) || !Array.isArray(b) || a.length !== b.length) return Number.POSITIVE_INFINITY;

  return a.reduce((most: number, value, i) => Math.max(most, gap(value, b[i])), 0);
};

const coordinates = (features: Feature[] | undefined) =>
  (features ?? []).map((f) => (f.geometry && 'coordinates' in f.geometry ? f.geometry.coordinates : []));
const labelsOf = (features: Feature[] | undefined) =>
  (features ?? []).map((f) => ({
    at: f.geometry && 'coordinates' in f.geometry ? f.geometry.coordinates : [],
    ...f.properties,
  }));

describe('coordinate grids against tests/fixtures/coordinate-grids.json', () => {
  const fixture = read<GridFixture>('coordinate-grids.json');
  /** A tenth of a millimetre of longitude or latitude, about */
  const TOLERANCE = 1e-8;

  test('the MGRS grid: its step, its lines, its labels', () => {
    fixture.mgrs.forEach((view) => {
      const { map, drawn } = host(view.bounds, view.perPixel);
      const grid = addMgrsGrid(map);
      const labels = labelsOf(drawn.labels[0]);

      expect([view.what, grid.spacing]).toEqual([view.what, view.spacing]);
      expect([view.what, gap(coordinates(drawn.lines[0]), view.lines) < TOLERANCE]).toEqual([view.what, true]);
      expect(labels.map(({ text, name }) => ({ text, name }))).toEqual(
        view.labels.map(({ text, name }) => ({ text, name })),
      );
      expect([
        view.what,
        gap(
          labels.map((l) => l.at),
          view.labels.map((l) => l.at),
        ) < TOLERANCE,
      ]).toEqual([view.what, true]);
    });
  });

  test("a CRS's grid: its step, its area, its lines, its labels, its footprint", () => {
    fixture.crs.forEach((view) => {
      const { map, drawn } = host(view.bounds, view.perPixel);
      const grid = addCrsGrid(map, view.options);
      const labels = labelsOf(drawn.labels[0]);

      expect([view.what, grid.spacing]).toEqual([view.what, view.spacing]);
      expect([view.what, view.area === null ? grid.area === undefined : gap(grid.area, view.area) < 1e-6]).toEqual([
        view.what,
        true,
      ]);
      expect([view.what, gap(coordinates(drawn.lines.at(-1)), view.lines) < TOLERANCE]).toEqual([view.what, true]);
      expect(labels.map(({ text, anchor }) => ({ text, anchor }))).toEqual(
        view.labels.map(({ text, anchor }) => ({ text, anchor })),
      );
      expect([
        view.what,
        gap(
          labels.map((l) => l.at),
          view.labels.map((l) => l.at),
        ) < TOLERANCE,
      ]).toEqual([view.what, true]);
      if (view.footprint) {
        expect(gap(coordinates(drawn.fills[0]), view.footprint.shade)).toBeLessThan(TOLERANCE);
        expect(gap(coordinates(drawn.lines[0]), view.footprint.edge)).toBeLessThan(TOLERANCE);
      }
    });
  });
});

/**
 * The SDK's MGRS, `.prj` reading and coordinate grids against the shared fixtures, which the Rust tests read too
 * (`crates/domain/geodesy/tests/mgrs.rs`, `wkt.rs`; `crates/domain/layers/tests/coordinate_grids.rs`): UTM as PROJ
 * gives it, a WKT's projection placing a point where PROJ does, and the grids as recorded before their port.
 */
import { describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { addCrsGrid, addMgrsGrid } from '../../src/cartography/coordinate-grids.ts';
import type { Feature } from '../../src/data/features.ts';
import { fromMgrs, fromUtm, getCrs, gridNorth, toMgrs, toUtm, utmZone } from '../../src/generated/geodesy/geodesy.ts';
import { crsOfWkt } from '../../src/geodesy/wkt.ts';

const read = <T>(name: string): T =>
  JSON.parse(readFileSync(join(import.meta.dir, '../../../../tests/fixtures', name), 'utf8')) as T;

interface MgrsFixture {
  tolerances: { metres: number; degrees: number };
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
  noSuchZone: number[];
}

/** Degrees between two longitudes, a turn apart counted as none (PROJ's 179.9998° is isard's -180.0002°) */
const east = (a: number, b: number) => Math.abs(((((a - b + 540) % 360) + 360) % 360) - 180);

describe('MGRS against tests/fixtures/mgrs.json', () => {
  const fixture = read<MgrsFixture>('mgrs.json');
  const { metres, degrees } = fixture.tolerances;

  test("each position's zone, and its easting and northing as PROJ gives them", () => {
    fixture.positions.forEach((p) => {
      const utm = toUtm([p.lon, p.lat]);

      expect([p.place, utmZone([p.lon, p.lat]), utm.hemisphere]).toEqual([p.place, p.zone, p.hemisphere]);
      expect(Math.abs(utm.easting - p.easting)).toBeLessThan(metres);
      expect(Math.abs(utm.northing - p.northing)).toBeLessThan(metres);
    });
  });

  test("each position written with 0 to 5 digits, as proj4js's mgrs writes it", () => {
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
      expect(east(position.lonLat[0], lon)).toBeLessThan(degrees);
      expect(Math.abs(position.lonLat[1] - lat)).toBeLessThan(degrees);
    });
    fixture.invalid.forEach((text) => {
      expect(() => fromMgrs(text)).toThrow();
    });
  });

  test('a zone out of 1 to 60 refused', () => {
    fixture.noSuchZone.forEach((zone) => {
      expect(() => toUtm([2, 48], zone)).toThrow();
      expect(() => fromUtm({ zone, hemisphere: 'N', easting: 500_000, northing: 0 })).toThrow();
    });
  });
});

interface WktFixture {
  tolerance: number;
  cases: {
    what: string;
    wkt: string;
    read: string | null;
    latitudeFirst: boolean;
    lon: number;
    lat: number;
    x?: number;
    y?: number;
  }[];
}

describe('.prj reading against tests/fixtures/wkt.json', () => {
  const fixture = read<WktFixture>('wkt.json');

  test('each WKT read as the fixture says; a projection made from it places its point where PROJ does', () => {
    for (const c of fixture.cases) {
      const crs = crsOfWkt(c.wkt);

      if (c.read === null || typeof crs === 'string' || crs === undefined) {
        expect([c.what, crs]).toEqual([c.what, c.read ?? undefined]);
        continue;
      }

      const [x = Number.NaN, y = Number.NaN] = getCrs(crs).forward([c.lon, c.lat]);

      expect([c.what, c.read]).toEqual([c.what, 'projection']);
      expect([c.what, Math.hypot(x - (c.x ?? 0), y - (c.y ?? 0)) < fixture.tolerance]).toEqual([c.what, true]);
    }
  });

  test('its axes honoured when asked (a WFS, a file given `axisOrder`): latitude first, for a CRS isard places', () => {
    for (const c of fixture.cases) {
      const honoured = crsOfWkt(c.wkt, { axisOrder: true });
      const swaps = typeof honoured === 'object' && honoured.forward([1, 2])[0] === 2;

      expect([c.what, swaps]).toEqual([c.what, c.latitudeFirst && c.read !== null]);
    }
  });

  test.each([
    [4275, 'NTF', 'Clarke 1880 (IGN)', 6378249.2, 293.466021293627],
    [4230, 'ED50', 'International 1924', 6378388, 297],
    [4277, 'OSGB36', 'Airy 1830', 6377563.396, 299.3249646],
  ])('a latitude-first .prj on EPSG:%i (%s) is refused, not placed as WGS 84', (code, name, ellipsoid, a, f) => {
    const wkt =
      `GEOGCS["${name}",DATUM["${name}",SPHEROID["${ellipsoid}",${a},${f}]],PRIMEM["Greenwich",0],` +
      `UNIT["degree",0.0174532925199433],AXIS["Latitude",NORTH],AXIS["Longitude",EAST],AUTHORITY["EPSG","${code}"]]`;
    const crs = crsOfWkt(wkt, { axisOrder: true });

    expect(typeof crs).not.toBe('object');
    if (crs !== undefined) expect(() => getCrs(crs)).toThrow('registerCrs');
  });
});

interface Proj4Fixture {
  tolerance: { metres: number; convergence: number; scale: number };
  cases: {
    what: string;
    definition: string;
    read: boolean;
    code: number | null;
    points: { lon: number; lat: number; x: number; y: number; convergence: number; scale: number }[];
  }[];
}

describe('proj4 definitions against tests/fixtures/proj4.json', () => {
  const fixture = read<Proj4Fixture>('proj4.json');

  test('a definition of a built-in CRS places its points as that CRS does, where PROJ places them', () => {
    for (const c of fixture.cases.filter(({ code }) => code !== null)) {
      const crs = getCrs(`EPSG:${c.code}`);

      for (const p of c.points) {
        const [x = Number.NaN, y = Number.NaN] = crs.forward([p.lon, p.lat]);
        const turn = gridNorth(crs, [p.lon, p.lat]) - p.convergence;

        expect([c.what, Math.hypot(x - p.x, y - p.y) < fixture.tolerance.metres]).toEqual([c.what, true]);
        expect([c.what, Math.abs(turn) < fixture.tolerance.convergence]).toEqual([c.what, true]);
      }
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
  tolerances: { degrees: number; metres: number };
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

/** A map over `bounds`, its layers holding their data now, in the order they were added */
const host = (bounds: Bounds, perPixel: number) => {
  const drawn: { lines: Feature[][]; labels: Feature<Partial<Label>>[][]; fills: Feature[][] } = {
    lines: [],
    labels: [],
    fills: [],
  };
  const layer = (kind: 'lines' | 'labels' | 'fills') => (o: { data: Feature[] }) => {
    const index = drawn[kind].push(o.data) - 1;

    return {
      setData: (data: Feature[]) => {
        drawn[kind][index] = data;
      },
      remove: () => undefined,
    };
  };
  const map = {
    coordinateGridsUrl: new URL('../../src/generated/wasm/isard_coordinate_grids_bg.wasm', import.meta.url),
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
const labelsOf = (features: Feature<Partial<Label>>[] | undefined) =>
  (features ?? []).map((f) => ({
    at: f.geometry && 'coordinates' in f.geometry ? f.geometry.coordinates : [],
    ...f.properties,
  }));

describe('coordinate grids against tests/fixtures/coordinate-grids.json', () => {
  const fixture = read<GridFixture>('coordinate-grids.json');
  const { degrees: TOLERANCE, metres } = fixture.tolerances;

  test('the MGRS grid: its step, its lines, its labels', async () => {
    for (const view of fixture.mgrs) {
      const { map, drawn } = host(view.bounds, view.perPixel);
      const grid = addMgrsGrid(map);

      await grid.ready;

      const labels = labelsOf(drawn.labels[0]);

      expect([view.what, grid.spacing]).toEqual([view.what, view.spacing]);
      // Far out, the zones of the whole Earth, the same for every view, where the TypeScript drew those in view: every
      // zone and band it named still named, once each, but Svalbard's three it should not have. 8 meridians more than
      // zones, where a zone's edges change with the latitude (Norway, Svalbard)
      if (view.spacing === 0) {
        const names = labels.map(({ text }) => text);

        expect([view.what, names.length, drawn.lines[0]?.length]).toEqual([view.what, 60 * 20 - 3, 61 + 8 + 20]);
        expect(names).toEqual(
          expect.arrayContaining(
            view.labels.map(({ text }) => text).filter((text) => !['32X', '34X', '36X'].includes(text)),
          ),
        );
        continue;
      }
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
    }
  });

  test("a CRS's grid: its step, its area, its lines, its labels, its footprint", async () => {
    for (const view of fixture.crs) {
      const { map, drawn } = host(view.bounds, view.perPixel);
      const grid = addCrsGrid(map, view.options);

      await grid.ready;

      const labels = labelsOf(drawn.labels[0]);

      expect([view.what, grid.spacing]).toEqual([view.what, view.spacing]);
      expect([view.what, view.area === null ? grid.area === undefined : gap(grid.area, view.area) < metres]).toEqual([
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
    }
  });
});

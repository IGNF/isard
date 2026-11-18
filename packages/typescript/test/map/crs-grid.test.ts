import { describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { getCrs } from '../../src/data/crs.ts';
import type { Feature } from '../../src/layers/features.ts';
import { addCrsGrid, type CrsGridHost, gridNorth } from '../../src/map/crs-grid.ts';
import { typedCoordinates } from '../../src/ui/search.ts';
import { isRecord } from '../../src/util/guards.ts';

/** A map over Paris, its view `bounds`, its layers recording their data */
const host = (bounds: [number, number, number, number], perPixel: number) => {
  const data: { lines: Feature[][]; labels: Feature[][] } = { lines: [], labels: [] };
  const moves: (() => void)[] = [];
  const layer = (kind: 'lines' | 'labels', first: Feature[]) => {
    data[kind].push(first);

    return {
      setData: (d: Feature[]) => data[kind].push(d),
      remove: () => undefined,
    };
  };
  const map = {
    getBounds: () => bounds,
    metersPerPixel: () => perPixel,
    addLines: (o: { data: Feature[] }) => layer('lines', o.data),
    addSymbols: (o: { data: Feature[] }) => layer('labels', o.data),
    on: (_type: string, listener: () => void) => {
      moves.push(listener);

      return () => undefined;
    },
  } as unknown as CrsGridHost;

  return { map, data, moves };
};

describe('CRS grid', () => {
  test("Lambert-93's lines every round step over the view, each straight in Lambert-93, labelled in kilometres", () => {
    const { map, data } = host([2.3, 48.83, 2.4, 48.89], 10);
    const grid = addCrsGrid(map);
    const l93 = getCrs('EPSG:2154');

    // 10 m a pixel: lines every 1 km (150 px rounded)
    expect(grid.spacing).toBe(1000);
    expect(data.lines[0]?.length).toBeGreaterThan(10);

    const first = data.lines[0]?.[0]?.geometry;
    const xs =
      first?.type === 'LineString' ? first.coordinates.map(([lon, lat]) => l93.forward([lon, lat])[0] ?? 0) : [];

    // A vertical line: one x in Lambert-93, a multiple of the step
    expect(Math.max(...xs) - Math.min(...xs)).toBeLessThan(1e-3);
    expect(Math.round(xs[0] ?? 0) % 1000).toBe(0);
    expect(data.labels[0]?.[0]?.properties).toMatchObject({ text: expect.stringMatching(/^\d[\d\s ]* km$/) });
  });

  test('a step of its own, metres under 1 km; the step grows past 40 lines; made again as the camera stops', () => {
    const fine = host([2.34, 48.85, 2.345, 48.853], 1);

    addCrsGrid(fine.map, { spacing: 100 });
    expect(fine.data.labels[0]?.[0]?.properties).toMatchObject({ text: expect.stringMatching(/ m$/) });

    // France at 10 m a pixel: tenfold steps until 40 lines at most
    const wide = host([-5, 42, 8, 51], 10);
    const grid = addCrsGrid(wide.map, { labels: false });

    expect(grid.spacing).toBeGreaterThanOrEqual(10_000);
    expect(wide.data.lines[0]?.length).toBeLessThanOrEqual(82);
    expect(wide.data.labels).toEqual([]);
    wide.moves.forEach((move) => {
      move();
    });
    expect(wide.data.lines).toHaveLength(2);
  });

  test("grid north: none on Lambert-93's central meridian, its convergence n × (λ - 3°) elsewhere", () => {
    expect(gridNorth('EPSG:2154', [3, 46.5])).toBeCloseTo(0, 6);
    // n = sin of the cone's parallel, some 0.7256
    expect(Math.abs(gridNorth('EPSG:2154', [-4.49, 48.39]))).toBeCloseTo(0.7256 * 7.49, 1);
    expect(Math.sign(gridNorth('EPSG:2154', [7.75, 48.58]))).toBe(-Math.sign(gridNorth('EPSG:2154', [-4.49, 48.39])));
  });

  test("grid north: PROJ's meridians' convergence on the reference points (tests/fixtures/crs.json)", () => {
    const fixture: unknown = JSON.parse(
      readFileSync(join(import.meta.dir, '../../../../tests/fixtures/crs.json'), 'utf8'),
    );
    const points = isRecord(fixture) && Array.isArray(fixture.points) ? fixture.points.filter(isRecord) : [];
    expect(points.length).toBeGreaterThan(70);
    points.forEach((p) => {
      const turn = gridNorth(`EPSG:${p.code}`, [Number(p.lon), Number(p.lat)]) - Number(p.convergence);

      // Within 1e-6°, as the Rust projections and the command line
      expect(Math.abs(turn - 360 * Math.round(turn / 360))).toBeLessThan(1e-6);
    });
  });
});

describe('coordinates typed in the search bar', () => {
  test('degrees, Lambert-93 (decimal commas, semicolons), another CRS; not two numbers: none', () => {
    expect(typedCoordinates('2.3522, 48.8566')).toMatchObject({ lonLat: [2.3522, 48.8566], kind: 'coordinates' });

    const paris = typedCoordinates('652469 6862035');

    expect(paris?.lonLat[0]).toBeCloseTo(2.3522, 3);
    expect(paris?.lonLat[1]).toBeCloseTo(48.8566, 3);
    expect(paris?.label).toContain('Lambert-93');
    expect(typedCoordinates('652469,5; 6862035,5')?.lonLat[0]).toBeCloseTo(2.3522, 3);
    expect(typedCoordinates('500000 5411000', 'EPSG:32631')?.lonLat[0]).toBeCloseTo(3, 3);
    expect(typedCoordinates('10 rue de Rivoli')).toBeUndefined();
    expect(typedCoordinates('652469')).toBeUndefined();
  });
});

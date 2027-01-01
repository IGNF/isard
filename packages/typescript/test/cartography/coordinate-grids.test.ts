import { describe, expect, test } from 'bun:test';
import { typedCoordinates } from 'isard/ui';
import { addCrsGrid, addMgrsGrid, type CrsGridHost } from '../../src/cartography/coordinate-grids.ts';
import type { Feature } from '../../src/data/features.ts';
import { getCrs } from '../../src/generated/geodesy/geodesy.ts';

/** A map over Paris, its view `bounds`, its layers holding their data now (in the order they were added), and how
 * many times each kind of layer had its data set */
const host = (bounds: [number, number, number, number], perPixel: number) => {
  const data: { lines: Feature[][]; labels: Feature[][]; fills: Feature[][] } = { lines: [], labels: [], fills: [] };
  const sets = { lines: 0, labels: 0, fills: 0 };
  const listeners = new Map<string, () => void>();
  const view = { bounds, perPixel };
  const layer = (kind: 'lines' | 'labels' | 'fills', first: Feature[]) => {
    const index = data[kind].push(first) - 1;

    return {
      setData: (d: Feature[]) => {
        data[kind][index] = d;
        sets[kind] += 1;
      },
      remove: () => undefined,
    };
  };
  const map = {
    coordinateGridsUrl: new URL('../../src/generated/wasm/isard_coordinate_grids_bg.wasm', import.meta.url),
    getBounds: () => view.bounds,
    metersPerPixel: () => view.perPixel,
    addLines: (o: { data: Feature[] }) => layer('lines', o.data),
    addSymbols: (o: { data: Feature[] }) => layer('labels', o.data),
    addFills: (o: { data: Feature[] }) => layer('fills', o.data),
    on: (type: string, listener: () => void) => {
      listeners.set(type, listener);

      return () => undefined;
    },
  } as unknown as CrsGridHost;

  return { map, data, sets, listeners, view };
};

describe('a grid removed before its module is ready', () => {
  test('draws nothing', async () => {
    const { map, sets } = host([2.3, 48.83, 2.4, 48.89], 10);
    const grids = [addMgrsGrid(map), addCrsGrid(map)];

    grids.forEach((grid) => {
      grid.remove();
    });
    await Promise.all(grids.map((grid) => grid.ready));

    expect(sets).toEqual({ lines: 0, labels: 0, fills: 0 });
  });
});

describe('CRS grid', () => {
  test("Lambert-93's lines every round step over the view, each straight in Lambert-93, labelled in kilometres", async () => {
    const { map, data } = host([2.3, 48.83, 2.4, 48.89], 10);
    const grid = addCrsGrid(map);

    await grid.ready;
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

  test('a step of its own, metres under 1 km; the step grows past 40 lines; made again as the camera stops', async () => {
    const fine = host([2.34, 48.85, 2.345, 48.853], 1);

    await addCrsGrid(fine.map, { spacing: 100 }).ready;
    expect(fine.data.labels[0]?.[0]?.properties).toMatchObject({ text: expect.stringMatching(/ m$/) });

    // France at 10 m a pixel: tenfold steps until 40 lines at most
    const wide = host([-5, 42, 8, 51], 10);
    const grid = addCrsGrid(wide.map, { labels: false });

    await grid.ready;
    // Some 1000 km each way: a hundred lines every 10 km, so every 100 km, about ten each way
    expect(grid.spacing).toBe(100_000);
    expect(wide.data.lines[0]?.length).toBeGreaterThanOrEqual(16);
    expect(wide.data.lines[0]?.length).toBeLessThanOrEqual(30);
    expect(wide.data.labels).toEqual([]);
    // The same view: nothing drawn again
    wide.listeners.forEach((listener) => {
      listener();
    });
    expect(wide.sets.lines).toBe(1);
  });

  test('fitted again once the relief come under a still camera changes the scale', async () => {
    const paris = host([2.3, 48.83, 2.4, 48.89], 12);
    const grid = addCrsGrid(paris.map, { labels: false });

    await grid.ready;
    const before = grid.spacing;

    paris.view.perPixel = 5;
    paris.listeners.get('idle')?.();
    expect(grid.spacing).toBeLessThan(before);
    expect(paris.sets.lines).toBe(2);
  });

  test("kept to Lambert-93's area on a view of the world", async () => {
    const world = host([-180, -90, 180, 90], 50_000);
    const grid = addCrsGrid(world.map, { labels: false });

    await grid.ready;
    const [xmin = 0, ymin = 0, xmax = 0, ymax = 0] = grid.area ?? [];
    const l93 = getCrs('EPSG:2154');
    const points = (world.data.lines[0] ?? []).flatMap((f) =>
      f.geometry?.type === 'LineString' ? f.geometry.coordinates : [],
    );

    // Lambert-93's rectangle around mainland France, every point of the lines inside it
    expect(xmin).toBeLessThan(100_000);
    expect(xmax).toBeGreaterThan(1_200_000);
    expect(ymin).toBeLessThan(6_050_000);
    expect(ymax).toBeGreaterThan(7_100_000);
    expect(points.length).toBeGreaterThan(0);
    points.forEach(([lon = 0, lat = 0]) => {
      const [x = 0, y = 0] = l93.forward([lon, lat]);

      expect(x).toBeGreaterThanOrEqual(xmin - 1);
      expect(x).toBeLessThanOrEqual(xmax + 1);
      expect(y).toBeGreaterThanOrEqual(ymin - 1);
      expect(y).toBeLessThanOrEqual(ymax + 1);
    });
  });

  /** Web Mercator's grid over a view: its step, its lines, and the points they go through */
  const mercatorOver = async (bounds: [number, number, number, number]) => {
    const { map, data } = host(bounds, 50_000);
    const grid = addCrsGrid(map, { crs: 'EPSG:3857', labels: false });

    await grid.ready;

    const lines = (data.lines[0] ?? []).flatMap((f) =>
      f.geometry?.type === 'LineString' ? [f.geometry.coordinates] : [],
    );

    return { grid, lines, lats: lines.flat().map(([, lat = Number.NaN]) => lat) };
  };

  test('Web Mercator over the world: no area, a line every 5000 km each way', async () => {
    const { grid, lines } = await mercatorOver([-180, -85, 180, 85]);
    const parallels = lines.filter((line) => Math.abs((line[0]?.[1] ?? 0) - (line.at(-1)?.[1] ?? 0)) < 1e-9);
    // The latitude `y` metres north on Web Mercator's sphere
    const latitude = (y: number) => (Math.atan(Math.sinh(y / 6_378_137)) * 180) / Math.PI;

    expect(grid.area).toBeUndefined();
    // 50 km a pixel: 7500 km for 150 pixels, 5000 km the round step
    expect(grid.spacing).toBe(5_000_000);
    // From -20 000 km to 20 000 km east, and from -15 000 km to 15 000 km north
    expect(lines.length - parallels.length).toBe(9);
    expect(parallels).toHaveLength(7);
    parallels.forEach((line, i) => {
      expect(line[0]?.[1]).toBeCloseTo(latitude((i - 3) * 5_000_000), 6);
    });
  });

  test('Web Mercator on a view that holds the poles: its lines end where its square does', async () => {
    const { grid, lats } = await mercatorOver([-180, -90, 180, 90]);

    expect(grid.spacing).toBe(5_000_000);
    expect(Math.min(...lats)).toBeGreaterThanOrEqual(-85.0512);
    expect(Math.max(...lats)).toBeLessThanOrEqual(85.0512);
  });

  test("the footprint: Lambert-93's rectangle shaded and edged under the lines, its edges straight in Lambert-93", async () => {
    const { map, data } = host([-5, 42, 8, 51], 2000);
    const grid = addCrsGrid(map, { footprint: true, labels: false });

    await grid.ready;
    const [xmin = 0, ymin = 0, xmax = 0, ymax = 0] = grid.area ?? [];
    const l93 = getCrs('EPSG:2154');
    const shade = data.fills[0]?.[0]?.geometry;
    const ring = shade?.type === 'Polygon' ? (shade.coordinates[0] ?? []) : [];

    expect(grid.footprint).toBeDefined();
    // Its edge first, then the grid's lines
    expect(data.lines).toHaveLength(2);
    expect(ring.length).toBe(4 * 64 + 1);
    ring.forEach(([lon = 0, lat = 0]) => {
      const [x = 0, y = 0] = l93.forward([lon, lat]);
      const onEdge = Math.min(Math.abs(x - xmin), Math.abs(x - xmax), Math.abs(y - ymin), Math.abs(y - ymax));

      expect(onEdge).toBeLessThan(1e-3);
    });
    expect(addCrsGrid(map, { crs: 'EPSG:3857', footprint: true }).footprint).toBeUndefined();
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

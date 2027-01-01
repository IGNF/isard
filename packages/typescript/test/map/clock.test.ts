/** The map's clock: its time set and run, the 'time' event, and the layers following it */
import { describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { formatTime } from '../../src/cartography/raster.ts';
import type { Feature } from '../../src/data/features.ts';
import { mapHarness } from '../shared/map-harness.ts';

const { frames, create } = await mapHarness();

const YEAR_2000 = Date.UTC(2000, 0, 1);
const YEAR_2010 = Date.UTC(2010, 0, 1);

describe('the clock', () => {
  test('set, held within its range, told by the time event; the map made at its time', async () => {
    const { map } = await create({ time: YEAR_2000 });
    const told: { time: Date; playing: boolean }[] = [];

    map.on('time', (event) => told.push(event));
    expect(map.getTime().getTime()).toBe(YEAR_2000);
    map.setTime(new Date(YEAR_2010));
    expect(told.at(-1)).toEqual({ time: new Date(YEAR_2010), playing: false });
    map.setClock({ range: [YEAR_2000, Date.UTC(2005, 0, 1)] });
    expect(map.getTime().getTime()).toBe(Date.UTC(2005, 0, 1));
    map.setTime(0);
    expect(map.getTime().getTime()).toBe(YEAR_2000);
  });

  test('runs at its speed, loops over its range or stops at its end; paused where it is', async () => {
    const { map } = await create({ time: 0 });

    map.play({ speed: 1000, range: [0, 100_000] });

    // Read after `play`, which starts the clock from the page's time: a frame 4 ms later is at least 4 s of the map,
    // however slow the machine between the two
    const start = performance.now();

    expect(map.isPlaying()).toBe(true);
    frames.run(start + 4);
    expect(map.getTime().getTime()).toBeGreaterThanOrEqual(4_000);
    expect(map.getTime().getTime()).toBeLessThan(100_000);
    // Past the end: from the start again
    frames.run(start + 120);
    expect(map.getTime().getTime()).toBeLessThan(100_000);
    expect(map.isPlaying()).toBe(true);
    map.setClock({ loop: false });
    frames.run(start + 400);
    expect(map.getTime().getTime()).toBe(100_000);
    expect(map.isPlaying()).toBe(false);
    // Played again past its end: from its start
    map.play();
    expect(map.getTime().getTime()).toBe(0);
    map.pause();
    expect(map.isPlaying()).toBe(false);
    expect(frames.pending).toBe(0);
  });

  test('steps: each time held in turn, the range from the first to the last, the first again past the last', async () => {
    const [first, second, third] = [Date.UTC(1950, 0, 1), Date.UTC(2000, 0, 1), Date.UTC(2006, 0, 1)];
    const steps = [first, second, third];
    const { map } = await create({ time: first });
    const start = performance.now();

    map.play({ steps, hold: 1000 });
    expect(map.getClock().range?.map(Number)).toEqual([first, third]);
    // From the first; held 1000 ms of the page, the next one, however far
    expect(map.getTime().getTime()).toBe(first);
    frames.run(start + 500);
    expect(map.getTime().getTime()).toBe(first);
    frames.run(start + 1100);
    expect(map.getTime().getTime()).toBe(second);
    frames.run(start + 2200);
    expect(map.getTime().getTime()).toBe(third);
    frames.run(start + 3300);
    expect(map.getTime().getTime()).toBe(first);
    // Without looping: stopped on the last
    map.setClock({ loop: false });
    map.setTime(third);
    frames.run(start + 4400);
    expect(map.isPlaying()).toBe(false);
    expect(map.getTime().getTime()).toBe(third);
    // A range narrower than the steps: those within it only, from its first again past its end
    map.play({ range: [first, second], loop: true });
    map.setTime(second);
    frames.run(start + 5500);
    expect(map.getTime().getTime()).toBe(first);
    // No steps: at its speed again, the range they set let go of
    map.play({ steps: [first, second] });
    map.setClock({ steps: [] });
    expect(map.getClock().steps).toEqual([]);
    expect(map.getClock().range).toBeUndefined();
  });

  test('the dates of a JSON description are those it was written with', async () => {
    const described = { time: new Date(YEAR_2000), sun: { date: new Date(YEAR_2010) } };
    const { map, engine } = await create(described);
    const { map: again, engine: engineAgain } = await create(JSON.parse(JSON.stringify(described)));

    expect(map.getTime().getTime()).toBe(YEAR_2000);
    expect(again.getTime().getTime()).toBe(YEAR_2000);
    expect(engineAgain.last('setSun')).toEqual(engine.last('setSun'));
    expect(formatTime({ times: ['2000-01-01T00:00:00Z'] as unknown as Date[] }, YEAR_2010)).toBe('2000-01-01');
  });

  test('a text that is no date is refused, naming the option', async () => {
    const { map } = await create({ time: YEAR_2000 });

    expect(() => map.setTime('yesterday' as unknown as Date)).toThrow('isard: time: "yesterday" is not a date');
    expect(() => map.setSun({ date: 'noon' as unknown as Date })).toThrow('isard: sun: date: "noon"');
    expect(() => formatTime({ times: ['noon'] as unknown as Date[] }, 0)).toThrow('isard: time: times: "noon"');
    await expect(create({ time: 'yesterday' as unknown as Date })).rejects.toThrow('isard: time');
  });

  test('a time that is no date or no finite number is ignored: the time kept, nothing told', async () => {
    const { map, engine } = await create({ time: YEAR_2000 });
    const told: unknown[] = [];
    const sent = engine.args('setMapTime').length;

    map.on('time', (event) => told.push(event));
    map.setTime(new Date('x'));
    map.setTime(Number.POSITIVE_INFINITY);
    expect(map.getTime().getTime()).toBe(YEAR_2000);
    expect(told).toEqual([]);
    expect(engine.args('setMapTime').length).toBe(sent);
    // An invalid end: the range left as it was, rather than one that holds nothing
    map.setClock({ range: [0, new Date('x')] });
    expect(map.getClock().range).toBeUndefined();

    // A text that is no date (from JavaScript or Python, the types take none) is an error, the clock left as it was
    const text = (value: string) => value as unknown as Date;

    expect(() => map.setClock({ range: [text('2026-13-01'), text('2026-12-31')], speed: 7 })).toThrow(
      'clock: range: "2026-13-01"',
    );
    expect(() => map.play({ steps: [text('2026-01-01'), text('soon')] })).toThrow('clock: steps: "soon"');
    expect(map.getClock().range).toBeUndefined();
    expect(map.getClock().speed).not.toBe(7);

    const made = await create({ time: new Date('x') });

    expect(Math.abs(made.map.getTime().getTime() - Date.now())).toBeLessThan(60_000);
  });
});

describe('layers following the time', () => {
  const building = (built: number): Feature => ({
    type: 'Feature',
    properties: { built },
    geometry: {
      type: 'Polygon',
      coordinates: [
        [
          [2.3, 48.8],
          [2.31, 48.8],
          [2.31, 48.81],
          [2.3, 48.8],
        ],
      ],
    },
  });

  test("fills and extrusions: their dates sent with their style, the map's time to the engine when it changes", async () => {
    const start = Date.UTC(1920, 0, 1);
    const { map, engine } = await create({ time: start });
    const data = [building(1900), building(1950)];
    const fills = map.addFills({ data, time: { start: 'built' } });
    const blocks = map.addExtrusions({ data, time: { start: 'built' } });
    const styled = (id: number) => engine.args('styleFeatures').filter(([i]) => i === id);
    const properties = (id: number) => engine.args('setFeatureProperties').find(([i]) => i === id)?.[1];

    // The masks themselves made by the engine (`feature_layers_style.rs`)
    [fills.id, blocks.id].forEach((id) => {
      expect(styled(id).at(-1)?.[3]).toBe(start);
      expect(JSON.parse(String(properties(id))).map((p: { built: number }) => p.built)).toEqual([1900, 1950]);
    });
    map.setTime(Date.UTC(1960, 0, 1));
    expect(engine.args('setFeatureTime').slice(-2)).toEqual([
      [fills.id, Date.UTC(1960, 0, 1)],
      [blocks.id, Date.UTC(1960, 0, 1)],
    ]);
  });

  test("a raster's {time}: the latest of its times at or before the map's, its source changed only then", async () => {
    const times = [YEAR_2000, YEAR_2010];
    const year = (t: Date) => String(t.getUTCFullYear());

    expect(formatTime({ times, format: year }, Date.UTC(2005, 0, 1))).toBe('2000');
    expect(formatTime({ times, format: year }, Date.UTC(1990, 0, 1))).toBe('2000');
    expect(formatTime({}, Date.UTC(2005, 5, 6, 12))).toBe('2005-06-06');

    const { map, engine } = await create({ time: Date.UTC(2005, 0, 1) });

    map.addRaster({ url: 'https://tiles.example/ortho{time}/{z}/{x}/{y}.png', time: { times, format: year } });
    // The template and the time shown: the engine fills {time}
    expect(engine.last('addRaster')?.slice(0, 2)).toEqual([
      'https://tiles.example/ortho{time}/{z}/{x}/{y}.png',
      '2000',
    ]);
    map.setTime(Date.UTC(2006, 0, 1));
    expect(engine.args('setRasterSource')).toEqual([]);
    map.setTime(Date.UTC(2011, 0, 1));
    expect(engine.last('setRasterSource')?.slice(1, 3)).toEqual([
      'https://tiles.example/ortho{time}/{z}/{x}/{y}.png',
      '2010',
    ]);
  });

  test("3D Tiles: the properties of their dates sent, the map's time to the engine, no color asked again", async () => {
    const { map, engine } = await create({ time: Date.UTC(1920, 0, 1) });
    const tiles = map.addTiles3d({ url: 't.json', featureColor: () => '#f00', time: { start: 'built' } });
    const asked = engine.args('setTiles3dFeatureColors').length;

    // The features standing chosen by the engine (`city::tiles3d::layer::dated`)
    expect(engine.last('setTiles3dStyle')).toMatchObject([tiles.id, { time: { start: 'built' } }, 1]);
    map.setTime(Date.UTC(1960, 0, 1));
    expect(engine.last('setMapTime')).toEqual([Date.UTC(1960, 0, 1)]);
    expect(engine.args('setTiles3dFeatureColors').length).toBe(asked);
    tiles.setStyle({ time: undefined });
    expect(engine.last('setTiles3dStyle')).toMatchObject([tiles.id, { time: undefined }, 1]);
    expect(engine.args('setTiles3dFeatureColors').length).toBe(asked);
  });

  test("models along paths: their paths sent once, the map's time to the engine at each of the clock's changes", async () => {
    const { map, engine } = await create({ time: 5 });
    const trucks = map.addModels({
      url: 'truck.glb',
      instances: [
        { lonLat: [2, 48] },
        {
          path: {
            points: [
              [2, 48],
              [2.01, 48, 4],
            ],
            times: [0, 10],
          },
          heading: 90,
        },
      ],
    });
    const [id, indices, times, points, lengths] = engine.last('setModelPaths') ?? [];

    expect(id).toBe(trucks.id);
    expect(indices).toEqual(Uint32Array.of(1));
    expect(times).toEqual(Float64Array.of(0, 10));
    expect(points).toEqual(Float64Array.of(2, 48, 0, 2.01, 48, 4));
    expect(lengths).toEqual(Uint32Array.of(2));
    // The instance on a path stands at its first point until placed
    expect(engine.last('setModelInstances')?.[1]).toEqual(Float64Array.of(2, 48, 0, 0, 0, 0, 1, 2, 48, 0, 90, 0, 0, 1));
    expect(engine.last('setMapTime')).toEqual([5]);
    map.setTime(7);
    expect(engine.last('setMapTime')).toEqual([7]);
  });

  test("a model's animation at the map's time: its clip, speed and clock to the engine, the time once for all layers; none at rest", async () => {
    const { map, engine } = await create({ time: 4000 });
    const walkers = map.addModels({
      url: 'walker.glb',
      instances: [{ lonLat: [2, 48] }],
      animation: { clip: 'Walk', speed: 0.5, clock: true },
    });

    expect(engine.last('setModelAnimation')?.slice(0, 4)).toEqual([walkers.id, 'Walk', 0.5, true]);
    const calls = engine.args('setMapTime').length;

    map.addModels({ url: 'tree.glb', instances: Float64Array.of(2, 48, 0, 0, 0, 0, 1) });
    map.setTime(6000);
    expect(engine.args('setMapTime').length).toBe(calls + 1);
    expect(engine.last('setMapTime')).toEqual([6000]);
    walkers.setAnimation(undefined);
    expect(engine.last('setModelAnimation')).toEqual([walkers.id, undefined, 1, false, 0]);
  });

  test('a sun following the clock: placed again at each time', async () => {
    // Paris at a time of tests/fixtures/sun.json, NREL's Solar Position Algorithm its reference
    const { tolerances, positions } = JSON.parse(
      readFileSync(new URL('../../../../tests/fixtures/sun.json', import.meta.url), 'utf8'),
    ) as {
      tolerances: { degrees: number };
      positions: { place: string; lon: number; lat: number; time: number; azimuth: number; altitude: number }[];
    };
    const paris = positions.find(({ place }) => place === 'Paris');

    if (!paris) throw new Error('sun.json: no position in Paris');

    const { map, engine } = await create({ center: [paris.lon, paris.lat], time: paris.time - 6 * 3_600_000 });

    map.setSun({ clock: true });
    map.setTime(paris.time);

    const [azimuth = Number.NaN, altitude = Number.NaN] = (engine.last('setSun') ?? []) as number[];

    expect(Math.abs(azimuth - paris.azimuth)).toBeLessThan(tolerances.degrees);
    expect(Math.abs(altitude - paris.altitude)).toBeLessThan(tolerances.degrees);
  });
});

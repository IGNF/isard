/** The map's clock: its time set and run, the 'time' event, and the layers following it */
import { describe, expect, test } from 'bun:test';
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

  test("3D Tiles: the properties of their dates sent, the map's time to the engine, their colors not asked again", async () => {
    const { map, engine } = await create({ time: Date.UTC(1920, 0, 1) });
    const tiles = map.addTiles3d({ url: 't.json', featureColor: () => '#f00', time: { start: 'built' } });
    const asked = engine.args('setTiles3dFeatureColors').length;

    // The features standing chosen by the engine (`city::tiles3d::layer::dated`)
    expect(engine.last('setTiles3dTime')).toEqual([tiles.id, 'built', undefined]);
    map.setTime(Date.UTC(1960, 0, 1));
    expect(engine.last('setMapTime')).toEqual([Date.UTC(1960, 0, 1)]);
    expect(engine.args('setTiles3dFeatureColors').length).toBe(asked);
    tiles.setStyle({ time: undefined });
    expect(engine.last('setTiles3dTime')).toEqual([tiles.id, undefined, undefined]);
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
    const { map, engine } = await create({ time: Date.UTC(2024, 5, 21, 12) });

    map.setSun({ clock: true });

    const noon = engine.last('setSun');

    map.setTime(Date.UTC(2024, 5, 21, 18));
    expect(engine.last('setSun')).not.toEqual(noon);
  });
});

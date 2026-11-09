/** The layers on the map: lines in space, rasters draped, map.add, removal, networks, flows */
import { describe, expect, test } from 'bun:test';
import type { Feature, FeatureCollection, Position } from '../../src/layers/features.ts';
import { mapHarness } from '../map-harness.ts';

const { frames, create } = await mapHarness();

describe('lines in space', () => {
  const path = (coordinates: Position[]): Feature => ({
    type: 'Feature',
    geometry: { type: 'LineString', coordinates },
    properties: {},
  });

  test("each point's third coordinate sent as its height, above the ground or the sea; none on the ground", async () => {
    const { map, engine } = await create();
    const measure = map.addLines({
      data: path([
        [2.32, 48.84, 210],
        [2.321, 48.841],
      ]),
      altitudeReference: 'ground',
    });

    expect(engine.last('addLines')?.slice(4)).toEqual([Float64Array.of(210, 0), false]);
    map.addLines({ data: path([[2.3, 48.8, 35]]), altitudeReference: 'sea' });
    expect(engine.last('addLines')?.slice(4)).toEqual([Float64Array.of(35), true]);
    map.addLines({ data: path([[2.3, 48.8, 35]]) });
    expect(engine.last('addLines')?.slice(4)).toEqual([undefined, false]);
    // New points keep the layer in space
    measure.setData(
      path([
        [2.32, 48.84, 100],
        [2.321, 48.841, 50],
      ]),
    );
    expect(engine.last('setLines')?.slice(4)).toEqual([Float64Array.of(100, 50), false]);
  });
});

describe('layers', () => {
  test("a raster's style: either value alone keeps the other", async () => {
    const { map, engine } = await create();
    const raster = map.addRaster({ url: 'https://tiles.example/{z}/{x}/{y}.png', opacity: 0.8, saturation: 0.5 });

    raster.setStyle({ opacity: 0.3 });
    expect(engine.last('setRasterStyle')).toEqual([raster.id, 0.3, 0.5]);
    raster.setStyle({ saturation: 0 });
    expect(engine.last('setRasterStyle')).toEqual([raster.id, 0.3, 0]);
  });

  test("a raster's mask: the rings of its polygons in pairs, their lengths, the rings of each polygon, the side kept; changed, none", async () => {
    const { map, engine } = await create();
    const square: Position[] = [
      [0, 0],
      [1, 0],
      [1, 1],
      [0, 0],
    ];
    const hole: Position[] = [
      [0.2, 0.2],
      [0.4, 0.2],
      [0.2, 0.4],
    ];
    const polygons: FeatureCollection = {
      type: 'FeatureCollection',
      features: [
        { type: 'Feature', properties: {}, geometry: { type: 'Polygon', coordinates: [square, hole] } },
        // Not a polygon: left out
        { type: 'Feature', properties: {}, geometry: { type: 'Point', coordinates: [5, 5] } },
        { type: 'Feature', properties: {}, geometry: { type: 'MultiPolygon', coordinates: [[hole]] } },
      ],
    };
    const raster = map.addRaster({ url: 'https://tiles.example/{z}/{x}/{y}.png', mask: { polygons } });
    const [id, coordinates, lengths, rings, outside] = engine.last('setRasterMask') ?? [];

    expect(id).toBe(raster.id);
    expect([...(coordinates as Float64Array)]).toEqual([...square, ...hole, ...hole].flat());
    expect([...(lengths as Uint32Array)]).toEqual([4, 3, 3]);
    // The square with its hole, then the polygon of the MultiPolygon
    expect([...(rings as Uint32Array)]).toEqual([2, 1]);
    expect(outside).toBe(false);

    raster.setMask({ polygons: { type: 'Polygon', coordinates: [hole] }, outside: true });
    expect(engine.last('setRasterMask')?.[2]).toEqual(Uint32Array.from([3]));
    expect(engine.last('setRasterMask')?.[3]).toEqual(Uint32Array.from([1]));
    expect(engine.last('setRasterMask')?.[4]).toBe(true);
    raster.setMask(undefined);
    expect(engine.last('setRasterMask')?.[2]).toEqual(new Uint32Array());
  });

  test("a mask of data on the map: the tiles cut as they load (a loader), the engine's polygons cleared", async () => {
    const { map, engine } = await create();
    const other = map.addRaster({ url: 'https://other.example/{z}/{x}/{y}.png' });
    const raster = map.addRaster({ url: 'https://tiles.example/{z}/{x}/{y}.png' });

    expect(engine.calls.filter(([name]) => name === 'setRasterSource')).toEqual([]);
    raster.setMask({ raster: other, outside: true });

    const [id, url, loader] = engine.last('setRasterSource') ?? [];

    expect(id).toBe(raster.id);
    expect(url).toBe('https://tiles.example/{z}/{x}/{y}.png');
    // The engine fetches the tiles no more: the page does, cut by the other raster's
    expect(typeof loader).toBe('function');
    expect(engine.last('setRasterMask')?.[2]).toEqual(new Uint32Array());
    // Back to no mask: the engine fetches them again
    raster.setMask(undefined);
    expect(engine.last('setRasterSource')?.[2]).toBeUndefined();
  });

  test('a raster draped on 3D Tiles: its id, faces and opacity sent, none once taken away; a raster off the ground', async () => {
    const { map, engine } = await create();
    const raster = map.addRaster({ url: 'https://tiles.example/{z}/{x}/{y}.png', ground: false });

    expect(engine.last('addRaster')?.[7]).toBe(false);

    const tiles = map.addTiles3d({ url: 't.json', drape: { raster, opacity: 0.5 } });

    expect(engine.last('setDrape')).toEqual([tiles.id, raster.id, false, 0.5]);
    tiles.setDrape({ raster, faces: 'all' });
    expect(engine.last('setDrape')).toEqual([tiles.id, raster.id, true, 1]);
    tiles.setDrape(undefined);
    expect(engine.last('setDrape')).toEqual([tiles.id, undefined, false, 1]);
  });

  test('a raster draped on extrusions: on the roofs by default, every face, none; not in the style', async () => {
    const { map, engine } = await create();
    const raster = map.addRaster({ url: 'https://tiles.example/{z}/{x}/{y}.png', ground: false });
    const blocks = map.addExtrusions({ data: [], drape: { raster } });

    expect(engine.last('setDrape')).toEqual([blocks.id, raster.id, false, 1]);
    blocks.setDrape({ raster, faces: 'all', opacity: 0.4 });
    expect(engine.last('setDrape')).toEqual([blocks.id, raster.id, true, 0.4]);
    blocks.setDrape(undefined);
    expect(engine.last('setDrape')).toEqual([blocks.id, undefined, false, 1]);
  });

  test('a raster draped on models: on the faces looking up by default, every face, none', async () => {
    const { map, engine } = await create();
    const raster = map.addRaster({ url: 'https://tiles.example/{z}/{x}/{y}.png', ground: false });
    const models = map.addModels({ url: 'm.glb', instances: [{ lonLat: [2.35, 48.85] }], drape: { raster } });

    expect(engine.last('setDrape')).toEqual([models.id, raster.id, false, 1]);
    models.setDrape({ raster, faces: 'all', opacity: 0.6 });
    expect(engine.last('setDrape')).toEqual([models.id, raster.id, true, 0.6]);
    models.setDrape(undefined);
    expect(engine.last('setDrape')).toEqual([models.id, undefined, false, 1]);
  });

  test("a raster draped on a vector tiles layer's buildings: on its 3D buildings too", async () => {
    const { map, engine } = await create();
    const raster = map.addRaster({ url: 'https://tiles.example/{z}/{x}/{y}.png', ground: false });
    const city = map.addVectorLayer();
    const buildings3d = map.addTiles3d({ url: 't.json' });

    city.buildings3d = buildings3d;
    city.setDrape({ raster });
    expect(engine.args('setDrape').slice(-2)).toEqual([
      [city.id, raster.id, false, 1],
      [buildings3d.id, raster.id, false, 1],
    ]);
  });

  test('map.add: a layer by its type and options, the same as its add… method; an unknown type throws', async () => {
    const { map, engine } = await create();
    const fills = map.add({ type: 'fills', data: [], color: '#ff0000' });
    const lines = map.add({ type: 'lines', data: [], before: fills });

    expect(engine.args('addFills').length + engine.args('addLines').length).toBe(2);

    const order = (map as unknown as { layers: unknown[] }).layers;

    expect(order.indexOf(lines)).toBeLessThan(order.indexOf(fills));
    expect(() => map.add({ type: 'nothing' } as never)).toThrow('no layer of type nothing');
  });

  test('a preset under the options given', async () => {
    const { map, engine } = await create({ preset: 'ign-3d', pitch: 20 });

    expect(map.getCamera().pitch).toBe(20);
    // The preset's relief (the IGN's), its basemap overridden by the test's 'none'
    expect(String(engine.last('setTerrain')?.[0])).toContain('geopf');
  });

  test('a removed layer is removed once', async () => {
    const { map, engine } = await create();
    const line = map.addLines({ data: [] });

    line.remove();
    line.remove();
    expect(engine.args('removeLayer').length).toBe(1);
  });

  test('vector tiles: none on a destroyed map (their workers would never stop)', async () => {
    const { map } = await create();

    map.destroy();
    expect(() => map.vectorTiles({ style: { version: 8, sources: {}, layers: [] } })).toThrow('destroyed');
  });

  test('vector tiles: a removed labels layer is forgotten; destroy removes the layers still there', async () => {
    const { map, engine } = await create();
    const internals = map as unknown as { onTop: Set<unknown>; vectorSets: Set<unknown> };
    const tiles = map.vectorTiles({
      style: { version: 8, sources: { v: { type: 'vector', tiles: ['https://t/{z}/{x}/{y}'] } }, layers: [] },
    });
    const raster = tiles.raster();
    const labels = tiles.labels();
    const other = tiles.raster();

    expect(internals.onTop.has(labels)).toBe(true);
    labels.remove();
    expect(internals.onTop.size).toBe(0);
    other.remove();

    const removed = engine.args('removeLayer').length;
    const id = raster.id;

    tiles.remove();
    // Only the raster still on the map
    expect(engine.args('removeLayer').slice(removed)).toEqual([[id]]);
    expect(internals.vectorSets.size).toBe(0);
  });
});

describe('networks', () => {
  const nodes = Float64Array.of(0, 0, 1, 1, 2, 2);
  const costs = new Float32Array(3);

  test('nodes must be pairs, edges pairs of existing nodes', async () => {
    const { map } = await create();

    expect(() => map.addNetwork({ nodes: Float64Array.of(0, 0, 1), edges: Uint32Array.of(0, 1), costs })).toThrow(
      'network nodes must be lon, lat pairs (length 3)',
    );
    expect(() => map.addNetwork({ nodes, edges: Uint32Array.of(0, 1, 2), costs })).toThrow(
      'network edges must be node index pairs (length 3)',
    );
    expect(() => map.addNetwork({ nodes, edges: Uint32Array.of(0, 1, 1, 3), costs })).toThrow(
      'network edge 1 refers to node 3, of 3 nodes',
    );
  });
});

describe('flow layers', () => {
  test('the field and the style sent; a step each animation frame while it plays, none paused', async () => {
    const { map, engine } = await create();
    const field = {
      width: 2,
      height: 2,
      u: [1, 2, 3, 4],
      v: [0, 0, 0, 0],
      bounds: [2, 48, 3, 49] as [number, number, number, number],
    };
    const wind = map.addFlow({
      field,
      particles: 5000,
      colors: [
        [0, '#000000'],
        [10, '#ffffff'],
      ],
    });
    const [, width, height, u, , bounds] = engine.last('setFlowField') ?? [];
    const [, speeds, colors] = engine.last('setFlowStyle') ?? [];
    const numbers = (a: unknown) => [...(a as Iterable<number>)];

    expect(engine.last('addFlow')).toEqual([5000, 24]);
    expect([width, height, numbers(u), numbers(bounds)]).toEqual([2, 2, [1, 2, 3, 4], [2, 48, 3, 49]]);
    expect(numbers(speeds)).toEqual([0, 10]);
    expect(numbers(colors)).toEqual([0, 0, 0, 1, 1, 1, 1, 1]);

    // A step each frame, by the time since the last
    const steps = engine.args('stepFlow').length;

    frames.run(1000);
    frames.run(1020);
    expect(engine.args('stepFlow').length).toBe(steps + 2);
    expect(engine.last('stepFlow')?.[1]).toBeCloseTo(0.02, 6);
    // Paused: none, but a step asked for
    wind.pause();
    frames.flush();
    expect(engine.args('stepFlow').length).toBe(steps + 2);
    wind.step(0.5);
    expect(engine.last('stepFlow')?.[1]).toBe(0.5);
    expect(wind.playing).toBe(false);
    wind.remove();
  });

  test("a model's hours: the two fields around the time sent, mixed by how far between them", async () => {
    const { map, engine } = await create();
    const hour = (u: number) => ({
      width: 2,
      height: 2,
      u: [u, u, u, u],
      v: [0, 0, 0, 0],
      bounds: [2, 48, 3, 49] as [number, number, number, number],
    });
    const wind = map.addFlow({
      fields: [
        { time: 3_600_000, field: hour(2) },
        { time: 0, field: hour(1) },
        { time: 7_200_000, field: hour(3) },
      ],
      time: 1_800_000,
      playing: false,
    });
    const first = (a: unknown[] | undefined, k = 3) => (a?.[k] as Float32Array | undefined)?.[0];
    const length = (a: unknown[] | undefined) => (a?.[1] as Float32Array | undefined)?.length;

    // Sorted by time: halfway between the first two
    expect(first(engine.last('setFlowField'))).toBe(1);
    expect(first(engine.last('setFlowNext'), 1)).toBe(2);
    expect(engine.last('setFlowBlend')?.[1]).toBe(0.5);
    // Within the same two: only the blend
    const sent = engine.args('setFlowField').length;

    wind.setTime(2_700_000);
    expect(engine.args('setFlowField').length).toBe(sent);
    expect(engine.last('setFlowBlend')?.[1]).toBe(0.75);
    // Between the next two: the next hour already on the engine becomes its field, only the one after it sent
    wind.setTime(new Date(5_400_000));
    expect(engine.args('setFlowField').length).toBe(sent);
    expect(engine.args('promoteFlowNext').length).toBe(1);
    expect(first(engine.last('setFlowNext'), 1)).toBe(3);
    expect(engine.last('setFlowBlend')?.[1]).toBe(0.5);
    // Past the last: its field alone
    wind.setTime(9_000_000);
    expect(engine.args('promoteFlowNext').length).toBe(2);
    expect(length(engine.last('setFlowNext'))).toBe(0);
    expect(engine.last('setFlowBlend')?.[1]).toBe(0);
    wind.remove();
  });
});

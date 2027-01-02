/** The layers on the map: lines in space, rasters draped, map.add, removal */

import { describe, expect, spyOn, test } from 'bun:test';
import { VectorTiles } from '../../src/cartography/vectortiles.ts';
import type { Feature, FeatureCollection, Position } from '../../src/data/features.ts';
import { VectorLayer } from '../../src/generated/cartography/vectors.ts';
import type { Layer } from '../../src/layers/layers.ts';
import type { Drape } from '../../src/types.ts';
import type { FakeEngine } from '../shared/fakes.ts';
import { mapHarness } from '../shared/map-harness.ts';

const { create, frames, loseDevice, reported, restoreDevice } = await mapHarness();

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

    expect(engine.last('addLines')?.slice(4)).toEqual([Float64Array.of(210, 0), 'ground']);
    map.addLines({ data: path([[2.3, 48.8, 35]]), altitudeReference: 'sea' });
    expect(engine.last('addLines')?.slice(4)).toEqual([Float64Array.of(35), 'sea']);
    map.addLines({ data: path([[2.3, 48.8, 35]]) });
    expect(engine.last('addLines')?.slice(4)).toEqual([undefined, undefined]);
    // New points keep the layer in space
    measure.setData(
      path([
        [2.32, 48.84, 100],
        [2.321, 48.841, 50],
      ]),
    );
    expect(engine.last('setLines')?.slice(4)).toEqual([Float64Array.of(100, 50), 'ground']);
  });
});

describe('data given while the page is hidden', () => {
  const ships = (lons: number[]): Feature[] =>
    lons.map((lon) => ({ type: 'Feature', geometry: { type: 'Point', coordinates: [lon, 48] }, properties: { lon } }));
  const hide = (hidden: boolean) => {
    Object.defineProperty(document, 'hidden', { configurable: true, value: hidden });
  };

  test('the last data alone is sent, when a frame is drawn again; whoever reads the layer has it at once', async () => {
    const { map, engine } = await create();
    const layer = map.addCircles({ data: ships([1, 2]) });

    frames.flush();
    hide(true);
    try {
      for (let lon = 0; lon < 100; lon += 1) layer.setData(ships([lon, lon + 1]));
      layer.setStyle({ radius: 9 });
      layer.setValues(Float32Array.of(5, 6));
      expect(layer.features().map((f) => f.properties)).toEqual([{ lon: 99 }, { lon: 100 }]);
      expect(engine.args('setCircles')).toHaveLength(0);
      expect(engine.args('setFeatureValues')).toHaveLength(0);

      hide(false);
      frames.flush();
      expect(engine.args('setCircles')).toHaveLength(1);
      expect(engine.last('setFeatureValues')?.[1]).toEqual(Float32Array.of(5, 6));
      expect(String(engine.last('styleFeatures')?.[2])).toContain('"radius":9');
      // Shown: sent in the call
      layer.setData(ships([7, 8]));
      expect(engine.args('setCircles')).toHaveLength(2);
    } finally {
      hide(false);
    }
  });

  test('a refused style throws at once and is not kept', async () => {
    const { map, engine } = await create();
    const layer = map.addCircles({ data: ships([1, 2]), color: 'blue' });

    frames.flush();
    hide(true);
    try {
      layer.setData(ships([3, 4]));
      expect(() => layer.setStyle({ color: 'nocolor' })).toThrow('nocolor');
      hide(false);
      frames.flush();
      expect(String(engine.last('styleFeatures')?.[2])).toContain('"color":"blue"');
    } finally {
      hide(false);
    }
  });

  test('an error of what waits for a frame is reported, the frame drawn', async () => {
    const { map, engine } = await create();

    frames.flush();

    const rendered = engine.args('render').length;

    map.beforeNextFrame(() => {
      throw new Error('late');
    });
    map.requestRender();
    frames.flush();
    expect(engine.args('render').length).toBeGreaterThan(rendered);
    expect(reported.map(String)).toEqual(['Error: late']);
  });

  test('another number of features: the layer made again once, as the frame is drawn', async () => {
    const { map, engine } = await create();
    const layer = map.addCircles({ data: ships([1, 2]) });

    frames.flush();
    hide(true);
    try {
      layer.setData(ships([1]));
      layer.setData(ships([1, 2, 3]));
      expect(engine.args('addCircles')).toHaveLength(1);
      hide(false);
      frames.flush();
      expect(engine.args('addCircles')).toHaveLength(2);
      expect(engine.last('addCircles')?.[2]).toBe(3);
      expect(engine.args('removeLayer')).toHaveLength(1);
    } finally {
      hide(false);
    }
  });
});

describe('the layers of vector tiles, shown and hidden together', () => {
  const style = { version: 8 as const, sources: {}, layers: [] };
  /** Whether the engine draws a layer: neither it nor its group hidden (`Layers::set_group_visible`) */
  const groupOf = (engine: FakeEngine, id: number) =>
    engine
      .args('setLayerGroupVisible')
      .filter(([layer]) => layer === id)
      .at(-1)?.[1] ?? true;

  test('a layer made while they are hidden is hidden too; one hidden alone stays so when they are shown', async () => {
    const { map, engine } = await create();
    const tiles = map.vectorTiles({ style });
    const alone = tiles.vectors();

    alone.setVisible(false);
    tiles.setVisible(false);
    expect(tiles.getVisible()).toBe(false);

    const late = tiles.vectors();

    expect([alone, late].map((layer) => groupOf(engine, layer.id))).toEqual([false, false]);
    tiles.setVisible(true);
    expect([alone, late].map((layer) => groupOf(engine, layer.id))).toEqual([true, true]);
    expect(engine.args('setVectorLayerShown').filter(([id]) => id === alone.id)).toEqual([
      [alone.id, true],
      [alone.id, false],
    ]);
    expect(alone.visible).toBe(false);
    expect(late.visible).toBe(true);
  });

  test('the layer of their polygons that masks a raster stays shown, made before they are hidden or after', async () => {
    const { map, engine } = await create();
    const tiles = map.vectorTiles({ style });
    const masked = () =>
      map.addRaster({ url: 'https://tiles.example/{z}/{x}/{y}.png', mask: { vectorTiles: tiles, layer: 'water' } });
    const maskOf = (raster: Layer) => {
      const id = engine
        .args('setRasterDataMask')
        .filter(([cut]) => cut === raster.id)
        .at(-1)?.[1];

      if (typeof id !== 'number') throw new Error('no mask');

      return id;
    };
    const before = masked();

    tiles.setVisible(false);

    const after = masked();

    expect([before, after].map((raster) => groupOf(engine, maskOf(raster)))).toEqual([true, true]);
  });

  test('hidden from their creation with the option, and in an engine made after a GPU loss', async () => {
    const { map, engine } = await create();
    const tiles = map.vectorTiles({ style, visible: false });
    const layer = tiles.vectors();

    expect(tiles.getVisible()).toBe(false);
    expect(groupOf(engine, layer.id)).toBe(false);
    await loseDevice(map);
    await restoreDevice();
    expect(groupOf(map.engine as unknown as FakeEngine, layer.id)).toBe(false);
  });
});

describe('a pick', () => {
  test("reads a layer's features once, by the numbers they had when it was asked", async () => {
    const { map, engine } = await create();
    const layer = map.addCircles({
      data: [{ type: 'Feature', geometry: { type: 'Point', coordinates: [2, 48] }, properties: { name: 'a' } }],
    });
    const read = spyOn(layer, 'featureAt');

    frames.flush();
    engine.polls = [{ x: 1, y: 1, hit: { layer: layer.id, index: 0 } }];

    const picked = map.pickFeature([1, 1]);

    frames.run();
    expect((await picked)?.feature?.properties).toEqual({ name: 'a' });
    expect(read).not.toHaveBeenCalled();
  });
});

describe('layers', () => {
  test('a map destroyed ends its layers as their removal does, once', async () => {
    const { map } = await create();
    const layer = map.addCircles({ data: [] });
    let ended = 0;

    layer.whenRemoved.push(() => {
      ended += 1;
    });
    map.destroy();
    expect(ended).toBe(1);
    expect(layer.removed).toBe(true);
    layer.remove();
    expect(ended).toBe(1);
  });

  test("a raster's style: either value alone keeps the other", async () => {
    const { map, engine } = await create();
    const raster = map.addRaster({ url: 'https://tiles.example/{z}/{x}/{y}.png', opacity: 0.8, saturation: 0.5 });

    raster.setStyle({ opacity: 0.3 });
    expect(engine.last('setRasterStyle')).toEqual([raster.id, 0.3, 0.5]);
    raster.setStyle({ saturation: 0 });
    expect(engine.last('setRasterStyle')).toEqual([raster.id, 0.3, 0]);
    expect(raster.getStyle()).toEqual({ opacity: 0.3, saturation: 0 });
  });

  test("a raster's credits are the map's while it is on it", async () => {
    const { map } = await create();
    const raster = map.addRaster({ url: 'https://tiles.example/{z}/{x}/{y}.png', attribution: '© Example' });

    expect(map.attributions()).toContain('© Example');
    raster.remove();
    expect(map.attributions()).not.toContain('© Example');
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

  test("a mask of another raster layer: sent to the engine with its side, range and encoding, the tiles still the engine's; none: cleared", async () => {
    const { map, engine } = await create();
    const other = map.addRaster({ url: 'https://other.example/{z}/{x}/{y}.png' });
    const raster = map.addRaster({ url: 'https://tiles.example/{z}/{x}/{y}.png' });

    raster.setMask({ raster: other, outside: true });
    expect(engine.last('setRasterDataMask')).toEqual([raster.id, other.id, true, undefined, false]);
    // The engine fetches the tiles itself and cuts them where it draws them: no polygons, no loader of the page
    expect(engine.last('setRasterMask')?.[2]).toEqual(new Uint32Array());
    expect(engine.calls.filter(([name]) => name === 'setRasterSource')).toEqual([]);

    raster.setMask({ raster: other, range: [5, 9000], encoding: 'mapbox' });
    expect(engine.last('setRasterDataMask')).toEqual([raster.id, other.id, false, Float64Array.from([5, 9000]), true]);
    raster.setMask(undefined);
    expect(engine.last('setRasterDataMask')).toEqual([raster.id, undefined, false, undefined, false]);
  });

  test('a mask of a raster added after the one it cuts is found again in the engine made after a GPU loss', async () => {
    const { map } = await create();
    const ortho = map.addRaster({ url: 'https://tiles.example/{z}/{x}/{y}.png' });
    const relief = map.addRaster({ url: 'https://relief.example/{z}/{x}/{y}.png' });

    ortho.setMask({ raster: relief, range: [5, 9000] });
    await loseDevice(map);
    await restoreDevice();

    const engine = map.engine as unknown as FakeEngine;
    const sent = engine.args('setRasterDataMask').filter(([id]) => id === ortho.id);

    // Without a layer as it is made, the other having no id yet
    expect(sent.map((args) => args[1])).toEqual([undefined, relief.id]);
  });

  test("a mask of a vector tiles' layer: a hidden vector layer of its polygons cuts the raster in the engine, kept for the same polygons, removed with the mask or the raster", async () => {
    const { map, engine } = await create();
    const layers = () => (map as unknown as { layers: Layer[] }).layers;
    const vectorTiles = map.vectorTiles();
    const raster = map.addRaster({
      url: 'https://tiles.example/{z}/{x}/{y}.png',
      mask: { vectorTiles, layer: 'water' },
    });
    const cut = layers().find((l) => l.worksFor === raster);

    if (!(cut instanceof VectorLayer)) throw new Error('no layer of the polygons');
    expect(engine.last('setRasterDataMask')).toEqual([raster.id, cut.id, false, undefined, false]);
    // The other side of the same polygons: the same layer, the raster's tiles not loaded again
    raster.setMask({ vectorTiles, layer: 'water', outside: true });
    expect(engine.last('setRasterDataMask')).toEqual([raster.id, cut.id, true, undefined, false]);
    expect(engine.args('setRasterSource')).toEqual([]);
    // Others: another layer in its place
    raster.setMask({ vectorTiles, layer: 'landuse', filter: ['==', ['get', 'class'], 'park'] });
    expect(cut.removed).toBe(true);
    expect(layers().filter((l) => l.worksFor === raster)).toHaveLength(1);
    raster.setMask(undefined);
    expect(engine.last('setRasterDataMask')?.[1]).toBeUndefined();
    expect(layers().filter((l) => l.worksFor === raster)).toEqual([]);

    raster.setMask({ vectorTiles, layer: 'water' });
    raster.remove();
    expect(layers().filter((l) => l.worksFor === raster)).toEqual([]);
  });

  test('a raster draped on 3D Tiles: its id, faces and opacity sent, none once taken away; a raster off the ground', async () => {
    const { map, engine } = await create();
    const raster = map.addRaster({ url: 'https://tiles.example/{z}/{x}/{y}.png', ground: false });

    expect(engine.last('addRaster')?.[8]).toBe(false);

    const tiles = map.addTiles3d({ url: 't.json', drape: { raster, opacity: 0.5 } });

    expect(engine.last('setDrape')).toEqual([tiles.id, raster.id, false, 0.5]);
    tiles.setDrape({ raster, faces: 'all' });
    expect(engine.last('setDrape')).toEqual([tiles.id, raster.id, true, 1]);
    tiles.setDrape(undefined);
    expect(engine.last('setDrape')).toEqual([tiles.id, undefined, false, 1]);
  });

  test('splats: the file and its placement alone, as the engine makes a tileset of one tile; none for a tileset', async () => {
    const { map, engine } = await create();

    map.addSplats({ url: 'room.sog', position: [2, 48, 30], heading: 90, opacity: 0.5 });
    expect(engine.last('addTiles3d')).toEqual(['room.sog', undefined, undefined, expect.any(String)]);
    expect(JSON.parse(String(engine.last('addTiles3d')?.[3]))).toEqual({ position: [2, 48, 30], heading: 90 });
    expect(engine.last('setTiles3dStyle')?.[1]).toMatchObject({ opacity: 0.5 });
    map.addTiles3d({ url: 't.json', geoid: true, compressTextures: false });
    expect(engine.last('addTiles3d')).toEqual(['t.json', true, false, undefined]);
  });

  test('a raster the engine refuses: not kept, nor the layer of its mask; a layer added while the GPU is lost has its id on the next engine', async () => {
    const { map, engine } = await create();
    const layers = () => (map as unknown as { layers: Layer[] }).layers;
    const vectorTiles = map.vectorTiles();
    const url = 'https://tiles.example/{z}/{x}/{y}.png';
    const before = layers().length;

    Object.assign(engine, {
      setLayerVisible: () => {
        throw new Error('refused');
      },
    });
    expect(() => map.addRaster({ url, mask: { vectorTiles, layer: 'water' } })).toThrow('refused');
    expect(layers()).toHaveLength(before);
    // The raster itself, then its mask's layer, taken off the engine
    expect(engine.args('removeLayer')).toHaveLength(2);

    await loseDevice(map);

    const added = map.addRaster({ url, mask: { vectorTiles, layer: 'water' } });

    await restoreDevice();

    const next = map.engine as unknown as FakeEngine;
    const ids = layers().map((layer) => layer.id);

    expect(ids).toContain(added.id);
    expect(ids.every((id) => id >= 0)).toBe(true);
    expect(new Set(ids).size).toBe(ids.length);
    expect(next.last('setRasterDataMask')?.slice(0, 2)).toEqual([
      added.id,
      layers().find((l) => l.worksFor === added)?.id,
    ]);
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

  test("a raster draped on a vector tiles layer's buildings: kept, sent to the engine, told to its companions", async () => {
    const { map, engine } = await create();
    const raster = map.addRaster({ url: 'https://tiles.example/{z}/{x}/{y}.png', ground: false });
    const told: (Drape | undefined)[] = [];
    // Its companions (the 3D buildings' drape among them) are its VectorTiles': only what the layer tells them here
    const tiles = {
      vectorCompanions: () => ({
        styled: () => Promise.resolve(),
        refresh: () => undefined,
        setFacades: () => undefined,
        setDrape: (drape?: Drape) => told.push(drape),
      }),
    };
    const city = map.placeLayer(new VectorLayer(map, tiles as unknown as VectorTiles, {}));

    city.setDrape({ raster });
    expect(engine.args('setDrape').at(-1)).toEqual([city.id, raster.id, false, 1]);
    expect(city.getDrape()).toEqual({ raster });
    expect(told).toEqual([{ raster }]);
    expect(city.getFacades()).toBe(false);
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
    expect(engine.last('setTerrain')?.[0]).toBe('{"model":"ign"}');
  });

  test('a layer whose creation throws is not kept: the error thrown, the next layer added as if it was never there', async () => {
    const { map, engine } = await create();
    const internals = map as unknown as { layers: unknown[] };

    engine.failing.add('addLines');
    expect(() => map.addLines({ data: [] })).toThrow('addLines failed');
    engine.failing.delete('addLines');

    const fills = map.addFills({ data: [] });

    expect(internals.layers).toEqual([fills]);
    expect(engine.order).toEqual([fills.id]);
  });

  test('a layer the engine has but cannot finish is taken off it: no layer drawn that nothing holds', async () => {
    const { map, engine } = await create();
    const url = 'https://tiles.example/{z}/{x}/{y}.png';
    const vectorTiles = map.vectorTiles();

    engine.failing.add('setRasterDataMask');
    expect(() => map.addRaster({ url, mask: { vectorTiles, layer: 'water' } })).toThrow('setRasterDataMask failed');
    // The raster, then its mask's layer
    expect(engine.args('removeLayer')).toHaveLength(2);
    expect((map as unknown as { layers: unknown[] }).layers).toEqual([]);
  });

  test('a layer added on top is where the engine put it: the order sent only for one added under the labels', async () => {
    const { map, engine } = await create();
    const sent = () => engine.args('setLayerOrder').length;
    const before = sent();
    const fills = map.addFills({ data: [] });
    const lines = map.addLines({ data: [] });

    expect(sent()).toBe(before);

    const labels = map.addSymbols({ data: [], text: 'name' });
    const circles = map.addCircles({ data: [] });

    expect(sent()).toBe(before + 1);
    expect(engine.order).toEqual([fills.id, lines.id, circles.id, labels.id]);
  });

  test('a removed layer is removed once', async () => {
    const { map, engine } = await create();
    const line = map.addLines({ data: [] });

    line.remove();
    line.remove();
    expect(engine.args('removeLayer').length).toBe(1);
  });

  test('a layer removed after its map is destroyed: nothing left to do, nothing thrown', async () => {
    const { map } = await create();
    const line = map.addLines({ data: [] });
    const photos = [{ lonLat: [2, 48] as [number, number], url: 'p.jpg' }];
    const panoramas = map.addPanoramas({ photos });

    map.destroy();
    expect(() => line.remove()).not.toThrow();
    expect(() => panoramas.remove()).not.toThrow();
  });

  test('vector tiles: none on a destroyed map (their workers would never stop)', async () => {
    const { map } = await create();

    map.destroy();
    expect(() => map.vectorTiles({ style: { version: 8, sources: {}, layers: [] } })).toThrow('destroyed');
  });

  test("the application's labels over a basemap's, whichever came first; the other layers under both", async () => {
    const { map } = await create();
    const style = { version: 8, sources: { v: { type: 'vector', tiles: ['https://t/{z}/{x}/{y}'] } }, layers: [] };
    const internals = map as unknown as { layers: unknown[] };
    const shops = map.addSymbols({ data: [], text: 'shop' });
    const basemap = map.vectorTiles({ style }).labels();
    const names = map.addSymbols({ data: [], text: 'name' });
    const fills = map.addFills({ data: [] });
    const order = (layer: unknown) => internals.layers.indexOf(layer);

    // Drawn and placed from the top: the application's labels first, a basemap's shields and names never in their place
    expect(order(fills)).toBeLessThan(order(basemap));
    expect(order(basemap)).toBeLessThan(order(shops));
    expect(order(basemap)).toBeLessThan(order(names));
  });

  test('vector tiles: a raster layer of the style added once the zoom shows it, under the vector layer', async () => {
    const { map, engine } = await create({ zoom: 12 });
    const style = {
      version: 8 as const,
      sources: {
        v: { type: 'vector' as const, tiles: ['https://t/{z}/{x}/{y}'] },
        relief: { type: 'raster' as const, tiles: ['https://t/shade/{z}/{x}/{y}.png'], maxzoom: 6, tileSize: 256 },
      },
      layers: [{ id: 'shade', type: 'raster' as const, source: 'relief', maxzoom: 7 }],
    };
    const tiles = new VectorTiles(map, { style });
    const ground = tiles.vectors();
    const before = engine.args('addRaster').length;

    await new Promise((r) => setTimeout(r, 20));
    expect(engine.args('addRaster').length).toBe(before);
    map.setCamera({ zoom: 5 });
    frames.flush();
    map.setCamera({ zoom: 4 });
    frames.flush();
    expect(engine.args('addRaster').length).toBe(before + 1);
    expect(engine.order.at(-1)).toBe(ground.id);
  });

  test('vector tiles: the labels brought by the tiles of a vector layer drawing them, each tile asked once; their own once it goes', async () => {
    const { map, engine } = await create();
    const style = {
      version: 8 as const,
      sources: { v: { type: 'vector' as const, tiles: ['https://t/{z}/{x}/{y}'] } },
      layers: [{ id: 'names', type: 'symbol' as const, source: 'v', 'source-layer': 'place' }],
    };
    const tiles = new VectorTiles(map, { style });
    const ground = tiles.vectors();
    const labels = tiles.labels();
    const settled = () => new Promise((r) => setTimeout(r, 20));

    await settled();
    // One engine layer streams the tiles for both: its labels given after its style, shown by the symbol layer
    expect(engine.args('addVectorTiles').length).toBe(1);
    expect(engine.last('setVectorTileLayer')?.[0]).toBe(ground.id);
    expect(engine.args('setVectorTileLayer').length).toBe(1);
    expect(engine.last('setVectorTileLabelStyle')).toEqual([ground.id, expect.any(String)]);
    expect(engine.last('setVectorTileLabels')?.slice(0, 2)).toEqual([ground.id, labels.id]);

    // The vector layer removed, the labels keep: a layer of tiles of their own
    ground.remove();
    await settled();
    expect(engine.args('addVectorTiles').length).toBe(2);

    const own = engine.last('setVectorTileLabels')?.[0];

    expect(own).not.toBe(ground.id);
    expect(engine.last('setVectorTileLabels')?.[1]).toBe(labels.id);

    // The labels removed, a vector layer that brought them keeps its tiles, cut without labels
    const other = tiles.vectors();
    const more = tiles.labels();

    await settled();
    expect(engine.last('setVectorTileLabels')?.slice(0, 2)).toEqual([other.id, more.id]);
    more.remove();
    expect(engine.last('setVectorTileLayer')?.[0]).toBe(other.id);
    expect(engine.last('setVectorTileLayer')?.[6]).toBeUndefined();
    expect(map.hasLayer(other)).toBe(true);
  });

  test('vector tiles: a removed labels layer is forgotten; destroy removes the layers still there', async () => {
    const { map, engine } = await create();
    const internals = map as unknown as { layers: unknown[]; vectorSets: Set<unknown> };
    const tiles = map.vectorTiles({
      style: { version: 8, sources: { v: { type: 'vector', tiles: ['https://t/{z}/{x}/{y}'] } }, layers: [] },
    });
    const ground = tiles.vectors();
    const labels = tiles.labels();
    const other = tiles.vectors();

    // Kept on top: the layer added after the labels goes under them
    expect(internals.layers).toEqual([ground, other, labels]);
    expect(engine.order).toEqual([ground.id, other.id, labels.id]);
    labels.remove();

    const last = tiles.vectors();

    // Gone, the labels no longer hold the new layers under them
    expect(internals.layers).toEqual([ground, other, last]);
    other.remove();
    last.remove();

    const removed = engine.args('removeLayer').length;
    const id = ground.id;

    tiles.remove();
    // Only the first layer still on the map
    expect(engine.args('removeLayer').slice(removed)).toEqual([[id]]);
    expect(internals.vectorSets.size).toBe(0);
  });
});

describe('the order of a layer and its companions', () => {
  const tiles = (id: string) => ({ url: `https://tiles.example/${id}/{z}/{x}/{y}.png`, id });
  /** The map's layers by their names, from the lowest */
  const names = (map: object, named: Record<string, Layer>) =>
    (Reflect.get(map, 'layers') as Layer[]).flatMap((layer) =>
      Object.keys(named).filter((name) => named[name] === layer),
    );

  test('moved with its companions, which keep their places around it; another moved under it goes under them', async () => {
    const { map } = await create();
    const [low, under, layer, over, high] = ['low', 'under', 'layer', 'over', 'high'].map((id) =>
      map.addRaster(tiles(id)),
    ) as Layer[] as [Layer, Layer, Layer, Layer, Layer];
    const named = { low, under, layer, over, high };

    layer.companions.push(over, under);
    layer.moveBefore(undefined);
    expect(names(map, named)).toEqual(['low', 'high', 'under', 'layer', 'over']);
    layer.moveBefore(low);
    expect(names(map, named)).toEqual(['under', 'layer', 'over', 'low', 'high']);
    high.moveBefore(layer);
    expect(names(map, named)).toEqual(['high', 'under', 'layer', 'over', 'low']);
  });

  test('a layer waiting for a map destroyed first is done waiting', async () => {
    const { map } = await create();
    const idle = map.whenIdle();

    map.destroy();
    await expect(idle).resolves.toBeUndefined();
  });
});

describe('what is given for data or a layer', () => {
  const ring: Position[] = [
    [0, 0],
    [1, 0],
    [1, 1],
    [0, 0],
  ];
  const area = { type: 'Polygon' as const, coordinates: [ring] };

  test('a geometry alone is a feature without properties', async () => {
    const { map } = await create();
    const fills = map.addFills({ data: area });

    expect(fills.toGeoJson().features).toEqual([{ type: 'Feature', geometry: area, properties: {} }]);
  });

  test('data that is no GeoJSON is refused, naming map.load', async () => {
    const { map } = await create();
    const refused = (data: unknown) => () => map.addLines({ data: data as Feature[] });

    for (const data of ['https://data.test/a.geojson', { url: 'walk.gpx' }, { type: 'Topology' }, null]) {
      expect(refused(data)).toThrow('map.load');
    }
  });

  test('a before that is not on the map is refused, the layers left as they were', async () => {
    const { map } = await create();
    const gone = map.addLines({ data: [] });
    const kept = map.addLines({ data: [] });
    const layers = () => (map as unknown as { layers: readonly Layer[] }).layers;

    gone.remove();

    const before = layers();

    expect(() => map.addFills({ data: [], before: gone })).toThrow('isard: before');
    expect(() => map.addFills({ data: [], before: 'roads' as unknown as Layer })).toThrow('isard: before');
    expect(() => kept.moveBefore(gone)).toThrow('isard: before');
    expect(layers()).toEqual(before);
  });

  test('a swipe or a pick given ids is refused', async () => {
    const { map } = await create();
    const layers = ['lines-1'] as unknown as Layer[];

    expect(() => map.setSwipe({ position: 100, layers })).toThrow('isard: setSwipe: layers');
    await expect(map.pickFeature([1, 1], { layers })).rejects.toThrow('isard: pick: layers');
  });

  test('a color the same for every label that is none is refused', async () => {
    const { map } = await create();

    expect(() => map.addSymbols({ data: [], text: 'a', color: 'nocolor' })).toThrow('isard: color: "nocolor"');
  });

  test('data a function of the style throws for is refused: the layer drawn before stays, and is still the one changed', async () => {
    const { map, engine } = await create();
    const point = (name?: string): Feature<{ name: string | undefined }> => ({
      type: 'Feature',
      properties: { name },
      geometry: { type: 'Point', coordinates: [5, 45] },
    });
    const color = ({ name }: { name?: string | undefined }) => {
      if (!name) throw new Error('no name');

      return 'red';
    };
    const layer = map.addCircles({ data: [point('a')], color });
    const { id } = layer;

    layer.setValues(Float32Array.of(3));
    // Another number of features, then the same
    [[point(), point()], [point()]].forEach((data) => {
      expect(() => layer.setData(data)).toThrow('no name');
      expect(layer.features().map(({ properties }) => properties.name)).toEqual(['a']);
      expect(layer.id).toBe(id);
    });
    expect(engine.args('setCircles')).toHaveLength(0);
    // The one made for the refused data, and it alone
    expect(engine.args('removeLayer')).toEqual([[id + 1]]);

    layer.setVisible(false);
    expect(engine.last('restyleLayer')?.[0]).toBe(id);
    expect(JSON.parse(String(engine.last('restyleLayer')?.[1]))).toMatchObject({ visible: false });
  });

  test('data refused as the frame is drawn, after a style accepted for other data: the former data in a style it takes', async () => {
    const { map, engine } = await create();
    const point = (properties: Record<string, string>): Feature<Record<string, string | undefined>> => ({
      type: 'Feature',
      properties,
      geometry: { type: 'Point', coordinates: [5, 45] },
    });
    const by = (name: string) => (properties: Record<string, string | undefined>) => {
      const value = properties[name];

      if (!value) throw new Error(`no ${name}`);

      return value;
    };
    const drawnStyle = () => JSON.parse(String(engine.last('styleFeatures')?.[2] ?? '{}'));

    for (const [drawn, opacity] of [
      [{ hue: 'red', tint: 'blue' }, 0.5],
      [{ hue: 'red' }, 1],
    ] as [Record<string, string>, number][]) {
      const layer = map.addCircles<Record<string, string | undefined>>({
        data: [point(drawn)],
        color: by('hue'),
        opacity: 1,
      });

      frames.flush();
      Object.defineProperty(document, 'hidden', { configurable: true, value: true });
      try {
        layer.setData([point({ tint: 'green' })]);
        layer.setStyle({ color: by('tint'), opacity: 0.5 });
        layer.setData([point({ none: '' })]);
      } finally {
        Object.defineProperty(document, 'hidden', { configurable: true, value: false });
      }
      frames.flush();
      expect(layer.features().map(({ properties }) => properties)).toEqual([drawn]);
      expect(layer.getStyle().opacity).toBe(opacity);
      expect(drawnStyle()).toMatchObject({ opacity });
      layer.remove();
    }
  });

  test('a style the engine refuses: the layer not left in it, nor the style kept', async () => {
    const { map, engine } = await create();
    const line = map.addLines({ data: [], color: '#f00' });

    Object.assign(engine, {
      styleFeatures: () => {
        throw new Error('refused');
      },
    });
    expect(() => line.setStyle({ color: 'nocolor' })).toThrow('refused');
    expect(line.getStyle().color).toBe('#f00');

    const removed = engine.args('removeLayer').length;

    expect(() => map.addLines({ data: [] })).toThrow('refused');
    expect(engine.args('removeLayer').length).toBe(removed + 1);
  });

  test('a file that arrives after the map is destroyed rejects, saying so', async () => {
    const { map } = await create();
    const { fetch } = globalThis;

    globalThis.fetch = (async () => Response.json(area)) as unknown as typeof fetch;
    try {
      const loading = map.load({ type: 'fills', data: 'https://data.test/late.geojson' });

      map.destroy();
      await expect(loading).rejects.toThrow('isard: the map was destroyed');
    } finally {
      globalThis.fetch = fetch;
    }
  });
});

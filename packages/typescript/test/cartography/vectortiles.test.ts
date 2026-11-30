/** VectorTiles: its style resolved (TileJSON, raster sources), its layers and workers, its tiles drawn as geometry */
import { afterAll, describe, expect, mock, test } from 'bun:test';
import { Icons } from '../../src/cartography/icons.ts';
import { VectorLayer } from '../../src/cartography/vectors.ts';
import { patternPlaces, translation } from '../../src/cartography/vectortiles/vectors.ts';
import { dashes, VectorTiles } from '../../src/cartography/vectortiles.ts';
import type { BasemapRequest, BasemapWork, TileVectors } from '../../src/decoding/basemap/protocol.ts';
import { geodesy } from '../../src/geodesy/module.ts';
import { BasemapWorkers, type PoolWorker } from '../../src/map/workerpool.ts';
import type { GeoMap } from '../../src/map.ts';
import type { Style } from '../../src/style/vectorstyle.ts';
import { setGlobals } from '../shared/fakes.ts';

class FakeWorker {
  messages: BasemapRequest[] = [];
  onmessage: PoolWorker['onmessage'] = null;
  onerror: PoolWorker['onerror'] = null;
  onmessageerror: PoolWorker['onmessageerror'] = null;
  /** The page's geodesy module (`loadGeodesy`), once compiled */
  geodesy?: WebAssembly.Module;
  postMessage(message: BasemapRequest) {
    if (message.type === 'geodesy') this.geodesy = message.module;
    else this.messages.push(message);
  }
  terminate() {}
}

const fetchMock = mock(async (url: string) => {
  if (url === 'https://tiles.example/planet.json')
    return Response.json({ tiles: ['https://tiles.example/{z}/{x}/{y}.pbf'], maxzoom: 13 });

  return new Response(null, { status: 404 });
});
// `window`: the timers of the updates while the camera moves
// The tiles' uploads wait for a frame (`VectorLayer`): one a task later
const restore = setGlobals({
  fetch: fetchMock,
  window: globalThis,
  requestAnimationFrame: (callback: (now: number) => void) => setTimeout(() => callback(performance.now()), 0),
});
afterAll(restore);

/** What VectorTiles needs of a map to resolve its style: workers */
const host = (workers: FakeWorker[] = []): GeoMap => {
  const pool = new BasemapWorkers(2, 'worker.js', () => {
    const w = new FakeWorker();

    workers.push(w);

    return w as unknown as PoolWorker;
  });

  return { basemapWorkers: () => ({ pool, own: true }) } as unknown as GeoMap;
};

const style = (): Style => ({
  version: 8,
  sources: {
    planet: { type: 'vector', url: 'https://tiles.example/planet.json' },
    relief: { type: 'raster', tiles: ['https://relief.example/{z}/{x}/{y}.png'], tileSize: 256, maxzoom: 9 },
    dem: { type: 'raster-dem', tiles: ['https://dem.example/{z}/{x}/{y}.png'] },
  },
  layers: [
    { id: 'background', type: 'background' },
    { id: 'water', type: 'fill', source: 'planet', 'source-layer': 'water' },
    { id: 'relief', type: 'raster', source: 'relief' },
    { id: 'hills', type: 'hillshade', source: 'dem' },
    { id: 'labels', type: 'symbol', source: 'planet', 'source-layer': 'place' },
    { id: 'elsewhere', type: 'line', source: 'other', 'source-layer': 'roads' },
  ],
});

describe('VectorTiles.load', () => {
  test("a source given by URL: its TileJSON's tiles and maxzoom; raster sources kept, other layers left out", async () => {
    const input = style();
    const layers = input.layers;
    const ready = await new VectorTiles(host(), { style: input }).ready;

    expect(ready.tiles).toBe('https://tiles.example/{z}/{x}/{y}.pbf');
    expect(ready.maxzoom).toBe(13);
    expect(ready.rasters).toEqual({
      relief: { tiles: 'https://relief.example/{z}/{x}/{y}.png', maxzoom: 9, tileSize: 256 },
    });
    expect(ready.style.layers.map((l) => l.id)).toEqual(['background', 'water', 'relief', 'labels']);
    // The application's style object is not changed
    expect(input.layers).toBe(layers);
    expect(input.layers.length).toBe(6);
  });

  test('tiles given in the style: no TileJSON; 14 by default', async () => {
    const calls = fetchMock.mock.calls.length;
    const ready = await new VectorTiles(host(), {
      style: { version: 8, sources: { v: { type: 'vector', tiles: ['https://t/{z}/{x}/{y}'] } }, layers: [] },
    }).ready;

    expect(ready.tiles).toBe('https://t/{z}/{x}/{y}');
    expect(ready.maxzoom).toBe(14);
    expect(fetchMock.mock.calls.length).toBe(calls);
  });

  test('a style without a vector source fails', async () => {
    const warn = console.warn;

    console.warn = () => undefined;
    try {
      const tiles = new VectorTiles(host(), { style: { version: 8, sources: {}, layers: [] } });

      await expect(tiles.ready).rejects.toThrow('no vector source');
    } finally {
      console.warn = warn;
    }
  });
});

describe('workers', () => {
  test('a renderer tells the workers how many they are (each keeps its share of the decoded tiles)', () => {
    const workers: FakeWorker[] = [];
    const pool = new BasemapWorkers(3, 'worker.js', () => {
      const w = new FakeWorker();

      workers.push(w);

      return w as unknown as PoolWorker;
    });

    pool.broadcast({ type: 'init', key: 'v0:r0', tiles: 't', maxzoom: 14, layers: [] });
    pool.broadcast({ type: 'drop', key: 'v0:r0' });
    // A CRS compiles the geodesy module: each worker given it (its bundle has not the bytes)
    geodesy();
    workers.forEach((w) => {
      expect(w.geodesy).toBeInstanceOf(WebAssembly.Module);
      expect(w.messages[0]).toMatchObject({ type: 'init', workers: 3 });
      expect(w.messages[1]).toEqual({ type: 'drop', key: 'v0:r0' });
    });
  });
});

describe('vectors', () => {
  /** A prepared tile of `count` styled features of sublayer 0 (no geometry; its styles as the engine takes them, opaque
   * here) */
  const cut = (count: number, styles = new Float32Array(count)): TileVectors => ({
    fills: {
      points: new Float64Array(),
      ringStart: Uint32Array.of(0),
      polygonStart: Uint32Array.of(0),
      feature: new Uint32Array(),
      fillStart: Uint32Array.of(0, 0, 0),
    },
    mesh: {
      vertices: new Uint8Array(),
      indices: new Uint32Array(),
      fillRanges: new Uint32Array(8),
      prism: false,
      pieces: new Uint8Array(),
      lineTable: new Float32Array(),
      lineRanges: new Uint32Array(4),
      blocks: new Uint8Array(),
      blockIndices: new Uint32Array(),
      blockRanges: new Uint32Array(4),
      bounds: new Float64Array(4),
    },
    styles,
    properties: Array.from({ length: count }, (_, i) => ({ i })),
    sublayer: new Uint16Array(count),
  });

  /** A VectorTiles on a fake map and engine, its geometry layer, its worker and what was sent to the engine */
  const harness = () => {
    const workers: FakeWorker[] = [];
    const pool = new BasemapWorkers(1, 'worker.js', () => {
      const w = new FakeWorker();

      workers.push(w);

      return w as unknown as PoolWorker;
    });
    const calls: [string, unknown[]][] = [];
    const engine = new Proxy(
      {},
      {
        get:
          (_, name: string) =>
          (...args: unknown[]) => {
            calls.push([name, args]);
            if (name === 'vectorTilesInView') return state.view;
            if (name === 'addVectorTiles') return 7;
            // A tile out of view kept on the GPU, shown again
            if (name === 'restoreVectorTile') return true;

            return undefined;
          },
      },
    );
    const state = {
      view: Uint32Array.of(2, 1, 1, 2, 2, 1),
      listeners: new Map<string, () => void>(),
      quality: 'high' as 'high' | 'medium' | 'low',
      /** The raster layers made (`addRaster`): their options, their opacity, whether removed */
      rasters: [] as { options: { size: number }; opacity: number; removed: boolean }[],
    };
    const map = {
      engine,
      requestRender: () => {},
      track: <T>(work: Promise<T>) => work,
      basemapWorkers: () => ({ pool, own: true }),
      hasLayer: () => false,
      detach: () => {},
      dropVectorTiles: () => {},
      getCamera: () => ({ center: [0, 0], zoom: 2, pitch: 0, bearing: 0 }),
      vectorTilesUrl: 'https://t/isard_vector_tiles_bg.wasm',
      hasRelief: true,
      // How far toward the horizon the tiles go (the map's quality)
      quality: { reach: Number.POSITIVE_INFINITY },
      getQuality: () => state.quality,
      addRaster: (options: { size: number }) => {
        const raster = {
          options,
          opacity: 1,
          removed: false,
          whenRemoved: [] as (() => void)[],
          setStyle: ({ opacity }: { opacity: number }) => {
            raster.opacity = opacity;
          },
          redraw: () => {},
          remove: () => {
            raster.removed = true;
          },
        };

        state.rasters.push(raster);

        return raster;
      },
      on: (type: string, f: () => void) => {
        state.listeners.set(type, f);

        return () => {
          if (state.listeners.get(type) === f) state.listeners.delete(type);
        };
      },
      addVectorLayer: () => {
        const layer = new VectorLayer(map as unknown as GeoMap);

        layer.attach(engine as never);

        return layer;
      },
    };
    const tiles = new VectorTiles(map as unknown as GeoMap, {
      style: {
        version: 8,
        sources: { planet: { type: 'vector', tiles: ['https://t/{z}/{x}/{y}.pbf'], maxzoom: 14 } },
        layers: [
          { id: 'water', type: 'fill', source: 'planet', 'source-layer': 'water' },
          { id: 'names', type: 'symbol', source: 'planet', 'source-layer': 'place' },
          {
            id: 'roads',
            type: 'line',
            source: 'planet',
            'source-layer': 'road',
            paint: { 'line-dasharray': [2, 1], 'line-opacity': ['interpolate', ['linear'], ['zoom'], 8, 0, 10, 1] },
          },
        ],
      },
    });
    const vector = tiles.vectors();
    // A task later, then the frame that uploads the tiles come in
    const flush = () => new Promise((r) => setTimeout(r, 0)).then(() => new Promise((r) => setTimeout(r, 0)));
    const worker = workers[0] as FakeWorker;
    const asked = () =>
      worker.messages.filter((m) => m.type === 'vectors') as (Extract<BasemapWork, { type: 'vectors' }> & {
        id: number;
      })[];
    const answer = (id: number, data: object) =>
      worker.onmessage?.call(worker as unknown as Worker, { data: { id, ...data } } as MessageEvent);

    /** The view moved: these tiles (z, x, y each) in view */
    const move = (...tiles: number[]) => {
      state.view = Uint32Array.from(tiles);
      state.listeners.get('moveend')?.();
    };

    /** The camera moving (not stopped yet): these tiles in view */
    const moving = (...tiles: number[]) => {
      state.view = Uint32Array.from(tiles);
      state.listeners.get('move')?.();
    };

    return { tiles, vector, flush, worker, asked, answer, calls, move, moving, engine, state, map };
  };

  test('the tiles in view asked for, drawn, dropped once replaced; restyled without cutting them again', async () => {
    const { tiles, vector, flush, worker, asked, answer, calls, move } = harness();

    await flush();
    // Where the vector tiles module is, then the fill and line layers, in order; the line's dashes
    expect(worker.messages[0]).toEqual({ type: 'vectorTilesModule', url: 'https://t/isard_vector_tiles_bg.wasm' });
    expect(worker.messages[1]).toMatchObject({ type: 'init', layers: [{ id: 'water' }, { id: 'roads' }] });
    expect(vector.layers.map((l) => [l.id, l.kind, l.dash])).toEqual([
      ['water', 'fill', [0, 0, 0, 0]],
      ['roads', 'line', [2, 1, 0, 0]],
    ]);
    // The roads' opacity of the zoom only: the sublayer's stops, which the engine evaluates at the camera's zoom
    expect(vector.layers.map((l) => l.opacity)).toEqual([
      1,
      [
        [8, 0],
        [9, 0.5],
        [10, 1],
      ],
    ]);
    // The caps of the lines' ends: MapLibre's default, butt
    expect(vector.layers.map((l) => l.cap)).toEqual(['butt', 'butt']);
    expect([...((calls.filter(([n]) => n === 'setVectorSublayers').at(-1)?.[1][6] as Uint8Array) ?? [])]).toEqual([
      0, 0,
    ]);
    expect([...((calls.filter(([n]) => n === 'setVectorSublayers').at(-1)?.[1][5] as Float32Array) ?? [])]).toEqual([
      0, 0, 0, 0, 1, 1, 1, 1, 8, 9, 10, 10, 0, 0.5, 1, 1,
    ]);
    // The joins: MapLibre's defaults, miter and a limit of 2 (0 round, 1 miter, 2 bevel, then the limit)
    expect(vector.layers.map((l) => [l.join, l.miterLimit])).toEqual([
      ['miter', 2],
      ['miter', 2],
    ]);
    expect([...((calls.filter(([n]) => n === 'setVectorSublayers').at(-1)?.[1][8] as Float32Array) ?? [])]).toEqual([
      1, 2, 1, 2,
    ]);
    // No translation: none, turning with the map (x, y, then 0 map or 1 viewport)
    expect([...((calls.filter(([n]) => n === 'setVectorSublayers').at(-1)?.[1][9] as Float32Array) ?? [])]).toEqual([
      0, 0, 0, 0, 0, 0,
    ]);
    expect(asked().map((m) => [m.z, m.x, m.y])).toEqual([
      [2, 1, 1],
      [2, 2, 1],
    ]);

    const [a, b] = asked();

    answer(a?.id ?? 0, { vectors: cut(2) });
    answer(b?.id ?? 0, { vectors: cut(3) });
    await flush();
    expect(vector.tileKeys).toEqual(['2/1/1', '2/2/1']);
    // Picked indices run through the tiles in the order they came
    expect(vector.featureAt(3)).toMatchObject({ properties: { i: 1 }, layer: 'water', geometry: null });

    // Zoomed in: the old tile over the new one stays until it is there; the other, out of the view, goes at once
    move(3, 2, 2);
    await flush();
    expect(vector.tileKeys).toEqual(['2/1/1']);
    answer(asked()[2]?.id ?? 0, { vectors: cut(1) });
    await flush();
    await flush();
    expect(vector.tileKeys).toEqual(['3/2/2']);
    // Kept by the engine out of view, not freed: shown again without an upload if the view comes back
    expect(calls.filter(([n]) => n === 'removeVectorTile').map(([, args]) => [args[1], args[2]])).toEqual([
      [1, true],
      [0, true],
    ]);

    // A paint change: the workers' copy restyled, then the tiles' styles asked for (not the tiles)
    vector.setPaintProperty('water', 'fill-color', '#123456');
    await flush();
    await flush();

    // The tiles kept out of view freed: they hold the old style
    expect(calls.filter(([n]) => n === 'removeVectorTile').map(([, args]) => [args[1], args[2]])).toEqual([
      [1, true],
      [0, true],
      [1, false],
      [0, false],
    ]);

    const init = worker.messages.filter((m) => m.type === 'init').at(-1);

    expect(init).toMatchObject({ key: (worker.messages[1] as { key: string }).key });
    expect(init && 'layers' in init && init.layers[0]?.paint).toEqual({ 'fill-color': '#123456' });

    const restyle = asked().at(-1);

    expect(restyle).toMatchObject({ z: 3, x: 2, y: 2, styles: true });
    answer(restyle?.id ?? 0, { styles: Float32Array.of(1, 2, 3), patterns: [] });
    await flush();
    expect(calls.filter(([n]) => n === 'setVectorTileStyles').at(-1)?.[1][1]).toBe(2);

    // Visibility: the engine's alone
    const sent = worker.messages.length;

    vector.setLayoutProperty('roads', 'visibility', 'none');
    await flush();
    expect(worker.messages.length).toBe(sent);
    expect(vector.layers[1]?.visible).toBe(false);
    tiles.remove();
  });

  test('a tile the worker failed to prepare (a trap of its module): asked for again after a pause, without a move', async () => {
    const { tiles, vector, flush, asked, answer } = harness();

    await flush();

    const [a] = asked();
    const before = asked().length;

    answer(a?.id ?? 0, { error: 'Error: isard: the vector tiles module trapped on the vector tile 2/1/1' });
    await flush();
    expect(vector.tileKeys).not.toContain('2/1/1');
    // The backoff's first pause (`TileRequests`), then the layer's update asks for it again
    await new Promise((resolve) => setTimeout(resolve, 1100));
    await flush();
    expect(
      asked()
        .slice(before)
        .map((m) => [m.z, m.x, m.y]),
    ).toContainEqual([a?.z ?? -1, a?.x ?? -1, a?.y ?? -1]);
    tiles.remove();
  });

  test('the layer removed: its tiles no longer asked for as the view moves, those coming dropped', async () => {
    const { vector, flush, asked, answer, calls, move } = harness();

    await flush();

    const before = asked().length;
    const first = asked()[0];

    vector.remove();
    expect(vector.removed).toBe(true);
    // Its tile coming after: not uploaded (nor held, the map left waiting)
    if (first) answer(first.id, { vectors: cut(1) });
    move(3, 1, 1);
    await flush();
    expect(asked().length).toBe(before);
    expect(calls.filter(([n]) => n === 'setVectorTileMesh')).toEqual([]);
  });

  test('a view left and come back to before its tiles are there: the tiles of the view come back to stay', async () => {
    const { tiles, vector, flush, asked, answer, move } = harness();

    await flush();

    const [a, b] = asked();

    answer(a?.id ?? 0, { vectors: cut(1) });
    answer(b?.id ?? 0, { vectors: cut(1) });
    await flush();
    expect(vector.tileKeys).toEqual(['2/1/1', '2/2/1']);

    // Away (its tile still asked for), then back at once: nothing to ask for
    move(3, 6, 6);
    await flush();
    move(2, 1, 1, 2, 2, 1);
    await flush();
    // The update of the view left ends: it no longer drops the tiles of the view
    answer(asked()[2]?.id ?? 0, { vectors: cut(1) });
    await flush();
    await flush();
    expect(vector.tileKeys).toEqual(['2/1/1', '2/2/1']);
    tiles.remove();
  });

  test('a long move: the tiles of the view it reaches asked for before it stops', async () => {
    const { tiles, flush, asked, answer, moving } = harness();

    await flush();

    const [a, b] = asked();

    answer(a?.id ?? 0, { vectors: cut(1) });
    answer(b?.id ?? 0, { vectors: cut(1) });
    await flush();
    moving(3, 6, 6);
    moving(3, 6, 7);
    // One update for the moves of a quarter of a second, the view of the last
    await new Promise((r) => setTimeout(r, 300));
    await flush();
    expect(
      asked()
        .slice(2)
        .map((m) => [m.z, m.x, m.y]),
    ).toEqual([[3, 6, 7]]);
    tiles.remove();
  });

  test('a tile made ready for the GPU in the workers: its mesh uploaded as it is, not kept; the prisms asked for', async () => {
    const { tiles, vector, flush, asked, answer, calls } = harness();

    await flush();

    const [a] = asked();
    const mesh = {
      vertices: new Uint8Array(24),
      indices: Uint32Array.of(0, 0, 0),
      fillRanges: Uint32Array.of(0, 3, 3, 3, 0, 0, 0, 0),
      prism: true,
      pieces: new Uint8Array(),
      lineTable: new Float32Array(),
      lineRanges: Uint32Array.of(0, 0, 0, 0),
      blocks: new Uint8Array(32),
      blockIndices: Uint32Array.of(0, 0, 0),
      blockRanges: Uint32Array.of(0, 0, 0, 3),
      bounds: Float64Array.of(0.5, 0.5, 0.6, 0.6),
    };

    // With a relief under them: the prisms built in the workers
    expect(a?.prism).toBe(true);
    answer(a?.id ?? 0, { vectors: { ...cut(2), mesh } });
    await flush();

    const sent = calls.find(([n]) => n === 'setVectorTileMesh')?.[1];

    expect(sent?.[7]).toBe(mesh.vertices);
    expect(sent?.[10]).toBe(true);
    expect(sent?.[14]).toBe(mesh.blocks);
    expect(sent?.[16]).toBe(mesh.blockRanges);
    // Its two features' sublayers
    expect(sent?.[18]).toEqual(Uint16Array.of(0, 0));
    // The geometry is the engine's now: only what picking needs kept with the tile
    expect(vector.featureAt(1)).toMatchObject({ properties: { i: 1 } });
    expect(
      Object.keys((vector as unknown as { tiles: Map<string, { vectors: object }> }).tiles.get('2/1/1')?.vectors ?? {}),
    ).toEqual(['properties', 'sublayer']);
    tiles.remove();
  });

  test('an engine made anew: the tiles cut again by the workers, none sent from a copy', async () => {
    const { tiles, vector, flush, asked, answer, calls, engine } = harness();

    await flush();

    const [a, b] = asked();

    answer(a?.id ?? 0, { vectors: cut(1) });
    answer(b?.id ?? 0, { vectors: cut(1) });
    await flush();
    expect(vector.tileKeys).toEqual(['2/1/1', '2/2/1']);

    const sent = calls.filter(([n]) => n === 'setVectorTileMesh').length;

    // After a device loss: the layer created again, its tiles asked for again
    vector.attach(engine as never);
    await flush();
    expect(vector.tileKeys).toEqual([]);
    expect(calls.filter(([n]) => n === 'setVectorTileMesh').length).toBe(sent);
    expect(
      asked()
        .slice(2)
        .map((m) => [m.z, m.x, m.y]),
    ).toEqual([
      [2, 1, 1],
      [2, 2, 1],
    ]);

    const [c, d] = asked().slice(2);

    answer(c?.id ?? 0, { vectors: cut(1) });
    answer(d?.id ?? 0, { vectors: cut(1) });
    await flush();
    expect(vector.tileKeys).toEqual(['2/1/1', '2/2/1']);
    expect(calls.filter(([n]) => n === 'setVectorTileMesh').length).toBe(sent + 2);
    tiles.remove();
  });

  test('a quality changed: the tiles in view asked for again, as far toward the horizon as it reaches, held to those before', async () => {
    const { tiles, vector, flush, calls, map } = harness();

    await flush();
    map.quality.reach = 3;
    vector.qualityChanged();
    await flush();
    expect(calls.filter(([n]) => n === 'vectorTilesInView').at(-1)?.[1]).toEqual([
      0,
      18,
      3,
      Uint32Array.of(2, 1, 1, 2, 2, 1),
    ]);
    tiles.remove();
  });

  test("past the source's deepest level: the tiles in view down to level 18, cut from those of the source", async () => {
    const { tiles, flush, asked, calls, move } = harness();

    await flush();
    move(16, 32768, 21000);
    await flush();
    // The view asked for down to level 18 (the source's tiles stop at 14)
    expect(calls.filter(([n]) => n === 'vectorTilesInView').map(([, args]) => args)).toContainEqual([
      0,
      18,
      Number.POSITIVE_INFINITY,
      expect.any(Uint32Array),
    ]);
    expect(asked().at(-1)).toMatchObject({ z: 16, x: 32768, y: 21000, deepest: 18 });
    tiles.remove();
  });

  test('a tile cut under the former style, there after a restyle: its styles asked for again', async () => {
    const { tiles, vector, flush, asked, answer } = harness();

    await flush();

    const [a, b] = asked();

    answer(a?.id ?? 0, { vectors: cut(1) });
    // A paint change while the second tile is still being cut
    vector.setPaintProperty('water', 'fill-color', '#123456');
    await flush();
    await flush();
    expect(
      asked()
        .filter((m) => m.styles)
        .map((m) => [m.z, m.x, m.y]),
    ).toEqual([[2, 1, 1]]);
    answer(b?.id ?? 0, { vectors: cut(1) });
    await flush();
    await flush();
    expect(
      asked()
        .filter((m) => m.styles)
        .map((m) => [m.z, m.x, m.y]),
    ).toEqual([
      [2, 1, 1],
      [2, 2, 1],
    ]);
    tiles.remove();
  });

  test('a paint change as the style loads: the tiles cut under the former style restyled once there', async () => {
    const { tiles, vector, flush, asked, answer } = harness();

    // Before the style is there (the map's first frames): the tiles are asked for under the former style, the paint
    // change done before they come
    vector.setPaintProperty('water', 'fill-color', '#123456');
    await flush();
    await flush();
    await flush();
    asked().forEach((m) => {
      answer(m.id, { vectors: cut(1) });
    });
    await flush();
    await flush();
    expect(
      asked()
        .filter((m) => m.styles)
        .map((m) => [m.z, m.x, m.y]),
    ).toEqual([
      [2, 1, 1],
      [2, 2, 1],
    ]);
    tiles.remove();
  });

  test('line-dasharray as the engine takes it', () => {
    expect(dashes([2, 1], 10)).toEqual([2, 1, 0, 0]);
    expect(dashes([3], 10)).toEqual([3, 3, 0, 0]);
    expect(dashes([1, 2, 3], 10)).toEqual([1, 2, 3, 1]);
    expect(dashes(['step', ['zoom'], ['literal', [1, 1]], 12, ['literal', [4, 2]]], 13)).toEqual([4, 2, 0, 0]);
    expect(dashes(undefined, 10)).toEqual([0, 0, 0, 0]);
    expect(dashes([0, 0], 10)).toEqual([0, 0, 0, 0]);
  });

  test('over the relief at the medium and low qualities, the fills and lines draped by a raster layer', async () => {
    const { vector, flush, calls, state, worker } = harness();
    // The style layers the workers cut the tiles under: their filters by id
    const filters = () =>
      Object.fromEntries(
        (
          (worker.messages.filter((m) => m.type === 'init').at(-1)?.layers ?? []) as { id: string; filter?: unknown }[]
        ).map((l) => [l.id, l.filter]),
      );
    const shown = () => [...((calls.filter(([n]) => n === 'setVectorSublayers').at(-1)?.[1][3] as Uint8Array) ?? [])];

    await flush();
    // High: drawn as geometry
    expect(state.rasters).toHaveLength(0);
    expect(shown()).toEqual([1, 1]);

    // Medium: a raster layer of 512 pixels drapes them, the geometry's fills and lines hidden
    state.quality = 'medium';
    vector.qualityChanged();
    await flush();
    expect(state.rasters.map((r) => [r.options.size, r.removed])).toEqual([[512, false]]);
    expect(shown()).toEqual([0, 0]);
    // Their features no longer cut (nor uploaded), their sublayers kept as numbered
    expect(filters()).toEqual({ water: false, roads: false });

    // Hidden, then shown with it
    vector.setVisible(false);
    expect(state.rasters[0]?.opacity).toBe(0);
    vector.setVisible(true);
    expect(state.rasters[0]?.opacity).toBe(1);

    // Low: tiles of 256 pixels, the one before removed
    state.quality = 'low';
    vector.qualityChanged();
    await flush();
    expect(state.rasters.map((r) => [r.options.size, r.removed])).toEqual([
      [512, true],
      [256, false],
    ]);

    // High again: the geometry back
    state.quality = 'high';
    vector.qualityChanged();
    await flush();
    expect(state.rasters.every((r) => r.removed)).toBe(true);
    expect(shown()).toEqual([1, 1]);
    expect(filters()).toEqual({ water: undefined, roads: undefined });
  });
});

test("patternPlaces: each of a tile's patterns placed in the icon atlas, zeros for one it does not have", () => {
  const icons = new Icons();

  icons.add('p/dots', { width: 4, height: 2, data: new Uint8Array(4 * 2 * 4).fill(255) }, { pixelRatio: 2 });

  const dots = icons.get('p/dots');

  expect([...patternPlaces(['dots', 'missing'], icons, 'p/')]).toEqual([
    dots?.x ?? -1,
    dots?.y ?? -1,
    4,
    2,
    2,
    0,
    0,
    0,
    0,
    0,
  ]);
  expect(patternPlaces(undefined, icons, 'p/').length).toBe(0);
});

test('translation: a fill-translate or line-translate at the camera zoom, none if it is not two numbers', () => {
  expect(translation([3, -2], 10)).toEqual([3, -2]);
  expect(
    translation(['interpolate', ['linear'], ['zoom'], 10, ['literal', [0, 0]], 12, ['literal', [4, 2]]], 11),
  ).toEqual([2, 1]);
  expect(translation(undefined, 10)).toEqual([0, 0]);
  expect(translation(['a', 'b'], 10)).toEqual([0, 0]);
});

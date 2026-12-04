/** VectorTiles: its style resolved (TileJSON, raster sources), its layers and workers, its tiles drawn as geometry */
import { afterAll, describe, expect, test } from 'bun:test';
import { Icons } from '../../src/cartography/icons.ts';
import { VectorLayer } from '../../src/cartography/vectors.ts';
import type { LoadedStyle } from '../../src/cartography/vectortiles/style.ts';
import { patternPlaces } from '../../src/cartography/vectortiles/vectors.ts';
import { VectorTiles } from '../../src/cartography/vectortiles.ts';
import type { BasemapRequest, BasemapWork, TileVectors } from '../../src/decoding/basemap/protocol.ts';
import { geodesy } from '../../src/geodesy/module.ts';
import { BasemapWorkers, type PoolWorker } from '../../src/map/workerpool.ts';
import type { GeoMap } from '../../src/map.ts';
import type { Style } from '../../src/style/vectorstyle.ts';
import type { VectorTileTaskHost } from '../../src/wasm/isard_webgpu.js';
import { inputTile, taskInput } from '../decoding/vector-tile-task.ts';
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

// `window`: the timers of the updates while the camera moves
// The tiles' uploads wait for a frame (`VectorLayer`): one a task later
const restore = setGlobals({
  window: globalThis,
  requestAnimationFrame: (callback: (now: number) => void) => setTimeout(() => callback(performance.now()), 0),
});
afterAll(restore);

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
  /** A prepared tile, packed (its content the engine's to read: opaque here) */
  const cut = (count: number): TileVectors => ({
    packed: new BigUint64Array(count + 1),
    patterns: [],
    source: { tile: [0, 0, 0], bytes: new Uint8Array(4) },
  });

  /** A VectorTiles on a fake map and engine, its geometry layer, its workers (`count`) and what was sent to the
   * engine */
  const harness = (count = 1) => {
    const workers: FakeWorker[] = [];
    const pool = new BasemapWorkers(count, 'worker.js', () => {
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
            if (name === 'addVectorTiles') return 7;
            if (name === 'setVectorTileTasks') state.host = args[1] as VectorTileTaskHost;
            // The engine bumps its style's version and broadcasts it to the tasks (`TaskStyle::to_json`)
            if (name === 'setVectorTileStyle') {
              const [, layers, tiles, maxzoom, roofs] = args;
              const json = JSON.stringify({ tiles, maxzoom, roofs, layers: JSON.parse(String(layers)) });

              state.version++;
              state.host?.broadcast(state.version, new TextEncoder().encode(json));
            }
            // Installed unless the engine's streaming no longer waits for it
            if (name === 'vectorTileArrived') {
              const key = args[1] as number;

              if (state.refused.has(key)) return false;
              state.installed.add(key);

              return true;
            }
            // A picked feature: read from the source the engine keeps for that tile
            if (name === 'vectorFeature') {
              const [, node, index] = args as number[];

              return state.installed.has(node ?? -1)
                ? { sublayer: 0, sourceLayer: 'water', properties: { node, index } }
                : undefined;
            }
            // The tiles it draws: those installed unless said otherwise
            if (name === 'vectorTilesDrawn') return Uint32Array.from(state.drawn ?? [...state.installed].sort());

            return undefined;
          },
      },
    );
    const state = {
      /** The page's side of the layer's tasks, which the engine starts (`setVectorTileTasks`) */
      host: undefined as VectorTileTaskHost | undefined,
      /** The version of the style the engine last broadcast */
      version: 0,
      /** The tiles installed, those it refuses, those it draws (all installed if undefined) */
      installed: new Set<number>(),
      refused: new Set<number>(),
      drawn: undefined as number[] | undefined,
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
    const style: Style = {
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
    };
    // The style as the engine loads it (the SDK's tests have no engine): its source's tiles and deepest level
    const loaded = async (): Promise<LoadedStyle> => ({
      style,
      tiles: 'https://t/{z}/{x}/{y}.pbf',
      maxzoom: 14,
      rasters: {},
    });
    const tiles = new VectorTiles(map as unknown as GeoMap, { style }, loaded);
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

    /** The engine starts task `id` for tile `z/x/y` (its source tile the source's deepest level's past it) */
    const start = (id: number, z: number, x: number, y: number, urgent = true) => {
      const d = Math.max(0, z - 14);

      state.host?.start(
        id,
        taskInput(state.version, [z, x, y], { deepest: 18, prism: true, withSource: true }),
        Uint32Array.of(z, x, y, z - d, x >> d, y >> d),
        urgent,
      );
    };
    /** The style the engine last broadcast to the workers, read back */
    const broadcast = (): { layers: { id: string; paint?: object; filter?: unknown }[] } | undefined => {
      const sent = worker.messages.filter((m) => m.type === 'vectorStyle').at(-1);

      return sent && JSON.parse(new TextDecoder().decode(sent.style));
    };

    return { tiles, vector, flush, worker, workers, pool, asked, answer, calls, start, broadcast, engine, state, map };
  };

  test('the tiles the engine asks for: cut by the workers, uploaded under its keys; restyled without cutting them again', async () => {
    const { tiles, vector, flush, worker, asked, answer, calls, start, broadcast, state } = harness();

    await flush();
    // Where the vector tiles module is, then the fill and line layers, in order
    expect(worker.messages[0]).toEqual({ type: 'vectorTilesModule', url: 'https://t/isard_vector_tiles_bg.wasm' });
    expect(worker.messages[1]).toMatchObject({ type: 'vectorStyle', version: state.version });
    expect(broadcast()?.layers.map((l) => l.id)).toEqual(['water', 'roads']);
    // The style layers drawn to the engine as they are, which follows their values of the zoom; the streets glowing
    // at night by the engine's default (no `lit`)
    expect(vector.layers.map((l) => l.id)).toEqual(['water', 'roads']);
    const styleLayers = calls.filter(([n]) => n === 'setVectorStyleLayers').at(-1)?.[1];

    expect(JSON.parse(String(styleLayers?.[1])).map((l: { id: string }) => l.id)).toEqual(['water', 'roads']);
    expect(styleLayers?.[2]).toEqual(new Uint8Array());
    // The engine streams the tiles: levels 0 to 18 (the source stops at 14), as far as the quality reaches
    expect(calls.find(([n]) => n === 'setVectorTileLoading')?.[1]).toEqual([7, 0, 18, Number.POSITIVE_INFINITY]);

    // The engine asks for two tiles, the first urgent
    start(0, 2, 1, 1, true);
    start(1, 2, 2, 1, false);
    await flush();
    expect(asked().map((m) => [...inputTile(m.input), m.priority])).toEqual([
      [2, 1, 1, 'high'],
      [2, 2, 1, 'auto'],
    ]);

    const [a, b] = asked();

    answer(a?.id ?? 0, { vectors: cut(2) });
    answer(b?.id ?? 0, { vectors: cut(3) });
    await flush();
    expect(calls.filter(([n]) => n === 'vectorTileArrived').map(([, args]) => args[1])).toEqual([0, 1]);
    expect(vector.tileKeys).toEqual(['2/1/1', '2/2/1']);
    // A picked feature named by its tile and its index there, read by the engine
    expect(vector.featureAt(1, 1)).toMatchObject({ properties: { node: 1, index: 1 }, layer: 'water', geometry: null });
    expect(vector.featureAt(1)).toBeUndefined();
    state.host?.forget(0);
    state.drawn = undefined;
    expect(vector.tileKeys).toEqual(['2/2/1']);

    // A paint change: the workers' copy restyled, those kept out of view let go, the drawn tiles' styles asked for
    vector.setPaintProperty('water', 'fill-color', '#123456');
    await flush();
    await flush();
    expect(calls.filter(([n]) => n === 'forgetVectorTiles').map(([, args]) => args)).toEqual([[7, false]]);

    // Under the layer's same key, its version bumped
    const styles = worker.messages.filter((m) => m.type === 'vectorStyle');

    expect(new Set(styles.map((m) => m.key)).size).toBe(1);
    expect(broadcast()?.layers[0]?.paint).toEqual({ 'fill-color': '#123456' });

    const restyle = asked().at(-1);

    expect(restyle?.styles).toBe(true);
    expect(inputTile(restyle?.input)).toEqual([2, 2, 1]);
    answer(restyle?.id ?? 0, { styles: Float32Array.of(1, 2, 3), patterns: [] });
    await flush();
    expect(calls.filter(([n]) => n === 'setVectorTileStyles').at(-1)?.[1][1]).toBe(1);

    // Visibility: the engine's alone
    const sent = worker.messages.length;

    vector.setLayoutProperty('roads', 'visibility', 'none');
    await flush();
    expect(worker.messages.length).toBe(sent);
    expect(vector.layers[1]?.layout?.visibility).toBe('none');

    // An outline added: the tiles cut again, the engine asking for them (those drawn stay until then)
    vector.setPaintProperty('water', 'fill-outline-color', '#000');
    await flush();
    await flush();
    expect(calls.filter(([n]) => n === 'forgetVectorTiles').at(-1)?.[1]).toEqual([7, true]);
    tiles.remove();
  });

  test('a tile the worker failed to prepare (a trap of its module): told to the engine, which asks for it again', async () => {
    const { tiles, vector, flush, asked, answer, calls, start } = harness();

    await flush();
    start(4, 2, 1, 1);
    await flush();

    const [a] = asked();

    answer(a?.id ?? 0, { error: 'Error: isard: the vector tiles module trapped on the vector tile 2/1/1' });
    await flush();
    expect(vector.tileKeys).not.toContain('2/1/1');
    expect(calls.filter(([n]) => n === 'vectorTileFailed').map(([, args]) => args)).toEqual([[7, 4]]);
    tiles.remove();
  });

  test('a tile the engine no longer wants: its request aborted, its cut neither uploaded nor told failed', async () => {
    const { tiles, flush, asked, answer, calls, start, state, worker } = harness();

    await flush();
    start(0, 2, 1, 1);
    await flush();

    const [a] = asked();

    state.host?.cancel(0);
    await flush();
    expect(worker.messages.some((m) => m.type === 'abort')).toBe(true);
    answer(a?.id ?? 0, { vectors: cut(1) });
    await flush();
    expect(calls.filter(([n]) => n === 'vectorTileArrived' || n === 'vectorTileFailed')).toEqual([]);
    tiles.remove();
  });

  test('a cut the engine no longer waits for when it is uploaded: not kept for picking', async () => {
    const { tiles, vector, flush, asked, answer, start, state } = harness();

    await flush();
    start(0, 2, 1, 1);
    await flush();
    state.refused.add(0);
    answer(asked()[0]?.id ?? 0, { vectors: cut(1) });
    await flush();
    expect(vector.tileKeys).toEqual([]);
    tiles.remove();
  });

  test('the layer removed: its tiles coming dropped', async () => {
    const { vector, flush, asked, answer, calls, start } = harness();

    await flush();
    start(0, 2, 1, 1);
    await flush();

    const [first] = asked();

    vector.remove();
    expect(vector.removed).toBe(true);
    // Its tile coming after: not uploaded (nor held, the map left waiting)
    if (first) answer(first.id, { vectors: cut(1) });
    await flush();
    expect(calls.filter(([n]) => n === 'vectorTileArrived')).toEqual([]);
  });

  test('a tile made ready for the GPU in the workers: handed to the engine in one call, not kept', async () => {
    const { tiles, vector, flush, asked, answer, calls, start } = harness();

    await flush();
    start(0, 2, 1, 1);
    await flush();

    const [a] = asked();

    const vectors = cut(2);

    answer(a?.id ?? 0, { vectors });
    await flush();

    const sent = calls.find(([n]) => n === 'vectorTileArrived')?.[1];

    // Its buffer handed to the engine in one call, as the workers packed it
    expect(sent?.[2]).toBe(vectors.packed);
    expect(
      calls.filter(
        ([n]) =>
          n.startsWith('setVectorTile') &&
          !['setVectorTileLoading', 'setVectorTileTasks', 'setVectorTileStyle'].includes(n),
      ),
    ).toEqual([]);
    // The geometry and the bytes its features are read from are the engine's now: only its place and its task's input
    // (for a restyle) kept with the tile
    expect(Object.keys((vector as unknown as { tiles: Map<number, object> }).tiles.get(0) ?? {})).toEqual([
      'tile',
      'source',
      'input',
    ]);
    tiles.remove();
  });

  test('an engine made anew: its streaming set again, no tile sent from a copy', async () => {
    const { tiles, vector, flush, asked, answer, calls, engine, start, state } = harness();

    await flush();
    start(0, 2, 1, 1);
    await flush();
    answer(asked()[0]?.id ?? 0, { vectors: cut(1) });
    await flush();
    expect(vector.tileKeys).toEqual(['2/1/1']);

    const sent = calls.filter(([n]) => n === 'vectorTileArrived').length;
    const host = state.host;

    // A tile in flight as the device is lost: aborted, the new engine numbering its tiles anew
    start(1, 2, 2, 1);
    await flush();

    const late = asked().at(-1);

    // After a device loss: the layer created again, its streaming and tasks' host given to the new engine
    state.host = undefined;
    vector.attach(engine as never);
    await flush();
    answer(late?.id ?? 0, { vectors: cut(1) });
    await flush();
    expect(vector.tileKeys).toEqual([]);
    expect(calls.filter(([n]) => n === 'vectorTileArrived').length).toBe(sent);
    expect(state.host === host).toBe(true);
    expect(calls.filter(([n]) => n === 'setVectorTileLoading')).toHaveLength(2);
    tiles.remove();
  });

  test('a quality changed: the tiles streamed as far toward the horizon as it reaches', async () => {
    const { tiles, vector, flush, calls, map } = harness();

    await flush();
    map.quality.reach = 3;
    vector.qualityChanged();
    await flush();
    expect(calls.filter(([n]) => n === 'setVectorTileLoading').at(-1)?.[1]).toEqual([7, 0, 18, 3]);
    tiles.remove();
  });

  test("past the source's deepest level: a tile's task run on the worker of the source's tile", async () => {
    const { tiles, flush, workers, pool, start } = harness(4);

    await flush();
    start(9, 16, 32768, 21000);
    await flush();

    const vectors = (w: FakeWorker) => w.messages.filter((m) => m.type === 'vectors').map((m) => inputTile(m.input));

    expect(vectors(pool.worker(14, 8192, 5250) as unknown as FakeWorker)).toEqual([[16, 32768, 21000]]);
    expect(workers.flatMap(vectors)).toHaveLength(1);
    tiles.remove();
  });

  test('a tile cut under the former style, there after a restyle: its styles asked for again', async () => {
    const { tiles, vector, flush, asked, answer, start } = harness();

    await flush();
    start(0, 2, 1, 1);
    start(1, 2, 2, 1);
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
        .map((m) => inputTile(m.input)),
    ).toEqual([[2, 1, 1]]);
    answer(b?.id ?? 0, { vectors: cut(1) });
    await flush();
    await flush();
    expect(
      asked()
        .filter((m) => m.styles)
        .map((m) => inputTile(m.input)),
    ).toEqual([
      [2, 1, 1],
      [2, 2, 1],
    ]);
    tiles.remove();
  });

  test('a paint change as the style loads: the tiles cut under the former style restyled once there', async () => {
    const { tiles, vector, flush, asked, answer, start } = harness();

    // The tiles asked for under the former style, the paint change done before they come
    await flush();
    start(0, 2, 1, 1);
    start(1, 2, 2, 1);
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
        .map((m) => inputTile(m.input)),
    ).toEqual([
      [2, 1, 1],
      [2, 2, 1],
    ]);
    tiles.remove();
  });

  test('over the relief at the medium and low qualities, the fills and lines draped by a raster layer', async () => {
    const { vector, flush, calls, state, broadcast } = harness();
    // The style layers the workers cut the tiles under: their filters by id
    const filters = () => Object.fromEntries((broadcast()?.layers ?? []).map((l) => [l.id, l.filter]));
    // Shown, and its fills and lines draped
    const shown = () =>
      calls
        .filter(([n]) => n === 'setVectorLayerShown')
        .at(-1)?.[1]
        .slice(1);

    await flush();
    // High: drawn as geometry
    expect(state.rasters).toHaveLength(0);
    expect(shown()).toEqual([true, false]);

    // Medium: a raster layer of 512 pixels drapes them, the geometry's fills and lines hidden
    state.quality = 'medium';
    vector.qualityChanged();
    await flush();
    expect(state.rasters.map((r) => [r.options.size, r.removed])).toEqual([[512, false]]);
    expect(shown()).toEqual([true, true]);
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
    expect(shown()).toEqual([true, false]);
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

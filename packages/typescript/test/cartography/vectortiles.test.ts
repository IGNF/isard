/** VectorTiles: its style resolved (TileJSON, raster sources), its layers and workers, its tiles drawn as geometry */
import { afterAll, beforeAll, describe, expect, spyOn, test } from 'bun:test';
import { patternPlaces } from '../../src/cartography/vectors.ts';
import { VectorTiles } from '../../src/cartography/vectortiles.ts';
import type { TaskPlace } from '../../src/decoding/task-pool.ts';
import type { TaskAsked, TaskName, TaskResult, TileVectors } from '../../src/decoding/tasks.ts';
import { forgetEngines } from '../../src/engine-loader.ts';
import type { VectorLayer } from '../../src/generated/cartography/vectors.ts';
import type { Engine, TaskHost } from '../../src/generated/wasm/isard_webgpu.js';
import type { GeoMap } from '../../src/map.ts';
import type { Style } from '../../src/style/style.ts';
import { setGlobals } from '../shared/fakes.ts';
import { loadFakeEngine } from '../shared/loaded-engine.ts';
import { inputTile, taskInput } from '../shared/vector-tile-task.ts';

/** What the tests' pool was asked, as the messages of its one worker */
type Message =
  | { type: 'vectorStyle'; key: number | undefined; version: number; style: Uint8Array }
  | (Extract<TaskAsked, { task: 'vectors' }> & { type: 'vectors'; id: number; affinity: bigint | undefined })
  | { type: 'abort'; id: number };

/** The pool of a `VectorTiles` (`TaskPool`), standing in for its workers: what it is asked kept as messages, each task
 * answered by the test */
class FakePool {
  messages: Message[] = [];
  private readonly pending = new Map<number, { resolve: (r: TaskResult) => void; reject: (e: Error) => void }>();
  private next = 1;

  broadcast(_task: TaskName, version: number, style: Uint8Array, key?: number): void {
    this.messages.push({ type: 'vectorStyle', key, version, style });
  }

  run(asked: TaskAsked, signal?: AbortSignal, place?: TaskPlace): Promise<TaskResult> {
    return new Promise((resolve, reject) => {
      const id = this.next++;

      if (asked.task === 'vectors') this.messages.push({ ...asked, type: 'vectors', id, affinity: place?.affinity });
      this.pending.set(id, { resolve, reject });
      signal?.addEventListener('abort', () => {
        this.messages.push({ type: 'abort', id });
        reject(new DOMException('aborted', 'AbortError'));
      });
    });
  }

  /** The worker's answer to task `id`: its tile, or its error */
  answer(id: number, data: { vectors: TileVectors } | { error: string }): void {
    const task = this.pending.get(id);

    if ('error' in data) task?.reject(new Error(data.error));
    else task?.resolve({ task: 'vectors', words: data.vectors.packed, attached: data.vectors.patterns });
  }

  /** How many times it was asked to load the vector tiles module ahead of its first task */
  ahead = 0;

  loadVectorTilesAhead(): void {
    this.ahead += 1;
  }

  forgetLayerState(): void {}
  destroy(): void {}
}

/** The key of tile `z/x/y`, as the engine gives a task's affinity (`isard_map::camera::tiles::tile_key`) */
const tileKey = (z: number, x: number, y: number): bigint => (BigInt(z) << 58n) | (BigInt(x) << 29n) | BigInt(y);

// `window`: the timers of the updates while the camera moves
// The tiles' uploads wait for a frame (`VectorLayer`): one a task later
const restore = setGlobals({
  window: globalThis,
  requestAnimationFrame: (callback: (now: number) => void) => setTimeout(() => callback(performance.now()), 0),
});
afterAll(restore);
// The styles are loaded by the engine's module
beforeAll(async () => {
  await loadFakeEngine();
});
afterAll(forgetEngines);

describe('vectors', () => {
  /** A prepared tile, packed (its content the engine's to read: opaque here) */
  const cut = (count: number): TileVectors => ({
    packed: new BigUint64Array(count + 1),
    patterns: [],
  });

  /** A VectorTiles on a fake map and engine, its geometry layer, its pool and what was sent to the engine */
  const harness = (more: Partial<Style> = {}) => {
    const pool = new FakePool();
    const calls: [string, unknown[]][] = [];
    const engine = new Proxy(
      {},
      {
        get:
          (_, name: string) =>
          (...args: unknown[]) => {
            calls.push([name, args]);
            // What is no filter is refused
            if (name === 'setVectorFilter' && String(args[2]).startsWith('["=",')) throw new Error('no operator "="');
            // An engine made anew holds no tile
            if (name === 'addVectorTiles') {
              state.installed.clear();

              return 7;
            }
            // A host given after the style: the style broadcast to it
            if (name === 'setVectorTileTasks') {
              state.host = args[1] as TaskHost;
              if (state.style) state.host.broadcast('vectors', state.version, state.style);
            }
            // The engine bumps its style's version and broadcasts it to the tasks (`TaskStyle::to_json`)
            if (name === 'setVectorTileLayer') {
              const [, layers, , tiles, maxzoom, roofs] = args;
              const json = JSON.stringify({ tiles, maxzoom, roofs, layers: JSON.parse(String(layers)) });

              state.version++;
              state.style = new Uint8Array(new TextEncoder().encode(json));
              state.host?.broadcast('vectors', state.version, state.style);
            }
            // Installed unless the engine's streaming no longer waits for it
            if (name === 'vectorTileArrived') {
              const key = args[1] as number;

              if (state.refused.has(key)) return false;
              state.installed.add(key);

              return true;
            }
            // The first failure alone is to be told (`isard_map::map::failures::LayerFailures`)
            if (name === 'vectorTileFailed') return calls.filter(([n]) => n === name).length === 1;
            // A picked feature: read from the source the engine keeps for that tile
            if (name === 'vectorFeature') {
              const [, node, index] = args as number[];

              return state.installed.has(node ?? -1)
                ? { sublayer: 0, sourceLayer: 'water', properties: { node, index } }
                : undefined;
            }
            // The tiles it draws (those installed unless said otherwise): level, column and row each
            if (name === 'vectorTileKeys')
              return Uint32Array.from(
                (state.drawn ?? [...state.installed].sort()).flatMap((n) => state.tiles.get(n) ?? []),
              );

            return undefined;
          },
      },
    );
    const state = {
      /** What the map waits on before it is idle (`GeoMap.track`) */
      loading: 0,
      /** The failures the map was given to tell */
      told: [] as string[],
      /** The page's side of the layer's tasks, which the engine starts (`setVectorTileTasks`) */
      host: undefined as TaskHost | undefined,
      /** The version of the style the engine last broadcast, and its bytes */
      version: 0,
      style: undefined as Uint8Array<ArrayBuffer> | undefined,
      /** The tile of each task the engine started, by id */
      tiles: new Map<number, number[]>(),
      /** The tiles installed, those it refuses, those it draws (all installed if undefined) */
      installed: new Set<number>(),
      refused: new Set<number>(),
      drawn: undefined as number[] | undefined,
      listeners: new Map<string, () => void>(),
    };
    const map = {
      engine,
      requestRender: () => {},
      failed: (error: unknown) => {
        state.told.push(String(error));
      },
      track: <T>(work: Promise<T>) => {
        const done = () => {
          state.loading -= 1;
        };

        state.loading += 1;
        work.then(done, done);

        return work;
      },
      vectorTasks: () => ({ pool, own: true }),
      // The labels' layer: what `VectorTiles` reads of it
      addSymbols: () => ({ group: [], whenRemoved: [] }),
      keepOnTop: () => {},
      icons: { addSprites: () => {}, removeSprites: () => {} },
      hasLayer: () => false,
      detach: () => {},
      dropVectorTiles: () => {},
      getCamera: () => ({ center: [0, 0], zoom: 2, pitch: 0, bearing: 0 }),
      // How far toward the horizon the tiles go (the map's quality)
      quality: { reach: Number.POSITIVE_INFINITY },
      on: (type: string, f: () => void) => {
        state.listeners.set(type, f);

        return () => {
          if (state.listeners.get(type) === f) state.listeners.delete(type);
        };
      },
      placeLayer: (layer: VectorLayer) => {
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
      ...more,
    };
    const tiles = new VectorTiles(map as unknown as GeoMap, { style });
    const vector = tiles.vectors();
    // A task later, then the frame that uploads the tiles come in
    const flush = () => new Promise((r) => setTimeout(r, 0)).then(() => new Promise((r) => setTimeout(r, 0)));
    const worker = pool;
    const asked = () => pool.messages.filter((m) => m.type === 'vectors');
    const answer = (id: number, data: { vectors: TileVectors } | { error: string }) => pool.answer(id, data);

    /** The engine starts task `id` for tile `z/x/y` (its source tile the source's deepest level's past it) */
    const start = (id: number, z: number, x: number, y: number, urgent = true, restyle = false) => {
      const d = Math.max(0, z - 14);

      state.tiles.set(id, [z, x, y]);
      state.host?.start(
        'vectors',
        id,
        taskInput(state.version, [z, x, y], { deepest: 18, withSource: true, restyle }),
        tileKey(z - d, x >> d, y >> d),
        urgent,
      );
    };
    /** The style the engine last broadcast to the workers, read back */
    const broadcast = (): { layers: { id: string; paint?: object; filter?: unknown }[] } | undefined => {
      const sent = worker.messages.filter((m) => m.type === 'vectorStyle').at(-1);

      return sent && JSON.parse(new TextDecoder().decode(sent.style));
    };

    return { tiles, vector, flush, worker, pool, asked, answer, calls, start, broadcast, engine, state, map };
  };

  test('the map is not idle while the style downloads, nor from the moment the engine asks for a tile', async () => {
    const { flush, start, answer, state } = harness();

    expect(state.loading).toBeGreaterThan(0);
    await flush();
    expect(state.loading).toBe(0);

    // The engine starts its tasks within the frame that then tells whether the map is idle
    start(1, 2, 1, 1);
    expect(state.loading).toBe(1);
    await flush();
    answer(1, { vectors: cut(1) });
    await flush();
    expect(state.loading).toBe(0);

    // A tile given up, or failed, holds it no longer
    start(2, 2, 1, 2);
    start(3, 2, 2, 2);
    expect(state.loading).toBe(2);
    await flush();
    state.host?.cancel('vectors', 2);
    await flush();
    answer(3, { error: 'no tile' });
    await flush();
    expect(state.loading).toBe(0);
  });

  test('vector tiles removed while their style downloads, or whose style is refused, hold the map no longer', async () => {
    const { tiles, state } = harness();

    tiles.labels();
    tiles.remove();
    await Promise.resolve().then(() => undefined);
    expect(state.loading).toBe(0);

    const warn = spyOn(console, 'warn').mockImplementation(() => undefined);
    const other = harness();
    const refused = new VectorTiles(other.map as unknown as GeoMap, { style: {} as Style });

    await refused.ready.catch(() => undefined);
    await other.flush();
    expect(other.state.loading).toBe(0);
    warn.mockRestore();
  });

  test('vector tiles removed while the sprites of their labels download hold the map no longer', async () => {
    const asked: string[] = [];
    // A server that never answers
    const fetching = spyOn(globalThis, 'fetch').mockImplementation(((request: Request | string) => {
      asked.push(typeof request === 'string' ? request : request.url);

      return new Promise(() => {});
    }) as unknown as typeof fetch);
    const { tiles, flush, state } = harness({
      sprite: 'https://t/sprite',
      layers: [
        {
          id: 'names',
          type: 'symbol',
          source: 'planet',
          'source-layer': 'place',
          layout: { 'icon-image': 'dot' },
        },
      ],
    });

    try {
      tiles.labels();
      await flush();
      expect(asked.some((url) => url.startsWith('https://t/sprite'))).toBe(true);
      expect(state.loading).toBeGreaterThan(0);
      tiles.remove();
      await flush();
      expect(state.loading).toBe(0);
    } finally {
      fetching.mockRestore();
    }
  });

  test('the tiles the engine asks for: cut by the workers, uploaded under its keys; restyled without cutting them again', async () => {
    const { tiles, vector, flush, worker, asked, answer, calls, start, broadcast, state } = harness();

    await flush();
    // The fill and line layers, in order
    expect(worker.messages[0]).toMatchObject({ type: 'vectorStyle', version: state.version });
    expect(broadcast()?.layers.map((l) => l.id)).toEqual(['water', 'roads']);
    // The style layers drawn to the engine as they are, which follows their values of the zoom; the streets glowing
    // at night by the engine's default (no `lit`)
    expect(vector.getStyle().layers.map((l) => l.id)).toEqual(['water', 'roads']);
    const layer = calls.filter(([n]) => n === 'setVectorTileLayer').at(-1)?.[1];

    expect(JSON.parse(String(layer?.[1])).map((l: { id: string }) => l.id)).toEqual(['water', 'roads']);
    expect(layer?.slice(2)).toEqual([new Uint8Array(), 'https://t/{z}/{x}/{y}.pbf', 14, 'data']);
    // The engine streams the tiles: levels 0 to 18 (the source stops at 14), as far as the quality reaches
    expect(calls.find(([n]) => n === 'setVectorTileLoading')?.[1]).toEqual([7, 14, Number.POSITIVE_INFINITY]);

    // The engine asks for two tiles, the first urgent: the other's request at a lower fetch priority, so that it
    // never takes a connection before the urgent one
    start(0, 2, 1, 1, true);
    start(1, 2, 2, 1, false);
    await flush();
    expect(asked().map((m) => [...inputTile(m.input), m.priority])).toEqual([
      [2, 1, 1, 'high'],
      [2, 2, 1, 'low'],
    ]);

    const [a, b] = asked();

    answer(a?.id ?? 0, { vectors: cut(2) });
    answer(b?.id ?? 0, { vectors: cut(3) });
    await flush();
    expect(calls.filter(([n]) => n === 'vectorTileArrived').map(([, args]) => args[1])).toEqual([0, 1]);
    expect(vector.getTileKeys()).toEqual(['2/1/1', '2/2/1']);
    // A picked feature named by its tile and its index there, read by the engine
    expect(vector.featureAt(1, 1)).toMatchObject({ properties: { node: 1, index: 1 }, layer: 'water', geometry: null });
    expect(vector.featureAt(1)).toBeUndefined();
    state.installed.delete(0);
    expect(vector.getTileKeys()).toEqual(['2/2/1']);

    // A paint change: to the engine, which restyles the tiles (its tests) and starts a task of their styles alone
    vector.setPaintProperty('water', 'fill-color', '#123456');
    expect(calls.filter(([n]) => n === 'setVectorPaintProperty').map(([, args]) => args)).toEqual([
      [7, 'water', 'fill-color', '"#123456"'],
    ]);
    expect(vector.getStyle().layers[0]?.paint).toEqual({ 'fill-color': '#123456' });
    expect(vector.getPaintProperty('water', 'fill-color')).toBe('#123456');
    expect(vector.getPaintProperty('roads', 'line-dasharray')).toEqual([2, 1]);
    expect(() => vector.setPaintProperty('nowhere', 'fill-color', 1)).toThrow('no style layer "nowhere"');
    start(1, 2, 2, 1, false, true);
    await flush();

    const restyle = asked().at(-1);

    expect(inputTile(restyle?.input)).toEqual([2, 2, 1]);
    answer(restyle?.id ?? 0, { vectors: cut(1) });
    await flush();
    expect(calls.filter(([n]) => n === 'vectorTileArrived').map(([, args]) => args[1])).toEqual([0, 1, 1]);

    // Visibility: to the engine, the style layers as changed; back to its default with `null`
    vector.setLayoutProperty('roads', 'visibility', 'none');
    expect(calls.filter(([n]) => n === 'setVectorLayoutProperty').at(-1)?.[1]).toEqual([
      7,
      'roads',
      'visibility',
      '"none"',
    ]);
    expect(vector.getStyle().layers[1]?.layout?.visibility).toBe('none');
    vector.setLayoutProperty('roads', 'visibility', null);
    expect(vector.getStyle().layers[1]?.layout).toEqual({});
    expect(vector.getLayoutProperty('roads', 'visibility')).toBeUndefined();
    tiles.remove();
  });

  test('a filter the engine refuses, set before the style: not kept, the others sent all the same', async () => {
    const { tiles, vector, flush, calls } = harness();
    const flat = ['==', ['get', 'type'], 'flat'];
    const mistaken = ['=', ['get', 'type'], 'flat'];
    const warn = spyOn(console, 'warn').mockImplementation(() => undefined);

    vector.setFilter('water', mistaken);
    vector.setFilter('roads', flat);
    await flush();

    expect(vector.getFilter('water')).toBeUndefined();
    expect(vector.getFilter('roads')).toEqual(flat);
    expect(calls.filter(([n]) => n === 'setVectorFilter').map(([, args]) => args[1])).toEqual(['water', 'roads']);
    expect(warn).toHaveBeenCalledTimes(1);
    expect(() => vector.setFilter('water', mistaken)).toThrow('no operator');
    expect(vector.getFilter('water')).toBeUndefined();
    warn.mockRestore();
    tiles.remove();
  });

  test('a filter set by style layer: sent to the engine, read back, none with `null`, sent to an engine made anew', async () => {
    const { tiles, vector, flush, calls, engine } = harness();
    const sent = () => calls.filter(([n]) => n === 'setVectorFilter').map(([, args]) => args.slice(1));
    const flat = ['==', ['get', 'type'], 'flat'];

    vector.setFilter('water', flat);
    expect(sent()).toEqual([]);
    await flush();
    expect(sent()).toEqual([['water', JSON.stringify(flat)]]);
    expect(vector.getFilter('water')).toEqual(flat);
    expect(vector.getFilter('roads')).toBeUndefined();
    expect(vector.getStyle().layers[0]?.filter).toEqual(flat);
    expect(() => vector.setFilter('nowhere', null)).toThrow('no style layer "nowhere"');

    vector.setFilter('water', null);
    expect(vector.getFilter('water')).toBeUndefined();
    expect(vector.getStyle().layers[0]).not.toHaveProperty('filter');

    vector.setFilter('roads', flat);
    vector.attach(engine as never);
    expect(sent().slice(-2)).toEqual([
      ['water', 'null'],
      ['roads', JSON.stringify(flat)],
    ]);
    tiles.remove();
  });

  test('its workers start and load the vector tiles module as it is made, while its style downloads', () => {
    const { pool } = harness();

    // Before the style is there: nothing else was asked of the workers yet
    expect(pool.ahead).toBe(1);
    expect(pool.messages).toEqual([]);
  });

  test('a property changed before the style is loaded: sent once the style is, and again to an engine made anew', async () => {
    const { tiles, vector, flush, calls, engine } = harness();
    const sent = () =>
      calls.filter(([n]) => n === 'setVectorTileLayer' || n === 'setVectorPaintProperty').map(([n]) => n);

    vector.setPaintProperty('water', 'fill-color', '#123456');
    expect(sent()).toEqual([]);
    await flush();
    expect(sent()).toEqual(['setVectorTileLayer', 'setVectorPaintProperty']);
    vector.attach(engine as never);
    expect(sent()).toEqual([
      'setVectorTileLayer',
      'setVectorPaintProperty',
      'setVectorTileLayer',
      'setVectorPaintProperty',
    ]);
    tiles.remove();
  });

  test('its opacity as a whole, and a backdrop not picked: sent to the engine, again to an engine made anew', async () => {
    const { tiles, vector, flush, calls, engine } = harness();
    const sent = (name: string) => calls.filter(([n]) => n === name).map(([, args]) => args);

    await flush();
    vector.setOpacity(0.4);
    vector.setPickable(false);
    expect(vector.getOpacity()).toBe(0.4);
    expect(sent('setVectorLayerOpacity').at(-1)).toEqual([7, 0.4]);
    expect(sent('setVectorLayerPickable')).toEqual([[7, false]]);
    vector.attach(engine as never);
    expect(sent('setVectorLayerOpacity').at(-1)).toEqual([7, 0.4]);
    expect(sent('setVectorLayerPickable')).toEqual([
      [7, false],
      [7, false],
    ]);
    tiles.remove();
  });

  test('a tile the worker failed to prepare (a trap of its module): told to the engine, which asks for it again and says whether the map tells it', async () => {
    const { tiles, vector, flush, asked, answer, calls, start, state } = harness();

    await flush();
    start(4, 2, 1, 1);
    start(5, 2, 1, 2);
    await flush();
    for (const { id } of asked())
      answer(id, { error: 'Error: isard: the vector tiles module trapped on the vector tile 2/1/1' });
    await flush();
    expect(vector.getTileKeys()).not.toContain('2/1/1');
    expect(calls.filter(([n]) => n === 'vectorTileFailed').map(([, args]) => args)).toEqual([
      [7, 4],
      [7, 5],
    ]);
    expect(state.told).toHaveLength(1);
    expect(state.told[0]).toContain('trapped on the vector tile 2/1/1');
    tiles.remove();
  });

  test('a tile the engine no longer wants: its request aborted, its cut neither uploaded nor told failed', async () => {
    const { tiles, flush, asked, answer, calls, start, state, worker } = harness();

    await flush();
    start(0, 2, 1, 1);
    await flush();

    const [a] = asked();

    state.host?.cancel('vectors', 0);
    await flush();
    expect(worker.messages.some((m) => m.type === 'abort')).toBe(true);
    answer(a?.id ?? 0, { vectors: cut(1) });
    await flush();
    expect(calls.filter(([n]) => n === 'vectorTileArrived' || n === 'vectorTileFailed')).toEqual([]);
    tiles.remove();
  });

  test('a task does not wait for the labels its layer is about to bring, nor is dropped once they come', async () => {
    const { tiles, vector, flush, asked, answer, calls, start } = harness();

    await flush();
    vector.labelsComing = true;
    start(0, 2, 1, 1);
    await flush();
    // Sent at once: its fills and lines drawn while the labels' sprites load
    expect(asked().length).toBe(1);
    // The labels given while it is in flight: its result still handed to the engine, which asks its labels alone
    vector.setLabels('{}', vector, 'p');
    vector.labelsComing = false;
    answer(asked()[0]?.id ?? 0, { vectors: cut(1) });
    await flush();
    expect(calls.filter(([n]) => n === 'vectorTileArrived').length).toBe(1);
    // The labels alone sent to the engine, not the style again (its tiles would be cut again)
    expect(calls.filter(([n]) => n === 'setVectorTileLayer').length).toBe(1);
    expect(calls.find(([n]) => n === 'setVectorTileLabelStyle')?.[1]).toEqual([7, '{}']);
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
    expect(vector.getTileKeys()).toEqual([]);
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
    const { tiles, flush, asked, answer, calls, start } = harness();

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
          !['setVectorTileLoading', 'setVectorTileTasks', 'setVectorTileLayer'].includes(n),
      ),
    ).toEqual([]);
    tiles.remove();
  });

  test('an engine made anew: its streaming set again, no tile sent from a copy', async () => {
    const { tiles, vector, flush, asked, answer, calls, engine, start, state } = harness();

    await flush();
    start(0, 2, 1, 1);
    await flush();
    answer(asked()[0]?.id ?? 0, { vectors: cut(1) });
    await flush();
    expect(vector.getTileKeys()).toEqual(['2/1/1']);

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
    expect(vector.getTileKeys()).toEqual([]);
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
    expect(calls.filter(([n]) => n === 'setVectorTileLoading').at(-1)?.[1]).toEqual([7, 14, 3]);
    tiles.remove();
  });

  test("past the source's deepest level: a tile's task run on the worker of the source's tile", async () => {
    const { tiles, flush, asked, start } = harness();

    await flush();
    start(9, 16, 32768, 21000);
    await flush();
    // The pool sends the tasks of one affinity to the same worker (`TaskPool`): the source tile's key
    expect(asked().map((m) => [inputTile(m.input), m.affinity])).toEqual([
      [[16, 32768, 21000], tileKey(14, 8192, 5250)],
    ]);
    tiles.remove();
  });
});

test("patternPlaces: a tile's patterns asked of the engine under the basemap's prefix, none asked for a tile without", () => {
  const asked: [string, string[]][] = [];
  const engine = {
    patternPlaces: (prefix: string, names: string[]) => {
      asked.push([prefix, names]);

      return Float32Array.of(1, 1, 4, 2, 2, 0, 0, 0, 0, 0);
    },
  } as unknown as Engine;

  expect([...patternPlaces(['dots', 'missing'], engine, 'p/')]).toEqual([1, 1, 4, 2, 2, 0, 0, 0, 0, 0]);
  expect(asked).toEqual([['p/', ['dots', 'missing']]]);
  expect(patternPlaces([], engine, 'p/').length).toBe(0);
  expect(asked.length).toBe(1);
});

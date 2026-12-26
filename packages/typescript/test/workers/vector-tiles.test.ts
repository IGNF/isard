/** The task worker's work on vector tiles and on the tiles of files (`decoding/task-runner.ts`), driven through the
 * page's messages, with vector tiles written by hand */

import { afterAll, afterEach, beforeEach, describe, expect, jest, mock, spyOn, test } from 'bun:test';
import { ogcSource } from '../../src/cartography/ogcapi.ts';
import { handleMessage } from '../../src/decoding/task-runner.ts';
import {
  keptShare,
  type Priority,
  type TaskAsked,
  type TaskReply,
  type TaskRequest,
} from '../../src/decoding/tasks.ts';
import { loadVectorTilesModule, recoverFromTrap } from '../../src/decoding/vector-tiles-module.ts';
import { setServicesUrl } from '../../src/services/module.ts';
import type { StyleLayer } from '../../src/style/vectorstyle.ts';
import type { RoofMode } from '../../src/types.api.ts';
import initVectorTiles, { VectorTileTaskStyle } from '../../src/wasm/isard_vector_tiles.js';
import { setGlobals } from '../shared/fakes.ts';
import { unpacked } from '../shared/packed-tile.ts';
import { type TaskFlags, taskInput } from '../shared/vector-tile-task.ts';
import { bytes, command, string, uint, varint, zigzag } from './mvt-writer.ts';

/** The prepared tile a task answered, read back into its arrays, with its patterns */
const tileOf = (answer: TaskReply) => {
  if (answer.type !== 'result' || answer.task !== 'vectors')
    throw new Error(`no vector tile: ${JSON.stringify(answer)}`);

  return { ...unpacked(answer.words), patterns: answer.attached };
};

/** What a task answers for a vector tile prepared */
const PREPARED = { type: 'result', task: 'vectors' };

// ── The vector tiles ──

/** A layer of features, each a point (type 1) or a line (type 2) through its points (tile units); `text` the `name`
 * property of them all */
const featuresLayer = (name: string, type: 1 | 2, features: [number, number][][], text?: string): number[] => {
  const encoded = features.map((points) => {
    const geometry: number[] = [];
    let [x, y] = [0, 0];

    points.forEach(([px, py], i) => {
      if (i === 0) geometry.push(...command(1, 1));
      else if (i === 1) geometry.push(...command(2, points.length - 1));
      geometry.push(...varint(zigzag(px - x)), ...varint(zigzag(py - y)));
      [x, y] = [px, py];
    });

    return bytes(2, [...(text ? bytes(2, [0, 0]) : []), ...uint(3, type), ...bytes(4, geometry)]);
  });
  const properties = text ? [...string(3, 'name'), ...bytes(4, string(1, text))] : [];

  return bytes(3, [...string(1, name), ...properties, ...encoded.flat(), ...uint(5, 4096)]);
};

/** A layer of one feature: a point (type 1) or a line (type 2) through `points` (tile units), `name` its property */
const layer = (name: string, type: 1 | 2, points: [number, number][], text?: string): number[] =>
  featuresLayer(name, type, [points], text);

/** A layer of one polygon (type 3) of `rings` (tile units, each closed by ClosePath), its `hauteur` an unsigned value */
const polygonLayer = (name: string, rings: [number, number][][], hauteur: number): number[] => {
  const geometry: number[] = [];
  const cursor = { x: 0, y: 0 };

  rings.forEach((ring) => {
    ring.forEach(([px, py], i) => {
      if (i === 0) geometry.push(...command(1, 1));
      else if (i === 1) geometry.push(...command(2, ring.length - 1));
      geometry.push(...varint(zigzag(px - cursor.x)), ...varint(zigzag(py - cursor.y)));
      cursor.x = px;
      cursor.y = py;
    });
    geometry.push(...command(7, 1));
  });

  const feature = [...bytes(2, [0, 0]), ...uint(3, 3), ...bytes(4, geometry)];
  const properties = [...string(3, 'hauteur'), ...bytes(4, uint(5, hauteur))];

  return bytes(3, [...string(1, name), ...properties, ...bytes(2, feature), ...uint(5, 4096)]);
};

// ── The worker's scope ──

/** A tile's bytes, a status, `hang`: a server that never answers, until the request is aborted, or `stall`: one that
 * never answers at all */
const tiles = new Map<string, Uint8Array<ArrayBuffer> | number | 'hang' | 'stall'>();

/** The replies of the worker, in their order */
const posted: TaskReply[] = [];
/** The server: a tile's bytes, a status (none: 404), or no answer until aborted; the requests it was sent, through
 * the module's `fetch` too */
const server = mock(async (url: string, init?: RequestInit) => {
  const body = tiles.get(url);

  // Never settled: the module's continuation on it never called
  if (body === 'stall') return new Promise<Response>(() => undefined);
  if (body === 'hang') {
    return new Promise<Response>((_, reject) => {
      const signal = init?.signal;

      // As `fetch` does: a request aborted before it went out fails at once
      if (signal?.aborted) reject(signal.reason);
      signal?.addEventListener('abort', () => reject(signal.reason));
    });
  }

  if (body === undefined || typeof body === 'number')
    return new Response(null, { status: typeof body === 'number' ? body : 404 });

  // The vector tiles module as a server sends it
  return new Response(body, url.endsWith('.wasm') ? { headers: { 'content-type': 'application/wasm' } } : {});
});
const restore = setGlobals({ fetch: server });
afterAll(restore);

/** A message that answers nothing */
const send = (message: TaskRequest): void => handleMessage(message, () => undefined);

// Where the modules are, as the pool says to each worker it starts: known from then on, nothing loaded
send({
  type: 'modules',
  modules: {
    vectorTiles: 'https://t/isard_vector_tiles_bg.wasm',
    tiles3d: '',
    draco: '',
    ktx2: '',
    collada: '',
    ifc: '',
    points: '',
    sog: '',
    potree: '',
    grid: '',
  },
  formats: { astc: false, bptc: false, etc: false, s3tc: false },
  keptBytes: keptShare(2),
});
const requestsAfterModules = server.mock.calls.length;

// The vector tiles module the build made (scripts/build/build.ts), served as the page would: the worker reads its tiles
// with it
tiles.set(
  'https://t/isard_vector_tiles_bg.wasm',
  new Uint8Array(await Bun.file(new URL('../../src/wasm/isard_vector_tiles_bg.wasm', import.meta.url)).arrayBuffer()),
);

beforeEach(() => {
  posted.length = 0;
});

/** The number of the next layer sharing a state with its tasks */
const keys = { next: 1 };
/** The style layers the things of a layer are placed on, broadcast to the worker, the layer's key */
const placingLayer = (layers: StyleLayer[], source = 'https://t/{z}/{x}/{y}.pbf'): number => {
  const key = keys.next++;
  const state = new TextEncoder().encode(JSON.stringify({ tiles: source, layers }));

  send({ type: 'broadcast', task: 'place', key, version: 1, state });

  return key;
};

/** A vector layer's style as its engine broadcasts it to the workers (written by `TaskStyle::to_json`), its key */
const vectorLayer = (layers: StyleLayer[], roofs: RoofMode = 'data'): number => {
  const key = keys.next++;
  const json = JSON.stringify({ tiles: 'https://t/{z}/{x}/{y}.pbf', maxzoom: 14, roofs, layers });

  send({ type: 'broadcast', task: 'vectors', key, version: 1, state: new TextEncoder().encode(json) });

  return key;
};

/** The task of vector tile `tile` of layer `key`, as the engine starts it; `styles`: its styles alone */
const vectorWork = (
  key: number,
  tile: number[],
  { covered, priority = 'auto', ...flags }: TaskFlags & { covered?: number[]; priority?: Priority } = {},
): TaskAsked => ({
  task: 'vectors',
  key,
  input: taskInput(1, tile, flags),
  priority,
  ...(covered && { covered: Float64Array.from(covered) }),
});

const ids = { next: 1 };
/** Starts a task without waiting for its reply: its id, and its last reply */
const start = (asked: TaskAsked): { id: number; run: Promise<TaskReply> } => {
  const id = ids.next++;
  const run = new Promise<TaskReply>((resolve) => {
    handleMessage({ type: 'start', id, ...asked }, (reply) => {
      posted.push(reply);
      resolve(reply);
    });
  });

  return { id, run };
};
const ask = (asked: TaskAsked): Promise<TaskReply> => start(asked).run;

/** The kinds of street furniture in the order of their numbers (`isard_layers::city::placed::furniture::Kind`) */
const FURNITURE = ['shelter', 'bin', 'postbox', 'fountain', 'rack', 'bench'];

/** The numbers of a thing placed: longitude, latitude, scale, heading, rank, kind */
const PLACED_NUMBERS = 6;

/** A `place` task: a placing task's input as the engine writes it (`isard_layers::city::placed::layer::PlacingTask`:
 * what, level, column, row, the most in a tile, the spacings) */
const place = (
  key: number,
  what: 'trees' | 'lamps' | 'furniture',
  [z, x, y]: number[],
  max: number,
  spacing: number[] = [],
) => {
  const input = new Uint8Array(18 + 8 * spacing.length);
  const view = new DataView(input.buffer);

  view.setUint8(0, ['trees', 'lamps', 'furniture'].indexOf(what));
  view.setUint8(1, z ?? 0);
  [x ?? 0, y ?? 0, max, spacing.length].forEach((n, i) => {
    view.setUint32(2 + 4 * i, n, true);
  });
  spacing.forEach((metres, i) => {
    view.setFloat64(18 + 8 * i, metres, true);
  });

  return { task: 'place' as const, key, input, priority: 'auto' as const };
};

/** The things a `place` task placed, six numbers each */
const placedOf = (answer: TaskReply): Float64Array =>
  answer.type === 'result' && answer.task === 'place' ? new Float64Array(answer.words.buffer) : new Float64Array();

/** A real trap of the module, without an export made for it (each export takes any input without panicking): its memory
 * overwritten, the allocator's state with it, as a bug writing past a buffer would, so that the next allocation reads
 * addresses past the memory and the module stops there. Its memory (`initVectorTiles` gives the instance there) */
const overwriteMemory = async (): Promise<WebAssembly.Memory> => {
  await loadVectorTilesModule();

  const { memory } = await initVectorTiles();

  new Uint8Array(memory.buffer).fill(0xff);

  return memory;
};
/** What the module throws at its next allocation, bytes copied in */
const nextAllocation = (): unknown => {
  try {
    return new VectorTileTaskStyle(1, new Uint8Array(8));
  } catch (error) {
    return error;
  }
};

describe('module traps', () => {
  test('a trap of the module: its instance made again, the next tiles read', async () => {
    tiles.set(
      'https://t/2/3/2.pbf',
      Uint8Array.from(
        polygonLayer(
          'bati_surf',
          [
            [
              [0, 0],
              [8, 0],
              [8, 8],
            ],
          ],
          1,
        ),
      ),
    );

    const key = vectorLayer([{ id: 'a', type: 'fill', source: 'plan', 'source-layer': 'bati_surf' }]);

    const warn = spyOn(console, 'warn').mockImplementation(() => undefined);
    const memory = await overwriteMemory();
    const trapped = nextAllocation();

    expect(trapped).toBeInstanceOf(WebAssembly.RuntimeError);
    expect(recoverFromTrap(trapped)).toBe(true);
    expect(warn).toHaveBeenCalledTimes(1);
    warn.mockRestore();
    // The instance made again: a new memory
    expect((await initVectorTiles()).memory).not.toBe(memory);
    // A malformed tile is not a trap: the caller's
    expect(recoverFromTrap(new Error('mvt: a field cut short'))).toBe(false);
    // The next tile read by the new instance, through the worker
    expect(await ask(vectorWork(key, [2, 3, 2]))).toMatchObject(PREPARED);
  });

  test('a trap while a tile is prepared: an error of that tile, prepared again by the new instance when asked again', async () => {
    const key = vectorLayer([{ id: 'a', type: 'fill', source: 'plan', 'source-layer': 'bati_surf' }]);
    // Its bytes read and kept by the worker first
    const first = await ask(vectorWork(key, [2, 3, 2]));

    expect(tileOf(first).sublayer.length).toBe(1);

    const warn = spyOn(console, 'warn').mockImplementation(() => undefined);

    // The next allocation, the task's input copied in, traps
    await overwriteMemory();

    const failed = await ask(vectorWork(key, [2, 3, 2]));

    expect(failed).toMatchObject({ type: 'error', aborted: false, error: expect.stringContaining('trapped') });
    warn.mockRestore();

    // Asked again (the page's backoff, `TileRequests`): its style compiled again in the new instance, the tile there
    const again = await ask(vectorWork(key, [2, 3, 2]));

    expect(Array.from(tileOf(again).features)).toEqual([0, 0]);
  });
});

describe('vectors', () => {
  test("a tile's fills and lines cut to it, in Mercator, per style layer, each styled feature with its style", async () => {
    // A building past the tile's west edge (the tile's buffer), a road leaving it at the east
    const building: [number, number][] = [
      [-1024, 0],
      [2048, 0],
      [2048, 2048],
      [-1024, 2048],
    ];
    const road: [number, number][] = [
      [0, 1024],
      [8192, 1024],
    ];

    tiles.set(
      'https://t/1/1/0.pbf',
      Uint8Array.from([...polygonLayer('bati_surf', [building], 12), ...layer('route', 2, road, 'A1')]),
    );

    const key = vectorLayer([
      { id: 'bg', type: 'background', paint: { 'background-color': '#ff0000', 'background-opacity': 0.5 } },
      {
        id: 'bati',
        type: 'fill',
        source: 'plan',
        'source-layer': 'bati_surf',
        paint: { 'fill-color': '#00ff00', 'fill-opacity': ['/', ['get', 'hauteur'], 24] },
      },
      { id: 'labels', type: 'symbol', source: 'plan', 'source-layer': 'route' },
      {
        id: 'roads',
        type: 'line',
        source: 'plan',
        'source-layer': 'route',
        paint: {
          'line-width': ['interpolate', ['linear'], ['zoom'], 0, 2, 10, 12],
          'line-gap-width': 1,
          'line-offset': ['interpolate', ['linear'], ['zoom'], 0, 0, 10, -10],
          'line-blur': 3,
        },
      },
    ]);
    const answer = await ask(vectorWork(key, [1, 1, 0]));
    const tile = tileOf(answer);

    // The background, the building, the road: one styled feature each, numbered layer after layer
    // Per styled feature its layer and index there, a background's layer past the layers
    expect(Array.from(tile?.features ?? [])).toEqual([0xffffffff, 0, 0, 0, 1, 0]);
    expect([...(tile?.sublayer ?? [])]).toEqual([0, 1, 3]);
    expect([...(tile?.fills.fillStart ?? [])]).toEqual([0, 1, 2, 2, 2]);
    // The background: the tile's square; the building cut at the tile's west edge (x 0.5)
    expect([...(tile?.fills.points ?? []).slice(0, 8)]).toEqual([0.5, 0, 1, 0, 1, 0.5, 0.5, 0.5]);
    expect(Math.min(...(tile?.fills.points ?? []).filter((_, i) => i % 2 === 0))).toBe(0.5);
    // The road, the fourth sublayer's one line (feature 2), cut at the east edge (x 1): half the world long
    expect([...(tile?.mesh.lineTable ?? [])]).toEqual([2, 0.5]);

    // Their styles evaluated by the vector tiles module (`isard-layers::vector_tiles::styles`, its tests say what
    // they hold)
    const styles = tile?.styles ?? new Float32Array();

    // Restyled: the styles alone, of the same features
    const again = await ask(vectorWork(key, [1, 1, 0], { restyle: true }));

    expect([...tileOf(again).styles]).toEqual([...styles]);
  });

  test('with the vector tiles module: the tile made ready for the GPU in the worker, its prisms if asked', async () => {
    const square: [number, number][] = [
      [1024, 1024],
      [3072, 1024],
      [3072, 3072],
      [1024, 3072],
    ];

    // A tile of level 14: smaller than a square of the grid the fills are cut along (no cut)
    tiles.set('https://t/14/8192/5000.pbf', Uint8Array.from([...polygonLayer('bati_surf', [square], 3)]));

    const key = vectorLayer([
      { id: 'bati', type: 'fill', source: 'plan', 'source-layer': 'bati_surf', paint: { 'fill-color': '#00ff00' } },
    ]);

    const flat = await ask(vectorWork(key, [14, 8192, 5000]));
    const prism = await ask(vectorWork(key, [14, 8192, 5000], { prism: true }));
    const mesh = tileOf(flat).mesh;
    const walls = tileOf(prism).mesh;

    // One square: its 4 vertices (24 bytes each) and 2 triangles, all of the building's feature
    expect(mesh?.vertices.length).toBe(4 * 24);
    expect([...(mesh?.fillRanges ?? [])]).toEqual([0, 6, 6, 6]);
    // Its vertices' features (a view of the tile's one buffer)
    const vertices = mesh?.vertices ?? new Uint8Array();

    expect(
      new Uint32Array(vertices.buffer, vertices.byteOffset, vertices.byteLength / 4)
        .filter((_, i) => i % 6 === 4)
        .every((f) => f === 0),
    ).toBe(true);
    expect(mesh?.prism).toBe(false);
    // The extent of the tile's points (Mercator)
    const at = (tile: number, px: number) => (tile + px / 4096) / 2 ** 14;

    const extent = [at(8192, 1024), at(5000, 1024), at(8192, 3072), at(5000, 3072)];

    // Then the box of its one sublayer's fills, the same, and of its lines: none
    expect([...(mesh?.bounds ?? [])]).toEqual([...extent, ...extent, Infinity, Infinity, -Infinity, -Infinity]);
    // With the prisms: the same top cap, then the bottom cap and the walls
    expect(walls?.prism).toBe(true);
    expect(walls?.fillRanges[1]).toBe(6);
    expect((walls?.fillRanges[3] ?? 0) - (walls?.fillRanges[2] ?? 0)).toBeGreaterThan(6);
  });

  test("past the source's deepest level: tiles cut from its tile there, their filters and styles of their level", async () => {
    // The north-west quarter of a tile of level 14
    const quarter: [number, number][] = [
      [0, 0],
      [2048, 0],
      [2048, 2048],
      [0, 2048],
    ];

    tiles.set('https://t/14/8300/5010.pbf', Uint8Array.from([...polygonLayer('landuse', [quarter], 0)]));

    const key = vectorLayer([
      // Drawn from zoom 15 only: hidden under it, whatever the tile
      { id: 'near', type: 'fill', source: 'planet', 'source-layer': 'landuse', filter: ['>=', ['zoom'], 15] },
    ]);
    const vectorsOf = async (z: number, x: number, y: number, deepest?: number) => {
      const answer = await ask(vectorWork(key, [z, x, y], deepest === undefined ? {} : { deepest }));

      return tileOf(answer);
    };
    const polygonsOf = (t: Awaited<ReturnType<typeof vectorsOf>>) => (t?.fills.polygonStart.length ?? 1) - 1;
    const source = await vectorsOf(14, 8300, 5010);
    // Level 15, the north-west child: the quarter covers all of it, cut to it
    const child = await vectorsOf(15, 16600, 10020, 18);
    // The south-east child: none of it
    const away = await vectorsOf(15, 16601, 10021, 18);

    // The source's own tile, its deepest (stretched past it): kept, shown from zoom 15
    expect(polygonsOf(source)).toBe(1);
    expect(polygonsOf(child)).toBe(1);
    expect(polygonsOf(away)).toBe(0);
    const xs = [...(child?.fills.points ?? [])].filter((_, i) => i % 2 === 0);

    expect(Math.min(...xs)).toBeCloseTo(16600 / 2 ** 15, 12);
    expect(Math.max(...xs)).toBeCloseTo(16601 / 2 ** 15, 12);
  });

  test("a circle layer's points, each its styled feature", async () => {
    tiles.set('https://t/14/8301/5011.pbf', Uint8Array.from(layer('poi', 1, [[1024, 2048]])));

    const key = vectorLayer([
      {
        id: 'dots',
        type: 'circle',
        source: 'planet',
        'source-layer': 'poi',
        paint: {
          'circle-color': '#ff0000',
          'circle-opacity': ['case', ['has', 'missing'], 1, 0.5],
          'circle-radius': ['interpolate', ['linear'], ['zoom'], 14, 4, 15, 8],
          'circle-stroke-width': 2,
          'circle-stroke-color': '#0000ff',
        },
      },
    ]);
    const answer = await ask(vectorWork(key, [14, 8301, 5011]));
    const tile = tileOf(answer);

    // Its point in Mercator, its sublayer's points from 0 to 1
    expect([...(tile?.circles?.points ?? [])]).toEqual([(8301 + 0.25) / 2 ** 14, (5011 + 0.5) / 2 ** 14]);
    expect([...(tile?.circles?.feature ?? [])]).toEqual([0]);
    expect([...(tile?.circles?.circleStart ?? [])]).toEqual([0, 1]);
  });

  test("a fill's pattern: its name listed with the tile, once", async () => {
    const square: [number, number][] = [
      [0, 0],
      [2048, 0],
      [2048, 2048],
      [0, 2048],
    ];

    tiles.set('https://t/14/8302/5012.pbf', Uint8Array.from(polygonLayer('landuse', [square], 0)));

    const key = vectorLayer([
      { id: 'plain', type: 'fill', source: 'planet', 'source-layer': 'landuse', paint: { 'fill-color': '#0f0' } },
      { id: 'dotted', type: 'fill', source: 'planet', 'source-layer': 'landuse', paint: { 'fill-pattern': 'dots' } },
      {
        id: 'walls',
        type: 'fill-extrusion',
        source: 'planet',
        'source-layer': 'landuse',
        paint: { 'fill-extrusion-height': 10, 'fill-extrusion-pattern': 'bricks' },
      },
    ]);
    const answer = await ask(vectorWork(key, [14, 8302, 5012]));
    const tile = tileOf(answer);

    expect(tile?.patterns).toEqual(['dots', 'bricks']);

    // Restyled: the styles and the names again
    const again = await ask(vectorWork(key, [14, 8302, 5012], { restyle: true }));

    expect(tileOf(again).patterns).toEqual(['dots', 'bricks']);
  });

  test("a fill's outline as a line of its sublayer", async () => {
    const square: [number, number][] = [
      [-200, 1024],
      [3072, 1024],
      [3072, 3072],
      [-200, 3072],
    ];

    tiles.set('https://t/3/4/2.pbf', Uint8Array.from([...polygonLayer('landuse', [square], 0)]));

    const key = vectorLayer([
      {
        id: 'landuse',
        type: 'fill',
        source: 'planet',
        'source-layer': 'landuse',
        paint: {
          'fill-color': ['interpolate', ['linear'], ['zoom'], 0, '#000000', 10, '#ffffff'],
          'fill-outline-color': '#ff0000',
        },
      },
    ]);
    const answer = await ask(vectorWork(key, [3, 4, 2]));
    const tile = tileOf(answer);
    // Two styled features: the fill, then its outline (the same feature, the same sublayer)
    expect(Array.from(tile?.features ?? [])).toEqual([0, 0, 0, 0]);
    expect([...(tile?.sublayer ?? [])]).toEqual([0, 0]);
    // Its lines in the fill's sublayer, each of the outline's feature, the part past the tile's west edge cut away
    const table = [...(tile?.mesh.lineTable ?? [])];

    expect(table.length).toBeGreaterThan(0);
    expect(table.filter((_, i) => i % 2 === 0).every((f) => f === 1)).toBe(true);
    expect(tile?.mesh.lineRanges[1]).toBe((tile?.mesh.pieces.length ?? 0) / 36);
    expect(tile?.mesh.bounds[0]).toBeGreaterThanOrEqual(4 / 8);
  });

  test('a building of a fill-extrusion layer: its blocks made in the workers', async () => {
    const square: [number, number][] = [
      [1024, 1024],
      [3072, 1024],
      [3072, 3072],
      [1024, 3072],
    ];

    tiles.set('https://t/14/8192/5001.pbf', Uint8Array.from([...polygonLayer('building', [square], 12)]));

    const key = vectorLayer([
      {
        id: 'building-3d',
        type: 'fill-extrusion',
        source: 'planet',
        'source-layer': 'building',
        paint: {
          'fill-extrusion-color': ['interpolate', ['linear'], ['zoom'], 13.5, '#000000', 16.5, '#ff0000'],
          'fill-extrusion-height': ['interpolate', ['linear'], ['zoom'], 14, 0, 15, ['get', 'hauteur']],
          'fill-extrusion-base': 2,
        },
      },
    ]);

    const answer = await ask(vectorWork(key, [14, 8192, 5001]));
    const tile = tileOf(answer);
    // Raised, not filled: its fill ranges empty, its blocks a roof and four walls
    const mesh = tile?.mesh;

    expect([...(mesh?.fillRanges ?? [])]).toEqual([0, 0, 0, 0]);
    expect([...(mesh?.blockRanges ?? [])]).toEqual([0, (2 + 4 * 2) * 3]);
    // Flat: its roof the data does not give (the default)
    expect(mesh?.blocks.length).toBe((4 + 4 * 4) * 40);
  });

  test("a small building's roof generated from its outline: a hipped roof over its walls", async () => {
    // Some 20 by 16 metres at 48° north (0.4 m a tile unit at level 14)
    const house: [number, number][] = [
      [1000, 1000],
      [1050, 1000],
      [1050, 1040],
      [1000, 1040],
    ];
    // Another across the tile's west edge (its source tile's buffer holds all of it)
    const across: [number, number][] = [
      [-20, 2000],
      [30, 2000],
      [30, 2040],
      [-20, 2040],
    ];

    tiles.set('https://t/14/8192/5002.pbf', Uint8Array.from([...polygonLayer('building', [house, across], 9)]));

    const key = vectorLayer(
      [
        {
          id: 'building-3d',
          type: 'fill-extrusion',
          source: 'planet',
          'source-layer': 'building',
          paint: { 'fill-extrusion-height': ['get', 'hauteur'] },
        },
      ],
      'generated',
    );

    const answer = await ask(vectorWork(key, [14, 8192, 5002]));
    const tile = tileOf(answer);

    // More triangles than two flat roofs over their walls (a roof and four walls each: `isard-layers`'s tests say how
    // a roof is built, a cut building's over its whole outline)
    expect(tile?.mesh.blockIndices.length).toBeGreaterThan(2 * (2 + 4 * 2) * 3);
  });

  test('a raised building where 3D buildings stand left out (`covered`), kept where they do not', async () => {
    const house: [number, number][] = [
      [1000, 1000],
      [1050, 1000],
      [1050, 1040],
      [1000, 1040],
    ];

    tiles.set('https://t/14/8192/5002.pbf', Uint8Array.from([...polygonLayer('building', [house], 9)]));

    const key = vectorLayer([
      {
        id: 'building-3d',
        type: 'fill-extrusion',
        source: 'planet',
        'source-layer': 'building',
        paint: { 'fill-extrusion-height': ['get', 'hauteur'] },
      },
    ]);

    const cut = async (covered: number[], restyle = false) =>
      ask(vectorWork(key, [14, 8192, 5002], { covered, restyle }));
    // A box over it (its first point some 0.0054° east of the meridian), one beside it
    const [over, beside] = [await cut([0.004, -85, 0.008, 85]), await cut([0.01, -85, 0.02, 85])];
    const overStyles = await cut([0.004, -85, 0.008, 85], true);

    expect(tileOf(over).features.length).toBe(0);
    expect(tileOf(beside).features.length).toBe(2);
    // Its styles alone left out the same way: they number the same features
    expect(tileOf(overStyles).styles.length).toBe(tileOf(over).styles.length);
  });
});

describe('trees', () => {
  test("a tile's trees over its woods, their numbers for the page; thinned past the maximum", async () => {
    const wood: [number, number][] = [
      [0, 0],
      [2048, 0],
      [2048, 2048],
      [0, 2048],
    ];

    tiles.set('https://t/14/8300/5600.pbf', Uint8Array.from([...polygonLayer('landcover', [wood], 0)]));

    const key = placingLayer([{ id: 'landcover_wood', type: 'fill', source: 'planet', 'source-layer': 'landcover' }]);
    const answer = await ask(place(key, 'trees', [14, 8300, 5600], 100000, [20]));
    const all = placedOf(answer);
    const few = await ask(place(key, 'trees', [14, 8300, 5600], 500, [20]));

    // A quarter of a tile of level 14 at 49° north (some 800 m across): about 40² trees 20 m apart
    expect(all.length / PLACED_NUMBERS).toBeGreaterThan(1400);
    expect(all.length / PLACED_NUMBERS).toBeLessThan(1800);
    // Longitude, latitude in the tile; scale 0.75 to 1.25; heading; rank; kind (a wood of no data: broadleaved)
    const lon = (x: number) => (x / 2 ** 14) * 360 - 180;

    expect(all[0]).toBeGreaterThanOrEqual(lon(8300));
    expect(all[0]).toBeLessThan(lon(8301));
    expect(all[2]).toBeGreaterThanOrEqual(0.75);
    expect(all[2]).toBeLessThan(1.25);
    expect(all[4]).toBeGreaterThanOrEqual(0);
    expect(all[4]).toBeLessThan(1);
    expect(all[5]).toBe(0);
    // Thinned evenly to about the maximum
    const count = placedOf(few).length / PLACED_NUMBERS;

    expect(count).toBeGreaterThan(350);
    expect(count).toBeLessThan(650);
  });

  test('the trees of a tile of a source in another grid, placed from the tile made of its tiles', async () => {
    const whole: [number, number][] = [
      [0, 0],
      [4096, 0],
      [4096, 4096],
      [0, 4096],
    ];
    const wood = Uint8Array.from(polygonLayer('landcover', [whole], 0));

    // Longitudes and latitudes, level 0 alone: its two tiles, west and east, all wood
    tiles.set('https://s/0/0/0.pbf', wood);
    tiles.set('https://s/0/0/1.pbf', wood);

    // The regrid module, loaded from beside the vector tiles module with the first such tile
    tiles.set(
      'https://t/isard_regrid_bg.wasm',
      await Bun.file(new URL('../../src/wasm/isard_regrid_bg.wasm', import.meta.url)).bytes(),
    );
    // Longitudes and latitudes, level 0 alone, as an OGC API - Tiles tileset: its source as `ogcSource` gives it to a
    // style, the services module loaded from the same server
    const json = (value: unknown) => new TextEncoder().encode(JSON.stringify(value));

    tiles.set(
      'https://t/isard_services_bg.wasm',
      await Bun.file(new URL('../../src/wasm/isard_services_bg.wasm', import.meta.url)).bytes(),
    );
    setServicesUrl('https://t/isard_services_bg.wasm');
    tiles.set(
      'https://s/tiles/WorldCRS84Quad',
      json({
        dataType: 'vector',
        tileMatrixSetURI: 'http://www.opengis.net/def/tilematrixset/OGC/1.0/WorldCRS84Quad',
        links: [
          {
            rel: 'http://www.opengis.net/def/rel/ogc/1.0/tiling-scheme',
            href: 'https://s/tileMatrixSets/WorldCRS84Quad',
          },
          {
            rel: 'item',
            type: 'application/vnd.mapbox-vector-tile',
            href: 'https://s/{tileMatrix}/{tileRow}/{tileCol}.pbf',
            templated: true,
          },
        ],
      }),
    );
    tiles.set(
      'https://s/tileMatrixSets/WorldCRS84Quad',
      json({
        id: 'WorldCRS84Quad',
        crs: 'http://www.opengis.net/def/crs/OGC/1.3/CRS84',
        tileMatrices: [{ id: '0', cellSize: 180 / 256, pointOfOrigin: [-180, 90], matrixWidth: 2, matrixHeight: 1 }],
      }),
    );

    const source = await ogcSource('https://s/tiles/WorldCRS84Quad');
    const woods: StyleLayer = { id: 'wood', type: 'fill', source: 'planet', 'source-layer': 'landcover' };
    const key = placingLayer([woods], source.tiles[0]);

    // Mercator tile 1/1/0, the north-east quarter of the world, trees 1000 km apart
    const answer = await ask(place(key, 'trees', [1, 1, 0], 1000, [1e6]));
    const found = placedOf(answer);

    expect(found.length / PLACED_NUMBERS).toBeGreaterThan(10);
    expect(found[0]).toBeGreaterThanOrEqual(0);
    expect(server.mock.calls.map(([url]) => url)).toContain('https://t/isard_regrid_bg.wasm');
  });
});

describe('downloads', () => {
  /** The requests the server was sent for `url`: their options */
  const requestsOf = (url: string) => server.mock.calls.filter(([u]) => u === url).map(([, init]) => init);
  const fill = [{ id: 'a', type: 'fill', source: 'plan', 'source-layer': 'bati_surf' }] satisfies StyleLayer[];
  const square = () =>
    Uint8Array.from(
      polygonLayer(
        'bati_surf',
        [
          [
            [0, 0],
            [8, 0],
            [8, 8],
          ],
        ],
        1,
      ),
    );
  const rules = (headers: [string, Record<string, string>][], origins?: string[]) =>
    send({ type: 'requests', rules: { headers, origins, channel: undefined } });
  /** The promises waiting on the server or the module settled, without waiting on a timer */
  const settle = async () => {
    for (let i = 0; i < 50; i += 1) await Promise.resolve();
  };
  const answerOf = (id: number) => posted.find((m) => m.id === id);

  afterAll(() => rules([]));
  afterEach(() => {
    jest.useRealTimers();
  });

  test("a tile downloaded by the module through the worker's fetch: its priority, the rules' headers, abortable", async () => {
    tiles.set('https://t/3/1/1.pbf', square());
    rules([['https://t/', { Authorization: 'Bearer token' }]]);

    const key = vectorLayer(fill);

    expect(await ask(vectorWork(key, [3, 1, 1], { priority: 'high' }))).toMatchObject(PREPARED);

    const [init] = requestsOf('https://t/3/1/1.pbf');

    expect(requestsOf('https://t/3/1/1.pbf')).toHaveLength(1);
    expect(Reflect.get(init ?? {}, 'priority')).toBe('high');
    expect(new Headers(init?.headers).get('Authorization')).toBe('Bearer token');
    expect(init?.signal).toBeInstanceOf(AbortSignal);
  });

  test('an error status asked again twice, 400 then 800 ms apart; a tile there by then is read', async () => {
    jest.useFakeTimers();
    tiles.set('https://t/3/1/2.pbf', 503);

    const key = vectorLayer(fill);
    const { id, run } = start(vectorWork(key, [3, 1, 2]));

    await settle();
    expect(requestsOf('https://t/3/1/2.pbf')).toHaveLength(1);
    jest.advanceTimersByTime(399);
    await settle();
    expect(requestsOf('https://t/3/1/2.pbf')).toHaveLength(1);
    jest.advanceTimersByTime(1);
    await settle();
    expect(requestsOf('https://t/3/1/2.pbf')).toHaveLength(2);
    tiles.set('https://t/3/1/2.pbf', square());
    jest.advanceTimersByTime(800);
    await run;
    expect(requestsOf('https://t/3/1/2.pbf')).toHaveLength(3);
    expect(answerOf(id)).toMatchObject(PREPARED);
  });

  test('an error status three times: the tile fails with it, and is asked again the next time', async () => {
    jest.useFakeTimers();
    tiles.set('https://t/3/2/2.pbf', 500);

    const key = vectorLayer(fill);
    const { id, run } = start(vectorWork(key, [3, 2, 2]));

    await settle();
    jest.advanceTimersByTime(400);
    await settle();
    jest.advanceTimersByTime(800);
    await run;
    expect(answerOf(id)).toMatchObject({
      type: 'error',
      id,
      error: expect.stringContaining('https://t/3/2/2.pbf: HTTP 500'),
    });
    expect(requestsOf('https://t/3/2/2.pbf')).toHaveLength(3);
    tiles.set('https://t/3/2/2.pbf', square());
    expect(await ask(vectorWork(key, [3, 2, 2]))).toMatchObject(PREPARED);
  });

  test('a 410 is no tile there, as a 404, never asked again', async () => {
    tiles.set('https://t/3/2/3.pbf', 410);

    const key = vectorLayer(fill);

    // No tile there: the layer's tile prepared without features, not an error
    expect(await ask(vectorWork(key, [3, 2, 3]))).toMatchObject(PREPARED);
    expect(requestsOf('https://t/3/2/3.pbf')).toHaveLength(1);
  });

  test('a server that does not answer in 10 s: the tile fails as timed out, not asked again by the worker', async () => {
    jest.useFakeTimers();
    tiles.set('https://t/3/3/2.pbf', 'hang');

    const key = vectorLayer(fill);
    const { id, run } = start(vectorWork(key, [3, 3, 2]));

    await settle();
    jest.advanceTimersByTime(9_999);
    await settle();
    expect(answerOf(id)).toBeUndefined();
    jest.advanceTimersByTime(1);
    await run;
    expect(answerOf(id)).toMatchObject({
      type: 'error',
      id,
      error: expect.stringContaining('https://t/3/3/2.pbf: timed out'),
    });
    expect(requestsOf('https://t/3/3/2.pbf')).toHaveLength(1);
  });

  test('the tiles of one source tile come one by one: each task takes a turn of the event loop once it is there', async () => {
    tiles.set('https://t/14/16/16.pbf', square());

    const key = vectorLayer(fill);
    // The messages of the channels the tasks open, counted: each is a turn of the event loop
    const turns = { given: 0 };
    const restoreChannel = setGlobals({
      MessageChannel: class extends MessageChannel {
        constructor() {
          super();
          this.port1.addEventListener('message', () => {
            turns.given += 1;
          });
        }
      },
    });
    // Four tiles cut from the same source tile, asked together: one download
    const four = [0, 1, 2, 3].map((i) => start(vectorWork(key, [15, 32 + (i % 2), 32 + (i >> 1)], { deepest: 18 })));
    const turnOf = await Promise.all(four.map(({ run }) => run.then(() => turns.given)));

    restoreChannel();
    expect(requestsOf('https://t/14/16/16.pbf')).toHaveLength(1);
    // Each reply left in the turn of its own task, before the next one ran
    expect(turnOf).toEqual([1, 2, 3, 4]);
  });

  test('a job aborted aborts its download, but not one another job still waits on', async () => {
    tiles.set('https://t/9/1/1.pbf', 'hang');
    tiles.set('https://t/9/1/2.pbf', 'hang');

    const key = vectorLayer(fill);
    const alone = start(vectorWork(key, [9, 1, 1]));
    const first = start(vectorWork(key, [9, 1, 2]));
    const second = start(vectorWork(key, [9, 1, 2]));

    await settle();
    send({ type: 'cancel', id: alone.id });
    send({ type: 'cancel', id: first.id });
    await alone.run;
    expect(requestsOf('https://t/9/1/1.pbf')[0]?.signal?.aborted).toBe(true);
    expect(requestsOf('https://t/9/1/2.pbf')[0]?.signal?.aborted).toBe(false);
    send({ type: 'cancel', id: second.id });
    await Promise.all([first.run, second.run]);
    expect(requestsOf('https://t/9/1/2.pbf')[0]?.signal?.aborted).toBe(true);
  });

  test('a trap of the module during a download: its task failed, the other tiles read, the tile asked again', async () => {
    // A server that stays silent once aborted: in a browser the aborted fetch rejects, and wasm-bindgen refuses to call
    // the former instance back, an unhandled rejection the module's listener drops; Bun's tests fail on any
    tiles.set('https://t/9/2/1.pbf', 'stall');
    tiles.set('https://t/9/2/2.pbf', square());
    tiles.set('https://t/9/2/3.pbf', square());

    const key = vectorLayer(fill);

    expect(await ask(vectorWork(key, [9, 2, 3]))).toMatchObject(PREPARED);

    const pending = start(vectorWork(key, [9, 2, 1]));

    await settle();

    const warn = spyOn(console, 'warn').mockImplementation(() => undefined);

    await overwriteMemory();
    expect(recoverFromTrap(nextAllocation())).toBe(true);
    warn.mockRestore();
    await pending.run;
    expect(answerOf(pending.id)).toMatchObject({
      type: 'error',
      id: pending.id,
      error: expect.stringContaining('trapped'),
    });
    // Its request was the former instance's: left to end, its answer dropped
    expect(await ask(vectorWork(key, [9, 2, 2]))).toMatchObject(PREPARED);
    tiles.set('https://t/9/2/1.pbf', square());
    expect(await ask(vectorWork(key, [9, 2, 1]))).toMatchObject(PREPARED);
    expect(requestsOf('https://t/9/2/1.pbf')).toHaveLength(2);
  });

  test('a trap nobody caught (after the download, as the tile is cut): the worker recovers and goes on, its task failed', async () => {
    // In a worker a trap after the download is an exception nobody catches (wasm-bindgen resumes the task's future in
    // a microtask of its own): the worker's `error` event, which the page would take for the worker's failure. Bun
    // fails a test on such an exception, so the event is sent here with a real trap of the module
    tiles.set('https://t/9/3/1.pbf', 'stall');
    tiles.set('https://t/9/3/2.pbf', square());

    const key = vectorLayer(fill);
    const pending = start(vectorWork(key, [9, 3, 1]));

    await settle();

    const warn = spyOn(console, 'warn').mockImplementation(() => undefined);

    await overwriteMemory();

    const uncaught = new ErrorEvent('error', { error: nextAllocation(), cancelable: true });

    dispatchEvent(uncaught);
    // Dealt with in the worker: the page is not told its worker failed
    expect(uncaught.defaultPrevented).toBe(true);
    warn.mockRestore();
    expect(await pending.run).toMatchObject({
      type: 'error',
      id: pending.id,
      aborted: false,
      error: expect.stringContaining('trapped'),
    });
    expect(await ask(vectorWork(key, [9, 3, 2]))).toMatchObject(PREPARED);

    // Any other exception nobody caught is not the module's: left to reach the page
    const other = new ErrorEvent('error', { error: new Error('a bug elsewhere'), cancelable: true });

    dispatchEvent(other);
    expect(other.defaultPrevented).toBe(false);
  });

  test('outside the allowed origins: never asked, no tile there', async () => {
    tiles.set('https://t/3/3/3.pbf', square());
    rules([], ['https://elsewhere.example']);

    // The refusal reported by the rules, once
    const warn = spyOn(console, 'warn').mockImplementation(() => undefined);
    const key = vectorLayer(fill);
    const answer = await ask(vectorWork(key, [3, 3, 3]));
    const reported = warn.mock.calls.length;

    rules([]);
    warn.mockRestore();
    // No tile there: the layer's tile prepared without features, not an error
    expect(answer).toMatchObject(PREPARED);
    expect(requestsOf('https://t/3/3/3.pbf')).toHaveLength(0);
    expect(reported).toBe(1);
  });

  test('a tile asked again as its download is aborted: the new download shared, then aborted with its last job', async () => {
    tiles.set('https://t/9/1/3.pbf', 'hang');

    const key = vectorLayer(fill);
    const aborted = () => requestsOf('https://t/9/1/3.pbf').map((init) => init?.signal?.aborted);
    // Whole turns of the event loop, which a task takes before it downloads
    const turns = async () => {
      for (let i = 0; i < 10; i += 1) await new Promise((resolve) => setTimeout(resolve, 0));
    };
    // The first download, once aborted, ends when the test says: a browser's ends a while after
    const firstDownload = Promise.withResolvers<Response>();

    server.mockImplementationOnce(() => firstDownload.promise);

    const first = start(vectorWork(key, [9, 1, 3]));

    await turns();
    send({ type: 'cancel', id: first.id });
    await turns();
    expect(aborted()).toEqual([true]);

    const second = start(vectorWork(key, [9, 1, 3]));

    await turns();
    firstDownload.reject(new DOMException('aborted', 'AbortError'));
    await turns();

    const third = start(vectorWork(key, [9, 1, 3]));

    await turns();
    expect(aborted()).toEqual([true, false]);
    send({ type: 'cancel', id: second.id });
    send({ type: 'cancel', id: third.id });
    await Promise.all([first.run, second.run, third.run]);
    expect(aborted()).toEqual([true, true]);
  });
});

describe('cache', () => {
  test("each worker keeps its share of the pool's decoded tiles, in bytes", () => {
    const mb = 2 ** 20;

    expect(keptShare(1)).toBe(192 * mb);
    expect(keptShare(4)).toBe(48 * mb);
    expect(keptShare(16)).toBe(16 * mb);
    // A lower quality keeps fewer of them (`QualitySettings.cachedMegabytes`)
    expect(keptShare(2, 64)).toBe(32 * mb);
    expect(keptShare(1, 32)).toBe(32 * mb);
  });
});

describe("the map's other layers", () => {
  test('where the modules are loads nothing by itself', () => {
    expect(requestsAfterModules).toBe(0);
  });

  test("a NITF image's tile: the NITF module loaded from beside the vector tiles module, the picture of the tile", async () => {
    const file = async (path: string) => new Uint8Array(await Bun.file(new URL(path, import.meta.url)).arrayBuffer());

    tiles.set('https://t/isard_nitf_bg.wasm', await file('../../src/wasm/isard_nitf_bg.wasm'));
    tiles.set('https://f/rgb.ntf', await file('../../../../tests/fixtures/nitf/rgb.ntf'));

    const answer = await ask({ task: 'nitfTile', url: 'nitf://https://f/rgb.ntf/0/0/0/0', priority: 'auto' });

    expect(server.mock.calls.map(([url]) => url)).toContain('https://t/isard_nitf_bg.wasm');
    // A BMP (`graphic-engine`'s `formats::bmp`)
    expect(answer.type === 'result' && answer.task === 'nitfTile' && [...(answer.attached ?? []).slice(0, 2)]).toEqual([
      0x42, 0x4d,
    ]);

    // A file that cannot be read: the error answered, for the page to say (`reportingFirstFailure`)
    expect(await ask({ task: 'nitfTile', url: 'nitf://https://f/none.ntf/0/0/0/0', priority: 'auto' })).toMatchObject({
      error: expect.stringContaining('none.ntf'),
    });
  });
});

describe('lamps', () => {
  test('along the streets, every other one on the other side, none along a path; thinned past the maximum', async () => {
    // A layer of lines, each of a class: the keys and values shared, a feature's tags pointing at them
    const lines = (name: string, features: [cls: string, from: [number, number], to: [number, number]][]) => {
      const classes = [...new Set(features.map(([c]) => c))];
      const encoded = features.flatMap(([c, [x0, y0], [x1, y1]]) => {
        const geometry = [
          ...command(1, 1),
          ...varint(zigzag(x0)),
          ...varint(zigzag(y0)),
          ...command(2, 1),
          ...varint(zigzag(x1 - x0)),
          ...varint(zigzag(y1 - y0)),
        ];

        return bytes(2, [...bytes(2, [0, classes.indexOf(c)]), ...uint(3, 2), ...bytes(4, geometry)]);
      });

      // The keys and values before the features, as the decoder reads them
      return bytes(3, [
        ...string(1, name),
        ...string(3, 'class'),
        ...classes.flatMap((c) => bytes(4, string(1, c))),
        ...encoded,
        ...uint(5, 4096),
      ]);
    };

    tiles.set(
      'https://t/14/8301/5600.pbf',
      Uint8Array.from(
        lines('transportation', [
          ['minor', [100, 2048], [4000, 2048]],
          ['path', [100, 1000], [4000, 1000]],
        ]),
      ),
    );

    const key = placingLayer([{ id: 'road_minor', type: 'line', source: 'planet', 'source-layer': 'transportation' }]);
    const answer = await ask(place(key, 'lamps', [14, 8301, 5600], 100000, [30]));
    const lamps = placedOf(answer);

    const lat = (i: number) => lamps[i * PLACED_NUMBERS + 1] ?? 0;
    // A street across most of a tile of level 14 at 49° north (some 1.5 km): about 50 lamps 30 m apart
    const count = lamps.length / PLACED_NUMBERS;

    expect(count).toBeGreaterThan(45);
    expect(count).toBeLessThan(60);
    // On both sides of the street, a lamp north of it then south
    expect(Math.sign(lat(0) - lat(1))).toBe(-Math.sign(lat(1) - lat(2)));

    const few = await ask(place(key, 'lamps', [14, 8301, 5600], 20, [30]));

    expect(placedOf(few).length / PLACED_NUMBERS).toBeLessThan(40);
  });
});

describe('street furniture', () => {
  /** A layer of features of tile `name`: their type (1 point, 2 line), their tags, their points */
  const layer = (
    name: string,
    features: { type: 1 | 2; tags: Record<string, string>; points: [number, number][] }[],
  ) => {
    const keys = [...new Set(features.flatMap((f) => Object.keys(f.tags)))];
    const values = [...new Set(features.flatMap((f) => Object.values(f.tags)))];
    const encoded = features.flatMap(({ type, tags, points }) => {
      const [[x0, y0] = [0, 0], ...rest] = points;
      const moves = rest.flatMap(([x, y], i) => {
        const [px, py] = i === 0 ? [x0, y0] : (rest[i - 1] ?? [0, 0]);

        return [...varint(zigzag(x - px)), ...varint(zigzag(y - py))];
      });
      const geometry = [
        ...command(1, 1),
        ...varint(zigzag(x0)),
        ...varint(zigzag(y0)),
        ...(rest.length > 0 ? [...command(2, rest.length), ...moves] : []),
      ];
      const pairs = Object.entries(tags).flatMap(([k, v]) => [keys.indexOf(k), values.indexOf(v)]);

      return bytes(2, [...bytes(2, pairs), ...uint(3, type), ...bytes(4, geometry)]);
    });

    return bytes(3, [
      ...string(1, name),
      ...keys.flatMap((k) => string(3, k)),
      ...values.flatMap((v) => bytes(4, string(1, v))),
      ...encoded,
      ...uint(5, 4096),
    ]);
  };

  test('the points of interest of the street facing it, benches along a pedestrian street; none from a café', async () => {
    tiles.set(
      'https://t/14/8302/5600.pbf',
      Uint8Array.from([
        ...layer('transportation', [
          {
            type: 2,
            tags: { class: 'minor' },
            points: [
              [100, 2048],
              [4000, 2048],
            ],
          },
          {
            type: 2,
            tags: { class: 'path', subclass: 'pedestrian' },
            points: [
              [100, 1000],
              [4000, 1000],
            ],
          },
          // A footway through no park: no bench
          {
            type: 2,
            tags: { class: 'path', subclass: 'footway' },
            points: [
              [100, 3000],
              [4000, 3000],
            ],
          },
        ]),
        ...layer('poi', [
          // North of the street, south of it, and a café
          { type: 1, tags: { class: 'bus', subclass: 'bus_stop' }, points: [[2000, 2000]] },
          { type: 1, tags: { class: 'waste_basket', subclass: 'waste_basket' }, points: [[1000, 2100]] },
          { type: 1, tags: { class: 'cafe', subclass: 'cafe' }, points: [[3000, 2000]] },
        ]),
      ]),
    );

    const key = placingLayer([{ id: 'road', type: 'line', source: 'planet', 'source-layer': 'transportation' }]);
    const answer = await ask(place(key, 'furniture', [14, 8302, 5600], 100000));
    const found = placedOf(answer);

    const of = (kind: string) =>
      Array.from({ length: found.length / PLACED_NUMBERS }, (_, i) => found.subarray(i * 6, i * 6 + 6)).filter(
        (t) => t[5] === FURNITURE.indexOf(kind),
      );
    const [shelter] = of('shelter');
    const [bin] = of('bin');
    const benches = of('bench');

    // The shelter faces the street south of it, the basket the street north of it
    expect(shelter?.[3]).toBeCloseTo(180);
    expect(bin?.[3]).toBeCloseTo(0);
    expect(of('shelter').length + of('bin').length).toBe(2);
    // About 1.5 km of pedestrian street, a bench every 24 metres, every other one on its other side
    expect(benches.length).toBeGreaterThan(50);
    expect(benches.length).toBeLessThan(75);
    expect(Math.sign((benches[0]?.[1] ?? 0) - (benches[1]?.[1] ?? 0))).toBe(
      -Math.sign((benches[1]?.[1] ?? 0) - (benches[2]?.[1] ?? 0)),
    );
  });
});

/** The vector basemap worker, driven through its messages: a recording Canvas 2D, vector tiles written by hand */
import { afterAll, afterEach, beforeEach, describe, expect, jest, mock, spyOn, test } from 'bun:test';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { clipLine, clipRing } from '../../src/cartography/clip.ts';
import { roofsOf } from '../../src/cartography/worker/labels.ts';
import { FURNITURE, PLACED_NUMBERS } from '../../src/city/placed.ts';
import type { RoofMode } from '../../src/city/roofs.ts';
import { scatter } from '../../src/city/worker/trees.ts';
import { besideLine, lineAnchors, lineBetween, mergeLines } from '../../src/decoding/basemap/lines.ts';
import { recoverFromTrap } from '../../src/decoding/basemap/module.ts';
import type { BasemapRequest, BasemapResponse, BasemapWork, TileVectors } from '../../src/decoding/basemap/protocol.ts';
import { cacheShare, image } from '../../src/decoding/basemap/tiles.ts';
import type { StyleLayer } from '../../src/style/vectorstyle.ts';
import { readVectorTile, vectorTilesMemory } from '../../src/wasm/isard_vector_tiles.js';
import { setGlobals } from '../shared/fakes.ts';
import { unpacked } from '../shared/packed-tile.ts';
import { type TaskFlags, taskInput } from '../shared/vector-tile-task.ts';

/** A worker's prepared tile read back into its arrays, with its patterns */
const tileOf = ({ packed, patterns }: TileVectors) => ({ ...unpacked(packed), patterns });

// ── A vector tile writer (protobuf) ──

const varint = (value: number): number[] => {
  let v = value;
  const out: number[] = [];

  do {
    const b = v & 0x7f;

    v = Math.floor(v / 128);
    out.push(v > 0 ? b | 0x80 : b);
  } while (v > 0);

  return out;
};
const zigzag = (n: number) => (n < 0 ? -2 * n - 1 : 2 * n);
const tag = (field: number, wire: number) => varint((field << 3) | wire);
const bytes = (field: number, data: number[]) => [...tag(field, 2), ...varint(data.length), ...data];
const string = (field: number, s: string) => bytes(field, [...new TextEncoder().encode(s)]);
const uint = (field: number, v: number) => [...tag(field, 0), ...varint(v)];
const command = (id: number, count: number) => varint((count << 3) | id);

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

// ── A recording canvas ──

type Op = [name: string, value: unknown[]];

class FakeCanvas {
  static all: FakeCanvas[] = [];
  ops: Op[] = [];
  transferred = 0;
  constructor(
    readonly width: number,
    readonly height: number,
  ) {
    FakeCanvas.all.push(this);
  }
  getContext() {
    const ops = this.ops;

    return new Proxy(
      {},
      {
        get: (_, name: string) => {
          if (name === 'getImageData') return () => ({ data: new Uint8ClampedArray(4), imageData: true });
          if (name === 'createPattern') return () => ({ setTransform() {} });

          return (...args: unknown[]) => ops.push([name, args]);
        },
        set: (_, name: string, value: unknown) => {
          ops.push([`=${name}`, [value]]);

          return true;
        },
      },
    );
  }
  transferToImageBitmap() {
    this.transferred += 1;

    return { transferred: true, close() {} };
  }
}

/** A tile's bytes, a status, `hang`: a server that never answers, until the request is aborted, or `stall`: one that
 * never answers at all */
const tiles = new Map<string, Uint8Array<ArrayBuffer> | number | 'hang' | 'stall'>();
const posted: BasemapResponse[] = [];
const bitmaps: { source: unknown; options: unknown }[] = [];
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
const restore = setGlobals({
  OffscreenCanvas: FakeCanvas,
  fetch: server,
  createImageBitmap: async (source: unknown, options?: unknown) => {
    bitmaps.push({ source, options });

    return { width: 256, height: 256, close() {} };
  },
  postMessage: (message: BasemapResponse) => posted.push(message),
  ImageData: class {
    constructor(
      readonly data: Uint8ClampedArray,
      readonly width: number,
      readonly height: number,
    ) {}
  },
});
afterAll(restore);

// The worker's entry, once the globals it uses are there: its `onmessage`
await import('../../src/workers/basemap.worker.ts');
const onmessage = (globalThis as unknown as { onmessage: (e: { data: BasemapRequest }) => Promise<void> }).onmessage;

// The vector tiles module the build made (scripts/build/build.ts), served as the page would: the worker reads its tiles
// with it
tiles.set(
  'https://t/isard_vector_tiles_bg.wasm',
  new Uint8Array(await Bun.file(new URL('../../src/wasm/isard_vector_tiles_bg.wasm', import.meta.url)).arrayBuffer()),
);
await onmessage({ data: { type: 'vectorTilesModule', url: 'https://t/isard_vector_tiles_bg.wasm' } });

beforeEach(() => {
  posted.length = 0;
  bitmaps.length = 0;
  FakeCanvas.all = [];
});

let keys = 0;
/** A renderer of these layers, its key */
const renderer = async (layers: StyleLayer[], rasters = {}): Promise<string> => {
  const key = `k${keys++}`;

  await onmessage({
    data: { type: 'init', key, tiles: 'https://t/{z}/{x}/{y}.pbf', maxzoom: 14, layers, rasters, workers: 2 },
  });

  return key;
};

let taskStyles = 0;
/** A vector layer's style as its engine broadcasts it to the workers (`vectorStyle`, written by `TaskStyle::to_json`),
 * its key */
const vectorLayer = async (layers: StyleLayer[], roofs: RoofMode = 'data'): Promise<string> => {
  const key = `t${taskStyles++}`;
  const json = JSON.stringify({ tiles: 'https://t/{z}/{x}/{y}.pbf', maxzoom: 14, roofs, layers });

  await onmessage({ data: { type: 'vectorStyle', key, version: 1, style: new TextEncoder().encode(json) } });

  return key;
};

/** The task of vector tile `tile` of layer `key`, as the engine starts it; `styles`: its styles alone */
const vectorWork = (
  key: string,
  tile: number[],
  { covered, ...flags }: TaskFlags & { covered?: number[] } = {},
): BasemapWork => ({
  type: 'vectors',
  key,
  input: taskInput(1, tile, flags),
  ...(covered && { covered }),
});

let ids = 0;
const ask = async (work: BasemapWork): Promise<BasemapResponse> => {
  const id = ++ids;

  await onmessage({ data: { ...work, id } as BasemapRequest });

  const answer = posted.find((m) => m.id === id);

  if (!answer) throw new Error('no answer');

  return answer;
};

/**
 * The placed objects' characterization (slice 18), recorded on the TypeScript jobs before their Rust port reads the
 * same file: per case, its tile's bytes, its style layers, its work and the numbers found (`PLACED_NUMBERS` each).
 * `UPDATE=1` writes it again.
 */
const PLACED_FIXTURE = new URL('../../../../tests/fixtures/placed.json', import.meta.url);
const placedRecorded: Record<string, unknown> = existsSync(PLACED_FIXTURE)
  ? JSON.parse(readFileSync(PLACED_FIXTURE, 'utf8'))
  : {};
const placedFound: Record<string, unknown> = {};

const characterize = (name: string, url: string, layers: StyleLayer[], work: object, numbers: Float64Array) => {
  const tile = tiles.get(url);
  const found = {
    tile: tile instanceof Uint8Array ? Buffer.from(tile).toString('base64') : null,
    layers,
    work,
    numbers: Array.from(numbers, (n) => Number(n.toPrecision(12))),
  };

  placedFound[name] = found;
  if (!process.env.UPDATE) expect(found).toEqual(placedRecorded[name] as typeof found);
};

afterAll(() => {
  if (process.env.UPDATE) writeFileSync(PLACED_FIXTURE, `${JSON.stringify(placedFound)}\n`);
});

/** The values a canvas property was given, in order */
const sets = (canvas: FakeCanvas | undefined, name: string) =>
  (canvas?.ops ?? []).filter(([n]) => n === `=${name}`).map(([, [v]]) => v);

describe('render', () => {
  test('a line with a gap is one wide line (casing); a tile without background is read back unpremultiplied', async () => {
    tiles.set(
      'https://t/4/1/1.pbf',
      Uint8Array.from(
        layer('roads', 2, [
          [0, 0],
          [100, 100],
        ]),
      ),
    );

    const key = await renderer([
      {
        id: 'road',
        type: 'line',
        source: 'osm',
        'source-layer': 'roads',
        paint: { 'line-width': 2, 'line-gap-width': 4, 'line-color': '#f00' },
      },
    ]);
    const answer = await ask({ type: 'render', key, z: 5, x: 2, y: 2, size: 512 });

    expect('image' in answer).toBe(true);

    const canvas = FakeCanvas.all[0];

    // (gap + 2 × width) CSS pixels, 2 canvas pixels each at 512 px
    expect(sets(canvas, 'lineWidth')).toEqual([16]);
    expect(canvas?.ops.some(([n]) => n === 'stroke')).toBe(true);
    expect(canvas?.transferred).toBe(0);
    expect(bitmaps.at(-1)).toEqual({
      source: expect.objectContaining({ imageData: true }),
      options: { premultiplyAlpha: 'none' },
    });
  });

  test('an opaque background: the canvas is moved out as it is, and reused by the next tile', async () => {
    tiles.set(
      'https://t/4/3/3.pbf',
      Uint8Array.from(
        layer('roads', 2, [
          [0, 0],
          [100, 100],
        ]),
      ),
    );

    const key = await renderer([{ id: 'bg', type: 'background', paint: { 'background-color': '#fff' } }]);

    await ask({ type: 'render', key, z: 5, x: 6, y: 6, size: 1024 });
    expect(FakeCanvas.all.length).toBe(1);
    expect(FakeCanvas.all[0]?.transferred).toBe(1);
    expect(bitmaps).toEqual([]);
    await ask({ type: 'render', key, z: 5, x: 7, y: 6, size: 1024 });
    expect(FakeCanvas.all.length).toBe(1);
    expect(FakeCanvas.all[0]?.transferred).toBe(2);

    // A background of partial opacity is no opaque tile
    const faint = await renderer([
      { id: 'bg', type: 'background', paint: { 'background-color': '#fff', 'background-opacity': 0.5 } },
    ]);

    await ask({ type: 'render', key: faint, z: 5, x: 6, y: 7, size: 1024 });
    expect(FakeCanvas.all[0]?.transferred).toBe(2);
    expect(bitmaps.length).toBe(1);
  });

  test('a missing vector tile with nothing else drawn: no image', async () => {
    tiles.set('https://t/4/5/5.pbf', 404);

    const key = await renderer([{ id: 'road', type: 'line', source: 'osm', 'source-layer': 'roads' }]);

    expect(await ask({ type: 'render', key, z: 5, x: 10, y: 10, size: 256 })).toEqual({ id: ids, missing: true });
  });

  test("a style's raster layer is drawn under the others, with its opacity, from the source tile covering it", async () => {
    tiles.set('https://t/4/6/6.pbf', 404);
    tiles.set('https://r/5/12/12.png', Uint8Array.of(1));

    const key = await renderer([{ id: 'relief', type: 'raster', source: 'relief', paint: { 'raster-opacity': 0.5 } }], {
      relief: { tiles: 'https://r/{z}/{x}/{y}.png', maxzoom: 10, tileSize: 256 },
    });
    const answer = await ask({ type: 'render', key, z: 5, x: 12, y: 12, size: 128 });

    expect('image' in answer).toBe(true);

    const canvas = FakeCanvas.all[0];

    expect(sets(canvas, 'globalAlpha')).toEqual([1, 0.5, 1]);

    const draw = canvas?.ops.find(([n]) => n === 'drawImage');

    expect(draw?.[1].slice(1)).toEqual([0, 0, 256, 256, 0, 0, 128, 128]);
  });
});

describe('labels', () => {
  test('a text over its icon (a road shield) is listed with its icon; other labels without', async () => {
    tiles.set(
      'https://t/6/1/1.pbf',
      Uint8Array.from([...layer('places', 1, [[100, 200]], 'Paris'), ...layer('shields', 1, [[300, 300]], 'A6')]),
    );

    const key = await renderer([
      {
        id: 'place',
        type: 'symbol',
        source: 'osm',
        'source-layer': 'places',
        layout: { 'text-field': '{name}' },
        paint: { 'text-halo-width': 1 },
      },
      {
        id: 'shield',
        type: 'symbol',
        source: 'osm',
        'source-layer': 'shields',
        layout: {
          'text-field': '{name}',
          'icon-image': 'road_{name}',
          'icon-size': ['interpolate', ['linear'], ['zoom'], 5, 1, 7, 2],
          'icon-text-fit': 'both',
          'icon-text-fit-padding': [2, 4],
          'icon-allow-overlap': true,
          'text-optional': true,
        },
        paint: { 'icon-opacity': 0.5 },
      },
    ]);
    const answer = await ask({ type: 'labels', key, z: 6, x: 1, y: 1 });
    const labels = 'labels' in answer ? answer.labels : [];

    expect(labels.map((l) => l.text)).toEqual(['Paris', 'A6']);
    expect(labels[0]?.haloWidth).toBe(1);
    expect(labels[0]?.icon).toBeUndefined();
    expect(labels[1]?.textOptional).toBe(true);
    expect(labels[1]?.icon).toEqual({
      image: 'road_A6',
      // Zoom stops for the engine
      size: [
        [5, 1],
        [6, 1.5],
        [7, 2],
      ],
      anchor: 'center',
      offset: [0, 0],
      rotate: 0,
      alignment: 'viewport',
      overlap: 'allow',
      optional: false,
      fit: 'both',
      padding: [2, 4, 2, 4],
      color: '#000',
      opacity: 0.5,
    });
  });

  test('icons alone along lines every symbol-spacing, with the direction of the line; placements by zoom', async () => {
    // A line across the tile, left to right, 4096 units long: a tile is 512 CSS pixels across
    tiles.set(
      'https://t/6/2/2.pbf',
      Uint8Array.from([
        ...layer('roads', 2, [
          [0, 2048],
          [4095, 2048],
        ]),
        ...layer(
          'names',
          2,
          [
            [0, 1000],
            [4000, 1000],
          ],
          'N7',
        ),
      ]),
    );

    const key = await renderer([
      {
        id: 'oneway',
        type: 'symbol',
        source: 'osm',
        'source-layer': 'roads',
        layout: { 'icon-image': 'arrow', 'symbol-placement': 'line', 'symbol-spacing': 128 },
      },
      {
        id: 'number',
        type: 'symbol',
        source: 'osm',
        'source-layer': 'names',
        layout: {
          'text-field': '{name}',
          'icon-image': 'shield',
          'symbol-placement': ['step', ['zoom'], 'point', 6, 'line'],
          'text-rotation-alignment': 'viewport',
          'icon-rotation-alignment': 'viewport',
        },
      },
    ]);
    const answer = await ask({ type: 'labels', key, z: 6, x: 2, y: 2 });
    const labels = 'labels' in answer ? answer.labels : [];
    const arrows = labels.filter((l) => l.icon?.image === 'arrow');

    // Every 128 px of a 512 px line, the first 64 px in
    expect(arrows.length).toBe(4);
    expect(arrows.every((a) => a.text === '' && a.icon?.alignment === 'map' && (a.along?.[0] ?? 0) > 0)).toBe(true);

    const [l0 = 0, l1 = 0, l2 = 0] = arrows.map((a) => a.lon);

    expect(l1 - l0).toBeCloseTo(l2 - l1, 9);

    // The number at the middle of its line, horizontal: a direction for its icon only
    const number = labels.find((l) => l.text === 'N7');

    expect(number?.along).toBeDefined();
    expect(number?.textAlong).toBeUndefined();
    expect(number?.icon?.alignment).toBe('viewport');
  });

  test('a street cut at its crossings is labelled every symbol-spacing along the whole street, not once per piece', async () => {
    // Rue de Rivoli across the tile in four pieces of 1,024 units (128 CSS pixels), as a tile cuts a street at each
    // crossing; the default spacing is 250 pixels (2,000 units)
    const rivoli: [number, number][][] = [
      [
        [0, 2048],
        [1024, 2048],
      ],
      [
        [1024, 2048],
        [2048, 2048],
      ],
      [
        [2048, 2048],
        [3072, 2048],
      ],
      [
        [3072, 2048],
        [4095, 2048],
      ],
    ];

    tiles.set('https://t/6/3/3.pbf', Uint8Array.from(featuresLayer('streets', 2, rivoli, 'Rue de Rivoli')));

    const key = await renderer([
      {
        id: 'street',
        type: 'symbol',
        source: 'osm',
        'source-layer': 'streets',
        layout: { 'text-field': '{name}', 'symbol-placement': 'line' },
      },
    ]);
    const answer = await ask({ type: 'labels', key, z: 6, x: 3, y: 3 });
    const labels = 'labels' in answer ? answer.labels : [];
    const [first, second] = labels;

    // 1,000 units in, then 2,000 further: two labels where each piece alone gave one, four in all
    expect(labels.length).toBe(2);
    expect(labels.every((l) => l.text === 'Rue de Rivoli' && l.textAlong)).toBe(true);
    expect(((second?.lon ?? 0) - (first?.lon ?? 0)) / (360 / 2 ** 6 / 4096)).toBeCloseTo(2000, 6);
  });

  test('a street and its sidewalks of the same name each give their places, for the placement to show the name once every half spacing', async () => {
    // The street east, its two sidewalks 40 units (5 CSS pixels) on each side, the south one drawn west as OSM's
    // sidewalks often are; a street of another name 400 units (50 pixels) north
    const street = (y: number, from: number, to: number): [number, number][] => [
      [from, y],
      [to, y],
    ];

    tiles.set(
      'https://t/6/4/4.pbf',
      Uint8Array.from([
        ...featuresLayer(
          'streets',
          2,
          [street(2048, 0, 4095), street(2008, 0, 4095), street(2088, 4095, 0)],
          'Rue de Rivoli',
        ),
        ...featuresLayer('others', 2, [street(1648, 0, 4095)], 'Rue Saint-Honoré'),
      ]),
    );

    const key = await renderer(
      ['streets', 'others'].map((source) => ({
        id: source,
        type: 'symbol',
        source: 'osm',
        'source-layer': source,
        layout: { 'text-field': '{name}', 'symbol-placement': 'line' },
      })),
    );
    const answer = await ask({ type: 'labels', key, z: 6, x: 4, y: 4 });
    const labels = 'labels' in answer ? answer.labels : [];

    // 1,000 and 3,000 units in along each line: the engine leaves out those within 125 pixels of the same text shown,
    // not the worker (a place it kept could lose its place to another label, and the name be lost)
    const rivoli = labels.filter((l) => l.text === 'Rue de Rivoli');

    expect(rivoli.length).toBe(6);
    expect(rivoli.every((l) => l.repeat === 125)).toBe(true);
    expect(labels.filter((l) => l.text === 'Rue Saint-Honoré').length).toBe(2);
  });

  /** Where the labels of lines named `Cours des Maréchaux` in tile 6/x/x are in the tile (tile units, x and y) */
  const maréchaux = async (x: number, lines: [number, number][][]): Promise<[number, number][]> => {
    tiles.set(`https://t/6/${x}/${x}.pbf`, Uint8Array.from(featuresLayer('streets', 2, lines, 'Cours des Maréchaux')));

    const key = await renderer([
      {
        id: 'street',
        type: 'symbol',
        source: 'osm',
        'source-layer': 'streets',
        layout: { 'text-field': '{name}', 'symbol-placement': 'line' },
      },
    ]);
    const answer = await ask({ type: 'labels', key, z: 6, x, y: x });
    const unit = 360 / 2 ** 6 / 4096;

    const tileY = (lat: number) => {
      const r = (lat * Math.PI) / 180;

      return ((1 - Math.log(Math.tan(r) + 1 / Math.cos(r)) / Math.PI) / 2) * 2 ** 6 * 4096 - x * 4096;
    };

    return ('labels' in answer ? answer.labels : []).map((l) => [
      Math.round((l.lon + 180) / unit - x * 4096),
      Math.round(tileY(l.lat)),
    ]);
  };

  // Cours des Maréchaux at 16 pixels, 8 units a pixel: about 1,143 units long (19 characters, 0.47 of its size each, its
  // glyphs not known). As MapLibre's getAnchors, each line cut to the tile: one from the neighbouring tile labelled from
  // half a spacing (1,000 units) past the tile's edge, one that starts in the tile from 828 units in (half the text and
  // two characters of 128), the middle of a line shorter than that; then every spacing (2,000 units)

  test('a line is labelled from the tile edge, its part in the buffer left to the neighbouring tile', async () => {
    // A dual carriageway, each way a line, 100 units apart. The west-bound one comes from the east neighbour: cut at
    // the tile's edge (x 4,096), 896 units are left in the tile, short of half a spacing. The east-bound one starts in
    // the tile: 828 units in (x 3,428)
    const labels = await maréchaux(5, [
      [
        [5200, 2000],
        [3200, 2000],
      ],
      [
        [2600, 2100],
        [4050, 2100],
      ],
    ]);

    expect(labels).toEqual([[3428, 2100]]);
  });

  test('a text is offered where it does not fit too: the placement measures it there, and it hides nothing', async () => {
    // The first line, 400 units, is too short for the text: at its middle (x 2,800); the second, 2,400 units drawn
    // west, 828 units in (x 2,672)
    const labels = await maréchaux(7, [
      [
        [2600, 2000],
        [3000, 2000],
      ],
      [
        [3500, 2100],
        [1100, 2100],
      ],
    ]);

    expect(labels).toEqual([
      [2800, 2000],
      [2672, 2100],
    ]);
  });

  test('a street that starts in the tile is labelled as soon as its text fits, before a bend half a spacing in', async () => {
    // 1,500 units north, then a right angle east: 828 units in (y 2,672) the text stays clear of the bend, which it
    // would reach half a spacing in (y 2,500)
    const labels = await maréchaux(9, [
      [
        [1000, 3500],
        [1000, 2000],
        [2000, 2000],
      ],
    ]);

    expect(labels).toEqual([[1000, 2672]]);
  });

  test("a text along a line is measured by its font's glyphs, as MapLibre shapes it, where the style gives them", async () => {
    // A glyph range of Noto Sans Regular whose glyphs all advance one em (24): Cours des Maréchaux is 19 ems long,
    // 2,432 units at 16 pixels. The line starts in the tile at x 500: its text from half that and two characters of 128
    // in (x 500 + 1,216 + 256), where 0.47 em a character would put it at x 1,328
    const glyph = (code: number) => bytes(3, [...uint(1, code), ...uint(7, 24)]);
    const glyphs = Array.from({ length: 256 }, (_, code) => glyph(code)).flat();

    tiles.set('https://g/Noto%20Sans%20Regular/0-255.pbf', Uint8Array.from(bytes(1, glyphs)));
    tiles.set(
      'https://t/6/13/13.pbf',
      Uint8Array.from(
        layer(
          'streets',
          2,
          [
            [500, 2000],
            [3900, 2000],
          ],
          'Cours des Maréchaux',
        ),
      ),
    );

    const key = `k${keys++}`;
    const street: StyleLayer = {
      id: 'street',
      type: 'symbol',
      source: 'osm',
      'source-layer': 'streets',
      layout: { 'text-field': '{name}', 'symbol-placement': 'line' },
    };

    await onmessage({
      data: {
        type: 'init',
        key,
        tiles: 'https://t/{z}/{x}/{y}.pbf',
        maxzoom: 14,
        layers: [street],
        glyphs: 'https://g/{fontstack}/{range}.pbf',
      },
    });

    const answer = await ask({ type: 'labels', key, z: 6, x: 13, y: 13 });
    const unit = 360 / 2 ** 6 / 4096;

    expect(('labels' in answer ? answer.labels : []).map((l) => Math.round((l.lon + 180) / unit - 13 * 4096))).toEqual([
      1972,
    ]);
  });

  test('a road shield along a line comes every spacing, from the tile edge when the tile is drawn a zoom deeper', async () => {
    // A road across the tile, its shield facing the screen; the tile drawn at zoom 7: 4 units a pixel, a spacing of
    // 1,000 units. As MapLibre's overscaled tiles, a line from the neighbouring tile is labelled from half a spacing
    // twice over past the edge: from the edge itself
    tiles.set(
      'https://t/6/11/11.pbf',
      Uint8Array.from(
        layer(
          'roads',
          2,
          [
            [0, 2048],
            [4095, 2048],
          ],
          'A 1',
        ),
      ),
    );

    const key = await renderer([
      {
        id: 'shield',
        type: 'symbol',
        source: 'osm',
        'source-layer': 'roads',
        layout: { 'text-field': '{name}', 'symbol-placement': 'line', 'text-rotation-alignment': 'viewport' },
      },
    ]);
    const answer = await ask({ type: 'labels', key, z: 6, x: 11, y: 11, zoom: 7 });
    const unit = 360 / 2 ** 6 / 4096;
    const labels = 'labels' in answer ? answer.labels : [];

    expect(labels.map((l) => Math.round((l.lon + 180) / unit - 11 * 4096))).toEqual([0, 1000, 2000, 3000, 4000]);
    expect(labels.every((l) => l.along !== undefined && l.path === undefined && !l.textAlong)).toBe(true);
  });

  test('mergeLines: the lines of a text joined end to start, in any order; other texts and reversed lines apart', () => {
    const merged = mergeLines([
      { text: 'Rivoli', line: [20, 0, 30, 0], label: 'c' },
      { text: 'Rivoli', line: [0, 0, 10, 0], label: 'a' },
      { text: 'Louvre', line: [10, 0, 10, 50], label: 'l' },
      // Between the two: the three become one, under the first's label
      { text: 'Rivoli', line: [10, 0, 15, 5, 20, 0], label: 'b' },
      // Drawn the other way: MapLibre does not reverse lines either
      { text: 'Rivoli', line: [40, 0, 30, 0], label: 'd' },
    ]);

    expect(merged).toEqual([
      { line: [0, 0, 10, 0, 15, 5, 20, 0, 30, 0], label: 'a' },
      { line: [10, 0, 10, 50], label: 'l' },
      { line: [40, 0, 30, 0], label: 'd' },
    ]);
  });

  test('lineAnchors: half a spacing in, then every spacing; the middle of a shorter line', () => {
    const anchors = lineAnchors([0, 0, 100, 0, 100, 100], 50);

    expect(anchors.map(([x, y]) => [x, y])).toEqual([
      [25, 0],
      [75, 0],
      [100, 25],
      [100, 75],
    ]);
    // Its segment and how far along the line it is
    expect(anchors[2]?.slice(2)).toEqual([100, 0, 100, 100, 125]);
    // Beside it: the first south of the line going east, facing north toward it; the next north, facing south
    expect(besideLine(anchors[0] ?? [], 0, 3).map((v) => Math.round(v) + 0)).toEqual([25, 3, 0]);
    expect(besideLine(anchors[1] ?? [], 1, 3).map((v) => Math.round(v) + 0)).toEqual([75, -3, -180]);
    expect(lineAnchors([0, 0, 10, 0], 50).map(([x]) => x)).toEqual([5]);
    expect(lineAnchors([0, 0], 50)).toEqual([]);
  });

  test('lineBetween: the part of a line between two distances along it, round its corners', () => {
    const line = [0, 0, 100, 0, 100, 100];

    expect(lineBetween(line, 75, 125)).toEqual([75, 0, 100, 0, 100, 25]);
    expect(lineBetween(line, 10, 20)).toEqual([10, 0, 20, 0]);
    expect(lineBetween(line, 300, 400)).toEqual([]);
  });
});

describe('roofs under the labels', () => {
  test('a point in a building is on its roof (the highest of two), none outside or in a courtyard', () => {
    const square = (x0: number, y0: number, x1: number, y1: number) => [x0, y0, x1, y0, x1, y1, x0, y1, x0, y0];
    const buildings = [
      // A block with a courtyard
      { type: 3 as const, properties: { h: 20 }, geometry: [square(100, 100, 400, 400), square(200, 200, 300, 300)] },
      // A tower over a corner of it
      { type: 3 as const, properties: { h: 60 }, geometry: [square(350, 350, 500, 500)] },
      // Under the style's filter: no roof
      { type: 3 as const, properties: { h: 99, hide: true }, geometry: [square(600, 600, 700, 700)] },
    ];
    const roofAt = roofsOf(
      {
        tiles: '',
        maxzoom: 14,
        rasters: {},
        sprites: [],
        patterns: new Map(),
        layers: [
          {
            id: 'building-3d',
            type: 'fill-extrusion',
            source: 'osm',
            'source-layer': 'building',
            filter: ['!', ['has', 'hide']],
            paint: { 'fill-extrusion-height': ['get', 'h'] },
          },
        ],
      },
      new Map([['building', { extent: 4096, features: buildings }]]),
      16,
    );

    expect(roofAt(150, 150)).toBe(20);
    expect(roofAt(250, 250)).toBeUndefined();
    expect(roofAt(380, 380)).toBe(60);
    expect(roofAt(650, 650)).toBeUndefined();
    expect(roofAt(2000, 2000)).toBeUndefined();
  });
});

describe('polygons', () => {
  test('a building and its courtyard: one polygon and its hole, in Mercator, with its properties, once', async () => {
    // Clockwise on screen (y down): the outline; counterclockwise: the courtyard
    const outline: [number, number][] = [
      [0, 0],
      [2048, 0],
      [2048, 2048],
      [0, 2048],
    ];
    const courtyard: [number, number][] = [
      [512, 512],
      [512, 1536],
      [1536, 1536],
      [1536, 512],
    ];

    tiles.set('https://t/1/1/1.pbf', Uint8Array.from(polygonLayer('bati_surf', [outline, courtyard], 12)));

    // Two style layers keeping the same feature
    const key = await renderer([
      { id: 'a', type: 'fill', source: 'plan', 'source-layer': 'bati_surf' },
      { id: 'b', type: 'fill', source: 'plan', 'source-layer': 'bati_surf' },
    ]);
    const answer = await ask({ type: 'polygons', key, z: 1, x: 1, y: 1 });
    const tile = 'polygons' in answer ? answer.polygons : undefined;

    expect(tile?.properties).toEqual([{ hauteur: 12 }]);
    expect([...(tile?.arrays.polygonStart ?? [])]).toEqual([0, 2]);
    // Each ring closed by its first point again (the decoder's), which the engine drops
    expect([...(tile?.arrays.ringStart ?? [])]).toEqual([0, 5, 10]);
    expect([...(tile?.arrays.feature ?? [])]).toEqual([0]);
    // Tile (1, 1) of level 1: the south-east quarter of the world, its first point at its corner
    expect([...(tile?.arrays.points ?? []).slice(0, 4)]).toEqual([0.5, 0.5, 0.75, 0.5]);
  });

  test('a malformed tile: an error, marked malformed, and asked for again the next time', async () => {
    // A property past its layer's keys (none)
    const malformed = Uint8Array.from(bytes(3, [...string(1, 'bati_surf'), ...bytes(2, bytes(2, [3, 0]))]));

    tiles.set('https://t/2/3/1.pbf', malformed);

    const key = await renderer([{ id: 'a', type: 'fill', source: 'plan', 'source-layer': 'bati_surf' }]);
    const answer = await ask({ type: 'polygons', key, z: 2, x: 3, y: 1 });

    expect(answer).toMatchObject({
      malformed: true,
      error: expect.stringContaining('https://t/2/3/1.pbf is malformed'),
    });
    tiles.set(
      'https://t/2/3/1.pbf',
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
    expect(await ask({ type: 'polygons', key, z: 2, x: 3, y: 1 })).toHaveProperty('polygons');
  });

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

    const key = await renderer([{ id: 'a', type: 'fill', source: 'plan', 'source-layer': 'bati_surf' }]);

    const memory = vectorTilesMemory();
    const warn = spyOn(console, 'warn').mockImplementation(() => undefined);
    // A real trap of the module, without an export made for it (each export takes any input without panicking): its
    // memory overwritten, the allocator's state with it, as a bug writing past a buffer would, so that the next
    // allocation, copying a tile in, reads addresses past the memory and the module stops there
    new Uint8Array(memory.buffer).fill(0xff);

    const trapped = (() => {
      try {
        readVectorTile(new Uint8Array(8));
      } catch (error) {
        return error;
      }
    })();

    expect(trapped).toBeInstanceOf(WebAssembly.RuntimeError);
    expect(recoverFromTrap(trapped)).toBe(true);
    expect(warn).toHaveBeenCalledTimes(1);
    warn.mockRestore();
    // The instance made again: a new memory
    expect(vectorTilesMemory()).not.toBe(memory);
    // A malformed tile is not a trap: the caller's
    expect(recoverFromTrap(new Error('mvt: a field cut short'))).toBe(false);
    // The next tile read by the new instance, through the worker
    const answer = await ask({ type: 'polygons', key, z: 2, x: 3, y: 2 });

    expect('polygons' in answer ? answer.polygons.properties : undefined).toEqual([{ hauteur: 1 }]);
  });

  test('a trap while a tile is prepared: an error of that tile, prepared again by the new instance when asked again', async () => {
    const key = await vectorLayer([{ id: 'a', type: 'fill', source: 'plan', 'source-layer': 'bati_surf' }]);
    // Its bytes read and kept by the worker first
    const first = await ask(vectorWork(key, [2, 3, 2]));

    expect('vectors' in first && tileOf(first.vectors).sublayer.length).toBe(1);

    const warn = spyOn(console, 'warn').mockImplementation(() => undefined);

    // The module's memory overwritten, as in the test above: the next allocation, the tile's bytes copied in, traps
    new Uint8Array(vectorTilesMemory().buffer).fill(0xff);

    const failed = await ask(vectorWork(key, [2, 3, 2]));

    expect('error' in failed && failed.error).toContain('trapped');
    expect('malformed' in failed).toBe(false);
    warn.mockRestore();

    // Asked again (the page's backoff, `TileRequests`): its style compiled again in the new instance, the tile there
    const again = await ask(vectorWork(key, [2, 3, 2]));

    expect('vectors' in again && Array.from(tileOf(again.vectors).features)).toEqual([0, 0]);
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

    const key = await vectorLayer([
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
    const tile = 'vectors' in answer ? tileOf(answer.vectors) : undefined;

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

    expect('vectors' in again && [...tileOf(again.vectors).styles]).toEqual([...styles]);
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

    const key = await vectorLayer([
      { id: 'bati', type: 'fill', source: 'plan', 'source-layer': 'bati_surf', paint: { 'fill-color': '#00ff00' } },
    ]);

    const flat = await ask(vectorWork(key, [14, 8192, 5000]));
    const prism = await ask(vectorWork(key, [14, 8192, 5000], { prism: true }));
    const mesh = 'vectors' in flat ? tileOf(flat.vectors).mesh : undefined;
    const walls = 'vectors' in prism ? tileOf(prism.vectors).mesh : undefined;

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

    expect([...(mesh?.bounds ?? [])]).toEqual([at(8192, 1024), at(5000, 1024), at(8192, 3072), at(5000, 3072)]);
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

    const key = await vectorLayer([
      // Drawn from zoom 15 only: hidden under it, whatever the tile
      { id: 'near', type: 'fill', source: 'planet', 'source-layer': 'landuse', filter: ['>=', ['zoom'], 15] },
    ]);
    const vectorsOf = async (z: number, x: number, y: number, deepest?: number) => {
      const answer = await ask(vectorWork(key, [z, x, y], deepest === undefined ? {} : { deepest }));

      return 'vectors' in answer ? tileOf(answer.vectors) : undefined;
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

    const key = await vectorLayer([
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
    const tile = 'vectors' in answer ? tileOf(answer.vectors) : undefined;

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

    const key = await vectorLayer([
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
    const tile = 'vectors' in answer ? tileOf(answer.vectors) : undefined;

    expect(tile?.patterns).toEqual(['dots', 'bricks']);

    // Restyled: the styles and the names again
    const again = await ask(vectorWork(key, [14, 8302, 5012], { restyle: true }));

    expect('vectors' in again && again.vectors.patterns).toEqual(['dots', 'bricks']);
  });

  test("a fill's outline as a line of its sublayer", async () => {
    const square: [number, number][] = [
      [-200, 1024],
      [3072, 1024],
      [3072, 3072],
      [-200, 3072],
    ];

    tiles.set('https://t/3/4/2.pbf', Uint8Array.from([...polygonLayer('landuse', [square], 0)]));

    const key = await vectorLayer([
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
    const tile = 'vectors' in answer ? tileOf(answer.vectors) : undefined;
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

    const key = await vectorLayer([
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
    const tile = 'vectors' in answer ? tileOf(answer.vectors) : undefined;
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

    const key = await vectorLayer(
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
    const tile = 'vectors' in answer ? tileOf(answer.vectors) : undefined;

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

    const key = await vectorLayer([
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

    expect('vectors' in over ? tileOf(over.vectors).features.length : -1).toBe(0);
    expect('vectors' in beside ? tileOf(beside.vectors).features.length : -1).toBe(2);
    // Its styles alone left out the same way: they number the same features
    expect('vectors' in overStyles ? tileOf(overStyles.vectors).styles.length : -1).toBe(
      'vectors' in over ? tileOf(over.vectors).styles.length : -2,
    );
  });

  test('a GRIB2 file read into grids by the grid module, as ecCodes reads it; a file it cannot read, its error', async () => {
    const file = async (path: string) => new Uint8Array(await Bun.file(new URL(path, import.meta.url)).arrayBuffer());

    // The module the build made, and NOAA's GFS over western Europe (10 m wind, spatial differences of order 2)
    tiles.set('https://t/isard_grid_bg.wasm', await file('../../src/wasm/isard_grid_bg.wasm'));
    tiles.set(
      'https://t/gfs.grib2',
      await file('../../../../crates/domain/layers/data/fields/gfs_europe_spatial.grib2'),
    );

    const answer = await ask({ type: 'grids', module: 'https://t/isard_grid_bg.wasm', url: 'https://t/gfs.grib2' });
    const grids = 'grids' in answer ? answer.grids : [];
    const values = 'values' in answer ? answer.values : [];

    expect(grids.map((g) => g.name)).toEqual(['UGRD', 'VGRD']);
    expect(grids[0]).toMatchObject({
      standardName: 'eastward_wind',
      level: { kind: 'height above ground', value: 10 },
      time: Date.UTC(2026, 9, 22, 3),
      width: 81,
      height: 61,
      bounds: [-10, 40, 10, 55],
    });
    // The first value of the file (its southwest corner) in the last row
    expect(values[0]?.[60 * 81]).toBeCloseTo(-0.4804, 3);

    // Its bytes given rather than its URL; a file of neither kind: its error
    const bytes = (await file('../../../../crates/domain/layers/data/fields/wind_cf.nc')).buffer;
    const cf = await ask({ type: 'grids', module: 'https://t/isard_grid_bg.wasm', bytes });

    expect('grids' in cf ? cf.grids.map((g) => g.name) : []).toEqual(['u10', 'u10', 'v10', 'v10']);

    const nope = await ask({ type: 'grids', module: 'https://t/isard_grid_bg.wasm', bytes: new ArrayBuffer(8) });

    expect('error' in nope ? nope.error : '').toContain('neither a GRIB2 nor a classic NetCDF file');
  });

  test("a city's streets: the flow round the buildings of the tiles, nothing in them", async () => {
    const file = async (path: string) => new Uint8Array(await Bun.file(new URL(path, import.meta.url)).arrayBuffer());
    // A building in the middle of a tile of level 14, a quarter of it across
    const block: [number, number][] = [
      [1536, 1536],
      [2560, 1536],
      [2560, 2560],
      [1536, 2560],
    ];

    tiles.set('https://t/isard_grid_bg.wasm', await file('../../src/wasm/isard_grid_bg.wasm'));
    tiles.set('https://t/14/8400/5600.pbf', Uint8Array.from([...polygonLayer('building', [block], 0)]));

    const key = await renderer([{ id: 'building', type: 'fill', source: 'planet', 'source-layer': 'building' }]);
    const n = 2 ** 14;
    const answer = await ask({
      type: 'street',
      key,
      module: 'https://t/isard_grid_bg.wasm',
      z: 14,
      tiles: [8400, 5600],
      bounds: [8400 / n, 5600 / n, 8401 / n, 5601 / n],
      width: 40,
      height: 40,
      iterations: 200,
    });
    const street = 'street' in answer ? answer.street : undefined;
    const at = (a: Float32Array | undefined, x: number, y: number) => a?.[y * 40 + x] ?? Number.NaN;

    // Nothing in the building (cells 15 to 24 of 40); the wind as it is far from it, slowed in front of it
    expect(at(street?.eastU, 20, 20)).toBeNaN();
    expect(at(street?.eastU, 2, 2)).toBeCloseTo(1, 1);
    expect(at(street?.northV, 2, 2)).toBeCloseTo(1, 1);
    expect(at(street?.eastU, 13, 20)).toBeLessThan(0.5);
    // Faster round its sides
    expect(at(street?.eastU, 20, 13)).toBeGreaterThan(1.1);
  });

  test("a streets' square aborted is not solved", async () => {
    tiles.set('https://t/14/8402/5600.pbf', Uint8Array.from([]));

    const key = await renderer([{ id: 'building', type: 'fill', source: 'planet', 'source-layer': 'building' }]);
    const n = 2 ** 14;
    const id = ++ids;
    const work: BasemapWork = {
      type: 'street',
      key,
      module: 'https://t/missing_grid.wasm',
      z: 14,
      tiles: [8402, 5600],
      bounds: [8402 / n, 5600 / n, 8403 / n, 5601 / n],
      width: 40,
      height: 40,
      iterations: 200,
    };
    const running = onmessage({ data: { ...work, id } as BasemapRequest });

    await onmessage({ data: { type: 'abort', id } });
    await running;
    // Stopped before the module was even needed: an error, not a flow
    expect(posted.find((m) => m.id === id)).toEqual({ id, error: 'Error: aborted' });
  });

  test('rings and lines cut to the tile', () => {
    // A square across the west edge: its part inside, along the edge
    expect(clipRing([-10, 0, 10, 0, 10, 10, -10, 10], 100)).toEqual([0, 0, 10, 0, 10, 10, 0, 10]);
    expect(clipRing([-30, 0, -20, 0, -20, 10], 100)).toEqual([]);
    // In, out, in again: two runs
    expect(clipLine([10, 10, 200, 10, 200, 20, 10, 20], 100)).toEqual([
      [10, 10, 100, 10],
      [100, 20, 10, 20],
    ]);
    expect(clipLine([-10, -10, -5, -5], 100)).toEqual([]);
  });
});

describe('trees', () => {
  test('scattered on a jittered grid inside the polygons, the same each time, none past the tile', () => {
    const square = [0, 0, 1000, 0, 1000, 1000, 0, 1000];
    const trees = scatter([square], 4096, 100, [14, 8192, 5000]);

    // One per cell of 100 units: 10 × 10
    expect(trees.length).toBe(100);
    expect(trees.every(([x, y]) => x >= 0 && y >= 0 && x < 1000 && y < 1000)).toBe(true);
    expect(scatter([square], 4096, 100, [14, 8192, 5000])).toEqual(trees);
    // Another tile, other trees
    expect(scatter([square], 4096, 100, [14, 8193, 5000])).not.toEqual(trees);
    // A hole: no tree in it
    const hole = [400, 400, 600, 400, 600, 600, 400, 600];
    const holed = scatter([square, hole], 4096, 100, [14, 8192, 5000]);

    expect(holed.some(([x, y]) => x > 400 && x < 600 && y > 400 && y < 600)).toBe(false);
    expect(holed.length).toBeLessThan(100);
    // Past the tile's edge (its buffer): left to the neighbour
    expect(scatter([[-500, 0, -100, 0, -100, 400, -500, 400]], 4096, 100, [14, 8192, 5000])).toEqual([]);
    // Past the cells allowed: larger cells, about as many trees as allowed
    expect(scatter([square], 4096, 10, [14, 8192, 5000], 400).length).toBeLessThanOrEqual(441);
    expect(scatter([square], 4096, 10, [14, 8192, 5000], 400).length).toBeGreaterThan(300);
    // A ring of many points: its bounds without a spread over them
    const round = Array.from({ length: 400000 }, (_, i) => [
      500 + 400 * Math.cos((i / 200000) * Math.PI),
      500 + 400 * Math.sin((i / 200000) * Math.PI),
    ]).flat();

    expect(scatter([round], 4096, 100, [14, 8192, 5000]).length).toBeGreaterThan(30);
  });

  test("a tile's trees over its woods, their numbers for the page; thinned past the maximum", async () => {
    const wood: [number, number][] = [
      [0, 0],
      [2048, 0],
      [2048, 2048],
      [0, 2048],
    ];

    tiles.set('https://t/14/8300/5600.pbf', Uint8Array.from([...polygonLayer('landcover', [wood], 0)]));

    const key = await renderer([{ id: 'landcover_wood', type: 'fill', source: 'planet', 'source-layer': 'landcover' }]);
    const answer = await ask({ type: 'trees', key, z: 14, x: 8300, y: 5600, spacing: [20], maxTrees: 100000 });
    const all = 'trees' in answer ? answer.trees : new Float64Array();
    const few = await ask({ type: 'trees', key, z: 14, x: 8300, y: 5600, spacing: [20], maxTrees: 500 });

    characterize(
      'trees',
      'https://t/14/8300/5600.pbf',
      [{ id: 'landcover_wood', type: 'fill', source: 'planet', 'source-layer': 'landcover' }],
      { type: 'trees', z: 14, x: 8300, y: 5600, spacing: [20], maxTrees: 500 },
      'trees' in few ? few.trees : new Float64Array(),
    );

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
    const count = 'trees' in few ? few.trees.length / PLACED_NUMBERS : 0;

    expect(count).toBeGreaterThan(350);
    expect(count).toBeLessThan(650);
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
  const rules = async (headers: [string, Record<string, string>][], origins?: string[]) =>
    onmessage({ data: { type: 'requests', rules: { headers, origins, channel: undefined } } });
  /** The promises waiting on the server or the module settled, without waiting on a timer */
  const settle = async () => {
    for (let i = 0; i < 50; i += 1) await Promise.resolve();
  };
  /** A job sent without waiting for its answer: its id, and its run */
  const start = (work: BasemapWork) => {
    const id = ++ids;

    return { id, run: onmessage({ data: { ...work, id } as BasemapRequest }) };
  };
  const answerOf = (id: number) => posted.find((m) => m.id === id);

  afterAll(() => rules([]));
  afterEach(() => {
    jest.useRealTimers();
  });

  test("a tile downloaded by the module through the worker's fetch: its priority, the rules' headers, abortable", async () => {
    tiles.set('https://t/3/1/1.pbf', square());
    await rules([['https://t/', { Authorization: 'Bearer token' }]]);

    const key = await renderer(fill);

    expect(await ask({ type: 'polygons', key, z: 3, x: 1, y: 1, priority: 'high' })).toHaveProperty('polygons');

    const [init] = requestsOf('https://t/3/1/1.pbf');

    expect(requestsOf('https://t/3/1/1.pbf')).toHaveLength(1);
    expect(Reflect.get(init ?? {}, 'priority')).toBe('high');
    expect(new Headers(init?.headers).get('Authorization')).toBe('Bearer token');
    expect(init?.signal).toBeInstanceOf(AbortSignal);
  });

  test('an error status asked again twice, 400 then 800 ms apart; a tile there by then is read', async () => {
    jest.useFakeTimers();
    tiles.set('https://t/3/1/2.pbf', 503);

    const key = await renderer(fill);
    const { id, run } = start({ type: 'polygons', key, z: 3, x: 1, y: 2 });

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
    expect(answerOf(id)).toHaveProperty('polygons');
  });

  test('an error status three times: the tile fails with it, and is asked again the next time', async () => {
    jest.useFakeTimers();
    tiles.set('https://t/3/2/2.pbf', 500);

    const key = await renderer(fill);
    const { id, run } = start({ type: 'polygons', key, z: 3, x: 2, y: 2 });

    await settle();
    jest.advanceTimersByTime(400);
    await settle();
    jest.advanceTimersByTime(800);
    await run;
    expect(answerOf(id)).toEqual({ id, error: expect.stringContaining('https://t/3/2/2.pbf: HTTP 500') });
    expect(requestsOf('https://t/3/2/2.pbf')).toHaveLength(3);
    tiles.set('https://t/3/2/2.pbf', square());
    expect(await ask({ type: 'polygons', key, z: 3, x: 2, y: 2 })).toHaveProperty('polygons');
  });

  test('a 410 is no tile there, as a 404, never asked again', async () => {
    tiles.set('https://t/3/2/3.pbf', 410);

    const key = await renderer(fill);

    expect(await ask({ type: 'polygons', key, z: 3, x: 2, y: 3 })).toMatchObject({ missing: true });
    expect(requestsOf('https://t/3/2/3.pbf')).toHaveLength(1);
  });

  test('a server that does not answer in 10 s: the tile fails as timed out, not asked again by the worker', async () => {
    jest.useFakeTimers();
    tiles.set('https://t/3/3/2.pbf', 'hang');

    const key = await renderer(fill);
    const { id, run } = start({ type: 'polygons', key, z: 3, x: 3, y: 2 });

    await settle();
    jest.advanceTimersByTime(9_999);
    await settle();
    expect(answerOf(id)).toBeUndefined();
    jest.advanceTimersByTime(1);
    await run;
    expect(answerOf(id)).toEqual({ id, error: expect.stringContaining('https://t/3/3/2.pbf: timed out') });
    expect(requestsOf('https://t/3/3/2.pbf')).toHaveLength(1);
  });

  test('a job aborted aborts its download, but not one another job still waits on', async () => {
    tiles.set('https://t/9/1/1.pbf', 'hang');
    tiles.set('https://t/9/1/2.pbf', 'hang');

    const key = await renderer(fill);
    const alone = start({ type: 'polygons', key, z: 9, x: 1, y: 1 });
    const first = start({ type: 'polygons', key, z: 9, x: 1, y: 2 });
    const second = start({ type: 'polygons', key, z: 9, x: 1, y: 2 });

    await settle();
    await onmessage({ data: { type: 'abort', id: alone.id } });
    await onmessage({ data: { type: 'abort', id: first.id } });
    await alone.run;
    expect(requestsOf('https://t/9/1/1.pbf')[0]?.signal?.aborted).toBe(true);
    expect(requestsOf('https://t/9/1/2.pbf')[0]?.signal?.aborted).toBe(false);
    await onmessage({ data: { type: 'abort', id: second.id } });
    await Promise.all([first.run, second.run]);
    expect(requestsOf('https://t/9/1/2.pbf')[0]?.signal?.aborted).toBe(true);
  });

  test('a trap of the module during a download: the download aborted and failed, the other tiles read, the tile asked again', async () => {
    // A server that stays silent once aborted: in a browser the aborted fetch rejects, and wasm-bindgen refuses to call
    // the former instance back, an unhandled rejection the module's listener drops; Bun's tests fail on any
    tiles.set('https://t/9/2/1.pbf', 'stall');
    tiles.set('https://t/9/2/2.pbf', square());
    tiles.set('https://t/9/2/3.pbf', square());

    const key = await renderer(fill);

    expect(await ask({ type: 'polygons', key, z: 9, x: 2, y: 3 })).toHaveProperty('polygons');

    const pending = start({ type: 'polygons', key, z: 9, x: 2, y: 1 });

    await settle();

    const warn = spyOn(console, 'warn').mockImplementation(() => undefined);

    // A real trap, as in `a trap of the module` above: the memory overwritten, the next allocation reading past it
    new Uint8Array((vectorTilesMemory() as WebAssembly.Memory).buffer).fill(0xff);
    try {
      readVectorTile(new Uint8Array(8));
    } catch (error) {
      expect(recoverFromTrap(error)).toBe(true);
    }
    warn.mockRestore();
    await pending.run;
    expect(answerOf(pending.id)).toEqual({
      id: pending.id,
      error: expect.stringContaining('trapped during the download'),
    });
    // Its request aborted
    expect(requestsOf('https://t/9/2/1.pbf')[0]?.signal?.aborted).toBe(true);
    expect(await ask({ type: 'polygons', key, z: 9, x: 2, y: 2 })).toHaveProperty('polygons');
    tiles.set('https://t/9/2/1.pbf', square());
    expect(await ask({ type: 'polygons', key, z: 9, x: 2, y: 1 })).toHaveProperty('polygons');
    expect(requestsOf('https://t/9/2/1.pbf')).toHaveLength(2);
  });

  test("an image of the style's raster sources: its response's Blob, asked once with its priority, its error said", async () => {
    tiles.set('https://r/1/0/0.png', Uint8Array.from([0x89, 0x50, 0x4e, 0x47]));
    tiles.set('https://r/1/0/1.png', 500);

    expect(await image('https://r/1/0/0.png', 'low')).toMatchObject({ width: 256 });
    expect(bitmaps.at(-1)?.source).toBeInstanceOf(Blob);
    expect(Reflect.get(requestsOf('https://r/1/0/0.png')[0] ?? {}, 'priority')).toBe('low');
    expect(image('https://r/1/0/1.png')).rejects.toThrow('https://r/1/0/1.png: HTTP 500');
    await settle();
    expect(requestsOf('https://r/1/0/1.png')).toHaveLength(1);
    expect(await image('https://r/1/0/2.png')).toBeUndefined();
  });

  test('outside the allowed origins: never asked, no tile there', async () => {
    tiles.set('https://t/3/3/3.pbf', square());
    await rules([], ['https://elsewhere.example']);

    // The refusal reported by the rules, once
    const warn = spyOn(console, 'warn').mockImplementation(() => undefined);
    const key = await renderer(fill);
    const answer = await ask({ type: 'polygons', key, z: 3, x: 3, y: 3 });
    const reported = warn.mock.calls.length;

    await rules([]);
    warn.mockRestore();
    expect(answer).toMatchObject({ missing: true });
    expect(requestsOf('https://t/3/3/3.pbf')).toHaveLength(0);
    expect(reported).toBe(1);
  });
});

describe('cache', () => {
  test("each worker keeps its share of the pool's decoded tiles, in bytes", () => {
    const mb = 2 ** 20;

    expect(cacheShare(1)).toBe(192 * mb);
    expect(cacheShare(4)).toBe(48 * mb);
    expect(cacheShare(16)).toBe(16 * mb);
    // A lower quality keeps fewer of them (`QualitySettings.cachedMegabytes`)
    expect(cacheShare(2, 64)).toBe(32 * mb);
    expect(cacheShare(1, 32)).toBe(32 * mb);
  });
});

describe("the map's other layers", () => {
  test('a tile reprojected from the images of its plan, kept for the next tiles; straight alpha', async () => {
    tiles.set('https://eq/0/0/0.jpg', Uint8Array.of(1));
    tiles.set('https://eq/0/1/0.jpg', Uint8Array.of(1));

    // The world in two source tiles side by side, onto a tile of 4 pixels
    const sources = [
      { url: 'https://eq/0/0/0.jpg', x: 0, y: 0, w: 256, h: 256 },
      { url: 'https://eq/0/1/0.jpg', x: 256, y: 0, w: 256, h: 256 },
    ];
    const job = {
      size: 4,
      width: 512,
      height: 256,
      sources,
      n: 1,
      mesh: Float32Array.of(0, 0, 512, 0, 0, 256, 512, 256),
    };
    const answer = await ask({ type: 'reproject', job, cached: 16 });

    expect(answer).toMatchObject({ image: { width: 256 } });

    // Both drawn into the mosaic, read back, the tile made of its pixels as they are
    const canvas = FakeCanvas.all.at(-1);

    expect(canvas?.ops.filter(([name]) => name === 'drawImage').map(([, [, ...rect]]) => rect)).toEqual([
      [0, 0, 256, 256],
      [256, 0, 256, 256],
    ]);
    expect(bitmaps.at(-1)?.options).toEqual({ premultiplyAlpha: 'none' });

    const fetched = bitmaps.length;

    await ask({ type: 'reproject', job, cached: 16 });
    expect(bitmaps.length).toBe(fetched + 1);

    // Nothing at all there: no image
    const none = { ...job, sources: [{ ...sources[0], url: 'https://none/0/0/0.jpg' }] };

    expect(await ask({ type: 'reproject', job: none as typeof job, cached: 16 })).toMatchObject({ missing: true });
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

    const key = await renderer([
      { id: 'road_minor', type: 'line', source: 'planet', 'source-layer': 'transportation' },
    ]);
    const answer = await ask({ type: 'lamps', key, z: 14, x: 8301, y: 5600, spacing: 30, maxLamps: 100000 });
    const lamps = 'lamps' in answer ? answer.lamps : new Float64Array();

    characterize(
      'lamps',
      'https://t/14/8301/5600.pbf',
      [{ id: 'road_minor', type: 'line', source: 'planet', 'source-layer': 'transportation' }],
      { type: 'lamps', z: 14, x: 8301, y: 5600, spacing: 30, maxLamps: 100000 },
      lamps,
    );
    const lat = (i: number) => lamps[i * PLACED_NUMBERS + 1] ?? 0;
    // A street across most of a tile of level 14 at 49° north (some 1.5 km): about 50 lamps 30 m apart
    const count = lamps.length / PLACED_NUMBERS;

    expect(count).toBeGreaterThan(45);
    expect(count).toBeLessThan(60);
    // On both sides of the street, a lamp north of it then south
    expect(Math.sign(lat(0) - lat(1))).toBe(-Math.sign(lat(1) - lat(2)));

    const few = await ask({ type: 'lamps', key, z: 14, x: 8301, y: 5600, spacing: 30, maxLamps: 20 });

    expect('lamps' in few ? few.lamps.length / PLACED_NUMBERS : 0).toBeLessThan(40);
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

    const key = await renderer([{ id: 'road', type: 'line', source: 'planet', 'source-layer': 'transportation' }]);
    const answer = await ask({ type: 'furniture', key, z: 14, x: 8302, y: 5600, maxObjects: 100000 });
    const found = 'furniture' in answer ? answer.furniture : new Float64Array();

    characterize(
      'furniture',
      'https://t/14/8302/5600.pbf',
      [{ id: 'road', type: 'line', source: 'planet', 'source-layer': 'transportation' }],
      { type: 'furniture', z: 14, x: 8302, y: 5600, maxObjects: 100000 },
      found,
    );
    const of = (kind: string) =>
      Array.from({ length: found.length / PLACED_NUMBERS }, (_, i) => found.subarray(i * 6, i * 6 + 6)).filter(
        (t) => t[5] === FURNITURE.indexOf(kind as (typeof FURNITURE)[number]),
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

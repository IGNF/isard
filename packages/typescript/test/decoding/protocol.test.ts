/** The decoding worker's side of the protocol (src/decoding/protocol.ts): what it fetches, what it answers */
import { afterAll, beforeEach, describe, expect, mock, test } from 'bun:test';
import { mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import type { WorkerReply, WorkerRequest } from '../../src/decoding/protocol.ts';
import {
  colladaWasm,
  dracoWasm,
  ifcWasm,
  ktx2Wasm,
  pointsWasm,
  potreeWasm,
  setGlobals,
  tiles3dWasm,
} from '../shared/fakes.ts';

type FetchCall = { url: string; init: RequestInit & { priority?: string } };

let handler: ((event: { data: WorkerRequest }) => void) | undefined;
const replies: { message: WorkerReply; transfer: Transferable[] }[] = [];
const fetches: FetchCall[] = [];
/** What the next fetch does with its call */
let respond: (call: FetchCall) => Promise<Response> = async () => new Response(new Uint8Array([1, 2, 3]));
/** The pixels of the next images decoded (RGBA8, rows from the top), and how many were closed */
let decodedPixels = new Uint8ClampedArray();
let closedImages = 0;

/** A canvas holding the pixels of the image last drawn into it */
class FakeCanvas {
  pixels: Uint8ClampedArray<ArrayBufferLike> = new Uint8ClampedArray();

  constructor(
    readonly width: number,
    readonly height: number,
  ) {}

  getContext() {
    const canvas = this;

    return {
      canvas,
      globalCompositeOperation: 'source-over',
      drawImage(image: { pixels: Uint8ClampedArray }) {
        canvas.pixels = image.pixels;
      },
      getImageData(x: number, y: number, w: number, h: number) {
        const data = new Uint8ClampedArray(w * h * 4);

        Array.from({ length: h }).forEach((_, row) => {
          const from = ((y + row) * canvas.width + x) * 4;

          data.set(canvas.pixels.subarray(from, from + w * 4), row * w * 4);
        });

        return { data };
      },
    };
  }
}

const restore = setGlobals({
  addEventListener: (type: string, h: typeof handler) => {
    if (type === 'message') handler = h;
  },
  postMessage: (message: WorkerReply, transfer: Transferable[] = []) => replies.push({ message, transfer }),
  fetch: (url: string | URL, init: RequestInit) => {
    const call = { url: String(url), init };

    fetches.push(call);

    return respond(call);
  },
  createImageBitmap: async () => ({
    pixels: decodedPixels,
    close() {
      closedImages += 1;
    },
  }),
  OffscreenCanvas: FakeCanvas,
});
afterAll(restore);

// A computed specifier: the worker is type-checked with its own lib (tsconfig.worker.json), not Bun's
const workerModule = '../../src/workers/decoder.worker.ts';
await import(workerModule);

const send = (data: WorkerRequest) => handler?.({ data });
const transform = Float64Array.of(1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1);
const load = (id: number, extra: Partial<Extract<WorkerRequest, { type: 'load' }>> = {}) =>
  send({
    type: 'load',
    id,
    url: `${id}.glb`,
    transform,
    yUp: true,
    reload: false,
    quantized: false,
    compressed: false,
    ...extra,
  });
/** Waits for the worker to answer `count` messages */
const answered = async (count: number) => {
  for (let i = 0; i < 100 && replies.length < count; i += 1) await new Promise((r) => setTimeout(r, 0));

  return replies;
};

beforeEach(() => {
  replies.length = 0;
  fetches.length = 0;
  respond = async () => new Response(new Uint8Array([1, 2, 3]));
  tiles3dWasm.decodeTile.mockClear();
  tiles3dWasm.decodeTile.mockImplementation(() => ({ anchor: [0, 0, 0], primitives: [] }));
});

describe('decoding worker', () => {
  test('listens to messages; the 3D Tiles module loads with the first tile', async () => {
    expect(handler).toBeFunction();
    // A map without workers in another test of this process may have compiled the module already (`prepare`)
    const compiled = tiles3dWasm.init.mock.calls.length;

    send({
      type: 'init',
      tiles3d: 'https://example.org/isard_tiles3d_bg.wasm',
      decoders: {
        draco: 'https://example.org/isard_draco_bg.wasm',
        ktx2: 'https://example.org/isard_ktx2_bg.wasm',
        collada: 'https://example.org/isard_collada_bg.wasm',
        ifc: 'https://example.org/isard_ifc_bg.wasm',
      },
      formats: { astc: false, bptc: false, etc: false, s3tc: false },
      points: 'https://example.org/isard_points_bg.wasm',
      potree: 'https://example.org/isard_potree_bg.wasm',
      sog: 'https://example.org/isard_sog_bg.wasm',
    });
    expect(tiles3dWasm.init).toHaveBeenCalledTimes(compiled);
    load(1);
    await answered(1);
    expect(tiles3dWasm.init).toHaveBeenLastCalledWith({ module_or_path: expect.any(Promise) });
    if (compiled === 0) expect(fetches.map(({ url }) => url)).toContain('https://example.org/isard_tiles3d_bg.wasm');
    // The point cloud module waits for the first point cloud, the Draco and KTX2 modules for the first tile needing them
    expect(pointsWasm.init).not.toHaveBeenCalled();
    expect(dracoWasm.init).not.toHaveBeenCalled();
    expect(ktx2Wasm.init).not.toHaveBeenCalled();
  });

  test("a tile's Draco geometry decoded by the Draco module, then the tile read with it by the 3D Tiles module", async () => {
    const request = { mesh: 0, primitive: 1, data: new Uint8Array([1]), position: 0 };

    tiles3dWasm.dracoRequests.mockImplementationOnce(() => [request]);
    load(8);
    await answered(1);

    expect(dracoWasm.init).toHaveBeenCalledTimes(1);
    expect(fetches.map(({ url }) => url)).toContain('https://example.org/isard_draco_bg.wasm');
    expect(dracoWasm.decodeDraco).toHaveBeenLastCalledWith(request);
    expect(tiles3dWasm.decodeTile.mock.calls[0]?.[3]).toEqual([
      { mesh: 0, primitive: 1, positions: new Float32Array(9) },
    ]);
  });

  test('a KTX2 image transcoded by the KTX2 module for the formats the GPU reads, its levels transferred', async () => {
    const image = new Uint8Array([0xab]);

    tiles3dWasm.decodeTile.mockImplementation(() => ({
      anchor: [0, 0, 0],
      primitives: [{ vertices: new Float32Array(3), indices: new Uint32Array(3), image, mime: 'image/ktx2' }],
    }));
    load(9);

    const [answer] = await answered(1);

    expect(ktx2Wasm.init).toHaveBeenCalledTimes(1);
    expect(fetches.map(({ url }) => url)).toContain('https://example.org/isard_ktx2_bg.wasm');
    expect(ktx2Wasm.transcodeKtx2).toHaveBeenLastCalledWith(image, {
      astc: false,
      bptc: false,
      etc: false,
      s3tc: false,
    });
    expect(answer?.message).toMatchObject({
      type: 'tile',
      id: 9,
      tile: { primitives: [{ texture: { format: 0x83f0 } }] },
    });
  });

  test('the priority goes to fetch only when given; a reload bypasses the HTTP cache', async () => {
    load(1, { priority: 'high' });
    load(2, { priority: 'low', reload: true });
    load(3);
    await answered(3);

    const [high, low, none] = fetches;

    expect(high?.url).toBe('1.glb');
    expect(high?.init.priority).toBe('high');
    expect(high?.init.cache).toBe('default');
    expect(high?.init.signal).toBeInstanceOf(AbortSignal);
    expect(low?.init.priority).toBe('low');
    expect(low?.init.cache).toBe('reload');
    expect(none && 'priority' in none.init).toBe(false);
  });

  test('a decoded tile is answered with its arrays transferred', async () => {
    const vertices = new Float32Array(6);
    const indices = new Uint32Array(3);

    tiles3dWasm.decodeTile.mockImplementation(() => ({ anchor: [1, 2, 3], primitives: [{ vertices, indices }] }));
    load(4, { yUp: false });

    const [answer] = await answered(1);

    expect(tiles3dWasm.decodeTile.mock.calls[0]?.[1]).toBe(transform);
    expect(tiles3dWasm.decodeTile.mock.calls[0]?.[2]).toBe(false);
    expect(answer?.message).toEqual({
      type: 'tile',
      id: 4,
      tile: { anchor: [1, 2, 3], primitives: [{ vertices, indices, bitmap: null }] },
    } as unknown as WorkerReply);
    expect(answer?.transfer).toEqual([vertices.buffer, indices.buffer]);
  });

  test("a 3D Tiles layer's tile decoded quantized, its box and range transferred with it", async () => {
    const vertices = new Uint32Array(6);
    const indices = new Uint16Array(3);
    const quantization = new Float32Array(10);

    tiles3dWasm.decodeTile.mockImplementation(() => ({
      anchor: [0, 0, 0],
      quantization,
      primitives: [{ vertices, indices }],
    }));
    load(5, { quantized: true });

    const [answer] = await answered(1);

    expect(tiles3dWasm.decodeTile.mock.calls[0]?.[5]).toBe(true);
    expect(answer?.message).toMatchObject({ tile: { quantization } });
    expect(answer?.transfer).toEqual([vertices.buffer, indices.buffer, quantization.buffer]);
  });

  test('the SPZ streams of splats inflated before the tile; its splats transferred', async () => {
    const stream = new Uint8Array([7, 8, 9, 10]);
    const splats = new Uint8Array(32);

    tiles3dWasm.spzRequests.mockImplementationOnce(() => [{ view: 2, data: Bun.gzipSync(stream) }]);
    tiles3dWasm.decodeTile.mockImplementation(() => ({ anchor: [0, 0, 0], primitives: [], splats: [splats] }));
    load(7);

    const [answer] = await answered(1);

    expect(tiles3dWasm.decodeTile.mock.calls[0]?.[4]).toEqual([{ view: 2, data: stream }]);
    expect(answer?.message).toMatchObject({ type: 'tile', id: 7, tile: { splats: [splats] } });
    expect(answer?.transfer).toEqual([splats.buffer]);
  });

  test('an image becomes a bitmap, transferred too', async () => {
    const vertices = new Float32Array(3);
    const indices = new Uint32Array(3);
    const image = new Uint8Array([9]);

    tiles3dWasm.decodeTile.mockImplementation(() => ({
      anchor: [0, 0, 0],
      primitives: [{ vertices, indices, image, mime: 'image/png' }],
    }));
    load(5);

    const [answer] = await answered(1);

    expect(answer?.message.type).toBe('tile');
    expect(answer?.transfer.length).toBe(3);
  });

  test('an HTTP error is answered as an error, not aborted', async () => {
    respond = async () => new Response('nope', { status: 404 });
    load(6);

    const [answer] = await answered(1);

    // The URL and the status said, as every request of isard that fails
    expect(answer?.message).toMatchObject({ type: 'error', id: 6, aborted: false });
    expect(answer?.message.type === 'error' && answer.message.error).toMatch(/^Error: isard: .+: HTTP 404$/);
    expect(tiles3dWasm.decodeTile).not.toHaveBeenCalled();
  });

  test('an abort cancels the fetch of that tile only, answered as aborted', async () => {
    respond = ({ init }) =>
      new Promise((_, reject) =>
        init.signal?.addEventListener('abort', () => reject(new DOMException('aborted', 'AbortError'))),
      );
    load(7);
    load(8);
    await new Promise((r) => setTimeout(r, 0));
    send({ type: 'abort', id: 7 });

    const [answer] = await answered(1);

    expect(answer?.message).toMatchObject({ type: 'error', id: 7, aborted: true });
    expect(fetches[1]?.init.signal?.aborted).toBe(false);
    // An unknown id is harmless; the other tile is aborted in turn
    send({ type: 'abort', id: 99 });
    send({ type: 'abort', id: 8 });
    expect((await answered(2))[1]?.message).toMatchObject({ id: 8, aborted: true });
  });

  test('a decoding failure is answered as an error', async () => {
    tiles3dWasm.decodeTile.mockImplementation(() => {
      throw new Error('bad glb');
    });
    load(9);

    const [answer] = await answered(1);

    expect(answer?.message).toEqual({ type: 'error', id: 9, error: 'Error: bad glb', aborted: false });
  });
});

describe('COLLADA models', () => {
  const DOCUMENT = 'https://example.org/models/house.dae';
  const collada = (id: number, extra: Partial<Extract<WorkerRequest, { type: 'load' }>> = {}) =>
    load(id, { url: DOCUMENT, format: 'collada', priority: 'high', ...extra });

  beforeEach(() => {
    colladaWasm.colladaImages.mockClear();
    colladaWasm.decodeCollada.mockClear();
    colladaWasm.colladaImages.mockImplementation(() => ['textures/brick.png', 'missing.png']);
  });

  test('its textures fetched next to it (one not found left empty), decoded into words by the COLLADA module alone', async () => {
    respond = async ({ url }) =>
      url.endsWith('missing.png') ? new Response('nope', { status: 404 }) : new Response(new Uint8Array([7, 8]));
    collada(20);

    const [answer] = await answered(1);

    expect(fetches.map(({ url }) => url)).toEqual(
      expect.arrayContaining([
        DOCUMENT,
        'https://example.org/models/textures/brick.png',
        'https://example.org/models/missing.png',
      ]),
    );
    expect(fetches.find(({ url }) => url.endsWith('brick.png'))?.init.priority).toBe('high');
    expect(colladaWasm.decodeCollada).toHaveBeenCalledWith(
      new Uint8Array([7, 8]),
      ['textures/brick.png', 'missing.png'],
      [new Uint8Array([7, 8]), new Uint8Array()],
      transform,
    );
    expect(answer?.message).toEqual({ type: 'model', id: 20, words: new BigUint64Array(2) });
    expect(answer?.transfer).toHaveLength(1);
    // The 3D Tiles module is not needed for it
    expect(tiles3dWasm.decodeTile).not.toHaveBeenCalled();
    expect(fetches.some(({ url }) => url.includes('isard_tiles3d'))).toBe(false);
  });

  test('the textures the page gave taken in place of the paths next to it', async () => {
    collada(21, { images: { 'textures/brick.png': 'blob:https://example.org/brick' } });
    await answered(1);

    expect(fetches.map(({ url }) => url)).toContain('blob:https://example.org/brick');
    expect(fetches.map(({ url }) => url)).not.toContain('https://example.org/models/textures/brick.png');
  });

  test('aborted while its textures download: answered as aborted, nothing decoded', async () => {
    respond = ({ url, init }) =>
      url === DOCUMENT
        ? Promise.resolve(new Response(new Uint8Array([1])))
        : new Promise((_, reject) =>
            init.signal?.addEventListener('abort', () => reject(new DOMException('aborted', 'AbortError'))),
          );
    collada(22);
    for (let i = 0; i < 100 && fetches.length < 3; i += 1) await new Promise((r) => setTimeout(r, 0));
    send({ type: 'abort', id: 22 });

    const [answer] = await answered(1);

    expect(answer?.message).toMatchObject({ type: 'error', id: 22, aborted: true });
    expect(colladaWasm.decodeCollada).not.toHaveBeenCalled();
  });
});

describe('IFC models', () => {
  const FILE = 'https://example.org/models/house.ifc';
  /** A web-ifc stand-in: a folder whose `web-ifc-api.js` makes the API the tests give (`globalThis.__webIfc`) */
  const folder = mkdtempSync(join(tmpdir(), 'web-ifc-'));

  writeFileSync(
    join(folder, 'web-ifc-api.js'),
    'export class IfcAPI { constructor() { return globalThis.__webIfc; } }\n',
  );

  const webIfc = {
    SetWasmPath: mock(() => {}),
    Init: mock(async () => {}),
    OpenModel: mock(() => 3),
    CloseModel: mock(() => {}),
    // Each product one geometry of three vertices (x, y, z, then a normal), placed by the identity
    StreamMeshes: mock((_model: number, ids: number[], callback: (mesh: unknown) => void) => {
      ids.forEach((expressID) => {
        callback({
          expressID,
          geometries: {
            size: () => 1,
            get: () => ({
              geometryExpressID: 9,
              flatTransformation: [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1],
              color: { x: 1, y: 0.5, z: 0.25, w: 1 },
            }),
          },
        });
      });
    }),
    // A geometry's pointers and sizes: 1 and 18 floats of vertices, 2 and 3 indices
    GetGeometry: mock(() => ({
      ...Object.fromEntries(
        [
          ['GetVertexData', 1],
          ['GetVertexDataSize', 18],
          ['GetIndexData', 2],
          ['GetIndexDataSize', 3],
        ].map(([name, value]) => [name, () => value]),
      ),
      delete: () => {},
    })),
    GetVertexArray: mock(() => Float32Array.of(1, 2, 3, 0, 0, 1, 4, 5, 6, 0, 0, 1, 7, 8, 9, 0, 0, 1)),
    GetIndexArray: mock(() => Uint32Array.of(0, 1, 2)),
    GetCoordinationMatrix: mock(() => [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 10, 20, 30, 1]),
  };
  const ifc = (id: number, extra: Partial<Extract<WorkerRequest, { type: 'load' }>> = {}) =>
    load(id, { url: FILE, format: 'ifc', webIfc: `file://${folder}/`, ...extra });

  beforeEach(() => {
    Object.values(webIfc).forEach((fake) => {
      fake.mockClear();
    });
    ifcWasm.meshStorey.mockClear();
    ifcWasm.free.mockClear();
    ifcWasm.storeys = [[5], [6]];
    (globalThis as { __webIfc?: unknown }).__webIfc = webIfc;
  });

  test("each storey's parts meshed by web-ifc are answered as soon as ready, the summary with the first; web-ifc's model closed, the file kept", async () => {
    ifc(30);

    const [first, last] = await answered(2);

    expect(fetches.map(({ url }) => url)).toContain(FILE);
    expect(webIfc.SetWasmPath).toHaveBeenCalledWith(`file://${folder}/`, true);
    expect(webIfc.StreamMeshes.mock.calls.map(([, ids]) => ids)).toEqual([[5], [6]]);
    // The product's vertices turned to isard's axes (x and z negated), its shift the coordination matrix's translation
    expect(ifcWasm.meshStorey).toHaveBeenNthCalledWith(
      1,
      Uint32Array.of(5),
      Float32Array.of(1, 0.5, 0.25, 1),
      Uint32Array.of(3),
      Float32Array.of(-1, 2, -3, -4, 5, -6, -7, 8, -9),
      Uint32Array.of(3),
      Uint32Array.of(0, 1, 2),
      Float64Array.of(10, 20, 30),
    );
    expect(webIfc.CloseModel).toHaveBeenCalledWith(3);
    expect(ifcWasm.free).not.toHaveBeenCalled();
    expect(first?.message).toEqual({
      type: 'ifcStorey',
      id: 30,
      storey: 0,
      words: new BigUint64Array(2),
      summary: '{"storeys":[],"elements":[]}',
      last: false,
    });
    expect(first?.transfer).toHaveLength(1);
    expect(last?.message).toEqual({ type: 'ifcStorey', id: 30, storey: 1, words: new BigUint64Array(2), last: true });
    // Neither the 3D Tiles module nor the COLLADA one is needed for it
    expect(tiles3dWasm.decodeTile).not.toHaveBeenCalled();
    expect(colladaWasm.decodeCollada).not.toHaveBeenCalled();
    send({ type: 'forget', id: 30 });
  });

  test('a storey without geometry is left out, but the last one ends the job', async () => {
    ifcWasm.storeys = [[], [5], []];
    ifc(35);

    const [first, last] = await answered(2);

    expect(first?.message).toMatchObject({ type: 'ifcStorey', storey: 1, last: false });
    expect(first?.message).toHaveProperty('summary');
    expect(last?.message).toMatchObject({ type: 'ifcStorey', storey: 2, last: true });
    expect(last?.message).not.toHaveProperty('summary');
    send({ type: 'forget', id: 35 });
  });

  test("the file kept answers its elements' properties until its model is forgotten, then is closed", async () => {
    ifc(34);
    await answered(2);
    replies.length = 0;
    send({ type: 'ifcProperties', id: -1, model: 34, element: 2 });
    send({ type: 'forget', id: 34 });
    send({ type: 'ifcProperties', id: -2, model: 34, element: 2 });

    const [kept, forgotten] = await answered(2);

    expect(kept?.message).toEqual({
      type: 'ifcProperties',
      id: -1,
      properties: '{"Attributes":{"Name":"element 2"}}',
    });
    expect(ifcWasm.free).toHaveBeenCalledTimes(1);
    expect(forgotten?.message).toEqual({ type: 'ifcProperties', id: -2, properties: '{}' });
  });

  test('aborted between two storeys: the next not meshed, answered as aborted, the file closed', async () => {
    ifc(36);
    await answered(1);
    send({ type: 'abort', id: 36 });

    const [, aborted] = await answered(2);

    expect(aborted?.message).toMatchObject({ type: 'error', id: 36, aborted: true });
    expect(ifcWasm.meshStorey).toHaveBeenCalledTimes(1);
    expect(ifcWasm.free).toHaveBeenCalledTimes(1);
  });

  test('aborted while its file downloads: answered as aborted, nothing decoded', async () => {
    respond = ({ init }) =>
      new Promise((_, reject) =>
        init.signal?.addEventListener('abort', () => reject(new DOMException('aborted', 'AbortError'))),
      );
    ifc(31);
    for (let i = 0; i < 100 && fetches.length < 1; i += 1) await new Promise((r) => setTimeout(r, 0));
    send({ type: 'abort', id: 31 });

    const [answer] = await answered(1);

    expect(answer?.message).toMatchObject({ type: 'error', id: 31, aborted: true });
    expect(ifcWasm.meshStorey).not.toHaveBeenCalled();
  });

  test('a web-ifc that does not load is answered as an error, not as aborted; the next job tries it again', async () => {
    ifc(32, { webIfc: `file://${folder}/missing/` });

    const [failed] = await answered(1);

    expect(failed?.message).toMatchObject({ type: 'error', id: 32, aborted: false });
    expect(ifcWasm.meshStorey).not.toHaveBeenCalled();

    replies.length = 0;
    ifc(33);

    const [read] = await answered(1);

    expect(read?.message).toMatchObject({ type: 'ifcStorey', id: 33 });
    send({ type: 'forget', id: 33 });
  });
});

describe('COPC chunks', () => {
  const laz = new Uint8Array([1, 2]);
  const layout = Float64Array.of(6, 30, 0.01, 0.01, 0.01, 0, 0, 0);
  const grid = new Float64Array(30);
  const points = (id: number, extra: Partial<Extract<WorkerRequest, { type: 'points' }>> = {}) =>
    send({ type: 'points', id, url: 'cloud.copc.laz', offset: 1000, size: 50, laz, layout, grid, count: 4, ...extra });
  const partial = (bytes = 50) => new Response(new Uint8Array(bytes), { status: 206 });

  beforeEach(() => {
    pointsWasm.init.mockClear();
    pointsWasm.decodeCopc.mockClear();
  });

  test('a chunk is fetched by its range, decoded by the point cloud module, its vertices transferred', async () => {
    respond = async () => partial();
    points(1, { priority: 'high' });

    const [answer] = await answered(1);

    expect(fetches[0]?.url).toBe('cloud.copc.laz');
    expect(fetches[0]?.init.headers).toEqual({ Range: 'bytes=1000-1049' });
    expect(fetches[0]?.init.priority).toBe('high');
    expect(pointsWasm.init).toHaveBeenCalledWith({ module_or_path: expect.any(Promise) });
    expect(fetches.map(({ url }) => url)).toContain('https://example.org/isard_points_bg.wasm');

    const [chunk, givenLaz, givenLayout, givenGrid, count] = pointsWasm.decodeCopc.mock.calls[0] ?? [];

    expect([chunk?.length, givenLaz, givenLayout, givenGrid, count]).toEqual([50, laz, layout, grid, 4]);
    expect(answer?.message.type).toBe('points');

    const vertices = (answer?.message as { vertices: Uint8Array } | undefined)?.vertices ?? new Uint8Array();

    expect(vertices.length).toBe(80);
    expect(answer?.transfer).toEqual([vertices.buffer]);
    // Loaded once for every chunk
    points(2);
    await answered(2);
    expect(pointsWasm.init).toHaveBeenCalledTimes(1);
  });

  test('a server turning requests away (429) is asked again after a pause', async () => {
    let calls = 0;

    respond = async () => {
      calls += 1;

      return calls === 1 ? new Response('', { status: 429, headers: { 'Retry-After': '0.01' } }) : partial();
    };
    points(3);

    const [answer] = await answered(1);

    expect(calls).toBe(2);
    expect(answer?.message.type).toBe('points');
  });

  test('a server ignoring the range is an error, its body not read; a decoding failure too', async () => {
    respond = async () => new Response(new Uint8Array(10), { status: 200, headers: { 'Content-Length': '99999' } });
    points(4);

    const [answer] = await answered(1);

    expect(answer?.message).toMatchObject({ type: 'error', id: 4, aborted: false });
    expect(String((answer?.message as { error: string } | undefined)?.error)).toContain('range');
    expect(pointsWasm.decodeCopc).not.toHaveBeenCalled();
    respond = async () => partial();
    pointsWasm.decodeCopc.mockImplementationOnce(() => {
      throw new Error('LAZ chunk: failed to fill whole buffer');
    });
    points(5);
    expect((await answered(2))[1]?.message).toMatchObject({ type: 'error', id: 5 });
  });

  test('an aborted chunk is answered as aborted', async () => {
    respond = ({ init }) =>
      new Promise((_, reject) =>
        init.signal?.addEventListener('abort', () => reject(new DOMException('aborted', 'AbortError'))),
      );
    points(6);
    await new Promise((r) => setTimeout(r, 0));
    send({ type: 'abort', id: 6 });
    expect((await answered(1))[0]?.message).toMatchObject({ type: 'error', id: 6, aborted: true });
  });
});

describe('EPT nodes', () => {
  test("a node's whole file fetched (no range), decoded by the point cloud module, its vertices transferred", async () => {
    const grid = new Float64Array(30);

    respond = async () => new Response(new Uint8Array(70), { status: 200 });
    send({ type: 'pointsFile', id: 40, url: 'ept-data/2-0-2-2.laz', grid, priority: 'low' });

    const [answer] = await answered(1);

    expect(fetches.at(-1)?.url).toBe('ept-data/2-0-2-2.laz');
    expect(fetches.at(-1)?.init.headers).toBeUndefined();
    expect(pointsWasm.decodeLazFile.mock.calls.at(-1)?.[0]?.length).toBe(70);
    expect(pointsWasm.decodeLazFile.mock.calls.at(-1)?.[1]).toBe(grid);
    expect((answer?.message as { vertices: Uint8Array } | undefined)?.vertices.length).toBe(60);

    // A node the server does not have: an error, not points
    respond = async () => new Response('', { status: 404 });
    send({ type: 'pointsFile', id: 41, url: 'ept-data/9-9-9-9.laz', grid });

    const missing = (await answered(2))[1];

    expect(missing?.message.type).toBe('error');
  });
});

describe("LiDAR HD's tiles", () => {
  test('a vector tile of their footprints read by the point cloud module; none where there is no tile', async () => {
    respond = async () => new Response(new Uint8Array(30), { status: 200 });
    send({ type: 'lidarHdTile', id: 60, url: 'lidar/12/2074/1409.pbf', tile: [12, 2074, 1409] });

    const [answer] = await answered(1);

    expect(pointsWasm.readLidarHdTile.mock.calls.at(-1)?.[0]?.length).toBe(30);
    expect([...(pointsWasm.readLidarHdTile.mock.calls.at(-1)?.[1] ?? [])]).toEqual([12, 2074, 1409]);
    expect((answer?.message as { vertices: Uint8Array } | undefined)?.vertices.length).toBe(44);

    // No tile here (404): no file, not an error
    respond = async () => new Response('', { status: 404 });
    send({ type: 'lidarHdTile', id: 61, url: 'lidar/12/0/0.pbf', tile: [12, 0, 0] });

    const none = (await answered(2))[1];

    expect((none?.message as { vertices: Uint8Array } | undefined)?.vertices.length).toBe(0);
  });
});

describe('Potree nodes', () => {
  test('a node fetched by its range of octree.bin, decoded by the point cloud module as its layout says', async () => {
    const [layout, grid] = [Float64Array.of(0, 0.01, 0.01, 0.01, 0, 0, 0, 0, 12), new Float64Array(30)];

    respond = async () => new Response(new Uint8Array(40), { status: 206 });
    send({ type: 'potree', id: 50, url: 'lion/octree.bin', offset: 100, size: 40, layout, grid, count: 2 });

    const [answer] = await answered(1);

    expect(fetches.at(-1)?.init.headers).toEqual({ Range: 'bytes=100-139' });
    expect(pointsWasm.decodePotree.mock.calls.at(-1)?.slice(1)).toEqual([layout, grid, 2]);
    expect((answer?.message as { vertices: Uint8Array } | undefined)?.vertices.length).toBe(40);
    // DEFAULT: the point cloud module; BROTLI: the Potree module, loaded then
    expect(potreeWasm.init).not.toHaveBeenCalled();

    const brotli = Float64Array.of(1, 0.01, 0.01, 0.01, 0, 0, 0, 0, 12);

    send({ type: 'potree', id: 51, url: 'lion/octree.bin', offset: 100, size: 40, layout: brotli, grid, count: 3 });
    await answered(2);
    expect(potreeWasm.init).toHaveBeenCalledWith({ module_or_path: expect.any(Promise) });
    expect(fetches.map(({ url }) => url)).toContain('https://example.org/isard_potree_bg.wasm');
    expect(potreeWasm.decodePotree.mock.calls.at(-1)?.[3]).toBe(3);
  });
});

describe("a raster tile's image", () => {
  // 3 × 3, each pixel's red its index
  const threeByThree = () => new Uint8ClampedArray(Array.from({ length: 9 }).flatMap((_, i) => [i, 0, 0, 255]));

  test('is answered with its four edges as the engine reads them, the bitmap and edges transferred', async () => {
    decodedPixels = threeByThree();
    send({ type: 'image', id: -1, blob: new Blob([new Uint8Array([1])]), size: 3 });

    const [answer] = await answered(1);
    const message = answer?.message as Extract<WorkerReply, { type: 'image' }>;
    const reds = Array.from({ length: 12 }).map((_, i) => message.image.edges[i * 4]);

    // As `raster::blank::edges` (legacy/crates/engine/tests/blank.rs): top and bottom rows, left and right columns
    expect(reds).toEqual([0, 1, 2, 6, 7, 8, 0, 3, 6, 2, 5, 8]);
    expect(answer?.transfer).toEqual([message.image.bitmap, message.image.edges.buffer]);
  });

  test('aborted while it decodes: answered as aborted, its bitmap closed', async () => {
    decodedPixels = threeByThree();
    closedImages = 0;
    send({ type: 'image', id: -2, blob: new Blob([new Uint8Array([1])]), size: 3 });
    send({ type: 'abort', id: -2 });

    const [answer] = await answered(1);

    expect(answer?.message).toMatchObject({ type: 'error', id: -2, aborted: true });
    expect(closedImages).toBe(1);
  });
});

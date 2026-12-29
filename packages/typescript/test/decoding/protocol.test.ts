/** The task worker's side of the protocol (src/decoding/tasks.ts): what it fetches, what it answers */
import { afterAll, beforeEach, describe, expect, mock, test } from 'bun:test';
import { mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import type { TaskReply, TaskRequest } from '../../src/decoding/tasks.ts';
import { errorAskingAgain } from '../../src/util/fetch.ts';
import {
  bitmap,
  colladaWasm,
  dracoWasm,
  ifcWasm,
  ktx2Wasm,
  pointsWasm,
  potreeWasm,
  setGlobals,
  taskOutput,
  tiles3dWasm,
} from '../shared/fakes.ts';

type FetchCall = { url: string; init: RequestInit & { priority?: string } };

let handler: ((event: { data: TaskRequest }) => void) | undefined;
const replies: { message: TaskReply; transfer: Transferable[] }[] = [];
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
  postMessage: (message: TaskReply, transfer: Transferable[] = []) => replies.push({ message, transfer }),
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

const send = (data: TaskRequest) => handler?.({ data });
/** A model's file as a test asks for it: its format (the task's name), its URL (its input), and what the page gives
 * with it */
interface Model {
  url?: string;
  format?: 'glb' | 'collada' | 'ifc';
  images?: Record<string, string>;
  webIfc?: string;
}
const load = (id: number, { url = `${id}.glb`, format = 'glb', ...given }: Model = {}) =>
  send({ type: 'start', id, task: format, input: new TextEncoder().encode(url), given });
/** A 3D Tiles content's task (its input as the engine writes it, opaque here) */
const task = (id: number) => send({ type: 'start', id, task: 'tiles3d', input: new Uint8Array([id]) });
/** Waits for the worker to answer `count` messages */
const answered = async (count: number) => {
  for (let i = 0; i < 100 && replies.length < count; i += 1) await new Promise((r) => setTimeout(r, 0));

  return replies;
};

beforeEach(() => {
  replies.length = 0;
  fetches.length = 0;
  respond = async () => new Response(new Uint8Array([1, 2, 3]));
  tiles3dWasm.runTiles3dTask.mockClear();
  tiles3dWasm.runModelTask.mockClear();
  tiles3dWasm.runTiles3dTask.mockImplementation(async () => taskOutput(1n));
});

describe('decoding worker', () => {
  test('listens to messages; the 3D Tiles module loads with the first tile', async () => {
    expect(handler).toBeFunction();
    // A map without workers in another test of this process may have compiled the module already (`prepare`): where it
    // is loaded from is tested below, on modules of their own
    const compiled = tiles3dWasm.init.mock.calls.length;

    send({
      type: 'modules',
      modules: {
        tiles3d: 'https://example.org/isard_tiles3d_bg.wasm',
        draco: 'https://example.org/isard_draco_bg.wasm',
        ktx2: 'https://example.org/isard_ktx2_bg.wasm',
        collada: 'https://example.org/isard_collada_bg.wasm',
        ifc: 'https://example.org/isard_ifc_bg.wasm',
        points: 'https://example.org/isard_points_bg.wasm',
        potree: 'https://example.org/isard_potree_bg.wasm',
        sog: 'https://example.org/isard_sog_bg.wasm',
        grid: 'https://example.org/isard_grid_bg.wasm',
        vectorTiles: 'https://example.org/isard_vector_tiles_bg.wasm',
      },
      formats: { astc: false, bptc: false, etc: false, s3tc: true },
      keptBytes: 16 << 20,
      requestChannel: 'requests',
    });
    expect(tiles3dWasm.init).toHaveBeenCalledTimes(compiled);
    task(1);
    await answered(1);
    expect(tiles3dWasm.init).toHaveBeenLastCalledWith({ module_or_path: expect.any(Promise) });
    // The point cloud module waits for the first point cloud, the Draco and KTX2 modules for the first tile needing them
    expect(pointsWasm.init).not.toHaveBeenCalled();
    expect(dracoWasm.init).not.toHaveBeenCalled();
    expect(ktx2Wasm.init).not.toHaveBeenCalled();
  });

  test('a module is loaded from the URL the page gave, once', async () => {
    // Modules of its own: none loaded yet, whatever the tests before
    const ownModules = '../../src/decoding/task-modules.ts?own';
    const { setModules, moduleReady }: typeof import('../../src/decoding/task-modules.ts') = await import(ownModules);
    const init = mock(async (input: { module_or_path: Promise<Response | WebAssembly.Module> }) => {
      await input.module_or_path;
    });

    setModules({ tiles3d: 'https://example.org/own/isard_tiles3d_bg.wasm' });
    await Promise.all([moduleReady('tiles3d', init), moduleReady('tiles3d', init)]);
    expect(init).toHaveBeenCalledTimes(1);
    expect(fetches.map(({ url }) => url)).toEqual(['https://example.org/own/isard_tiles3d_bg.wasm']);
  });

  test("a task run in one call of the 3D Tiles module with its abort signal and the GPU's formats", async () => {
    task(2);

    const [answer] = await answered(1);
    const [input, signal, formats, content] = tiles3dWasm.runTiles3dTask.mock.calls.at(-1) ?? [];

    expect(input).toEqual(new Uint8Array([2]));
    expect(signal).toBeInstanceOf(AbortSignal);
    expect(formats).toEqual({ astc: false, bptc: false, etc: false, s3tc: true });
    expect(content).toBeUndefined();
    expect(answer?.message).toEqual({
      type: 'result',
      task: 'tiles3d',
      id: 2,
      words: BigUint64Array.of(1n),
      attached: [],
    });
    expect(answer?.transfer.length).toBe(1);
  });

  test('a content with Draco geometry: its requests decoded by the Draco module, the task run again with them', async () => {
    const content = new Uint8Array([7]);
    const requests = [{ mesh: 0, primitive: 0 }];

    tiles3dWasm.runTiles3dTask.mockImplementationOnce(async () => ({ module: 'draco', content, requests }));
    tiles3dWasm.runTiles3dTask.mockImplementationOnce(async () => taskOutput(3n));
    task(8);

    const [answer] = await answered(1);
    const [input, , , handed, draco] = tiles3dWasm.runTiles3dTask.mock.calls.at(-1) ?? [];

    expect(dracoWasm.init).toHaveBeenCalledTimes(1);
    expect(fetches.map(({ url }) => url)).toContain('https://example.org/isard_draco_bg.wasm');
    expect(dracoWasm.decodeDraco.mock.calls.at(-1)?.[0]).toBe(requests[0]);
    expect(input).toEqual(new Uint8Array([8]));
    expect(handed).toBe(content);
    expect(draco).toEqual([{ mesh: 0, primitive: 0, positions: new Float32Array(3) }]);
    expect(answer?.message).toMatchObject({ type: 'result', task: 'tiles3d', id: 8, words: BigUint64Array.of(3n) });
    expect(ktx2Wasm.init).not.toHaveBeenCalled();
  });

  test('a content with KTX2 images handed to the KTX2 module, its images and levels transferred', async () => {
    tiles3dWasm.runTiles3dTask.mockImplementationOnce(async () => ({
      module: 'ktx2',
      content: new Uint8Array([9]),
      requests: [],
    }));
    task(9);

    const [answer] = await answered(1);

    expect(ktx2Wasm.init).toHaveBeenCalledTimes(1);
    expect(fetches.map(({ url }) => url)).toContain('https://example.org/isard_ktx2_bg.wasm');
    expect(answer?.message).toMatchObject({ type: 'result', task: 'tiles3d', id: 9, attached: [{ format: 0x83f0 }] });
    expect(answer?.transfer.length).toBe(2);
  });

  test('a content with KTX2 images and Draco geometry: run once in the KTX2 module with its decoded geometry', async () => {
    const content = new Uint8Array([9]);
    const requests = [{ mesh: 0, primitive: 0 }];

    tiles3dWasm.runTiles3dTask.mockImplementationOnce(async () => ({ module: 'ktx2', content, requests }));
    ktx2Wasm.runTiles3dTask.mockClear();
    task(10);

    const [answer] = await answered(1);
    const [, , , handed, draco] = ktx2Wasm.runTiles3dTask.mock.calls.at(-1) ?? [];

    expect(dracoWasm.decodeDraco.mock.calls.at(-1)?.[0]).toBe(requests[0]);
    expect(handed).toBe(content);
    expect(draco).toEqual([{ mesh: 0, primitive: 0, positions: new Float32Array(3) }]);
    expect(tiles3dWasm.runTiles3dTask).toHaveBeenCalledTimes(1);
    expect(ktx2Wasm.runTiles3dTask).toHaveBeenCalledTimes(1);
    expect(answer?.message).toMatchObject({ type: 'result', task: 'tiles3d', id: 10, attached: [{ format: 0x83f0 }] });
  });

  test('a failed download is answered as an error, not aborted', async () => {
    tiles3dWasm.runTiles3dTask.mockImplementation(async () => {
      throw new Error('isard: 6.b3dm: HTTP 500');
    });
    task(6);

    const [answer] = await answered(1);

    expect(answer?.message).toEqual({ type: 'error', id: 6, error: 'Error: isard: 6.b3dm: HTTP 500', aborted: false });
  });

  test.each(['never', 'refused', 'slower', 'later'] as const)(
    "a module's failure to ask again '%s' is answered with it",
    async (askAgain) => {
      tiles3dWasm.runTiles3dTask.mockImplementation(async () => {
        throw errorAskingAgain('isard: 6.b3dm: it failed', askAgain);
      });
      task(6);

      const [answer] = await answered(1);

      expect(answer?.message).toMatchObject({ type: 'error', id: 6, askAgain });
    },
  );

  test('an abort cancels that task only, answered as aborted', async () => {
    tiles3dWasm.runTiles3dTask.mockImplementation(
      (_input, signal) =>
        new Promise((_, reject) =>
          signal.addEventListener('abort', () => reject(new DOMException('aborted', 'AbortError'))),
        ),
    );
    task(7);
    task(8);
    await new Promise((r) => setTimeout(r, 0));
    send({ type: 'cancel', id: 7 });

    const [answer] = await answered(1);

    expect(answer?.message).toMatchObject({ type: 'error', id: 7, aborted: true });
    expect(tiles3dWasm.runTiles3dTask.mock.calls.at(-1)?.[1].aborted).toBe(false);
    send({ type: 'cancel', id: 99 });
    send({ type: 'cancel', id: 8 });
    expect((await answered(2))[1]?.message).toMatchObject({ id: 8, aborted: true });
  });

  test("a model's glTF binary downloaded by the worker, run in one call of the 3D Tiles module", async () => {
    tiles3dWasm.runModelTask.mockImplementationOnce(async () => taskOutput(5n, [bitmap()]));
    load(4);

    const [answer] = await answered(1);
    const [input, , content] = tiles3dWasm.runModelTask.mock.calls.at(-1) ?? [];

    expect(new TextDecoder().decode(input)).toBe('4.glb');
    expect(fetches.map(({ url }) => url)).toContain('4.glb');
    expect(content).toEqual(new Uint8Array([1, 2, 3]));
    expect(answer?.message).toMatchObject({ type: 'result', task: 'glb', id: 4, words: BigUint64Array.of(5n) });
    expect(answer?.transfer.length).toBe(2);
  });
});

describe('COLLADA models', () => {
  const DOCUMENT = 'https://example.org/models/house.dae';
  const collada = (id: number, extra: Model = {}) => load(id, { url: DOCUMENT, format: 'collada', ...extra });

  beforeEach(() => {
    colladaWasm.runColladaTask.mockClear();
  });

  test("downloaded by the worker, run in one call of the COLLADA module with the page's textures", async () => {
    const image = bitmap() as unknown as ImageBitmap;

    colladaWasm.runColladaTask.mockImplementationOnce(async () => {
      const words = BigUint64Array.of(6n);

      return { words, images: [image, null], transfer: [words.buffer, image] };
    });
    collada(20, { images: { 'textures/brick.png': 'blob:https://example.org/brick' } });

    const [answer] = await answered(1);
    const [url, content, images, signal] = colladaWasm.runColladaTask.mock.calls.at(-1) ?? [];

    expect(fetches.find(({ url }) => url === DOCUMENT)?.init.priority).toBe('high');
    expect([url, content, images]).toEqual([
      DOCUMENT,
      new Uint8Array([1, 2, 3]),
      { 'textures/brick.png': 'blob:https://example.org/brick' },
    ]);
    expect(signal?.aborted).toBe(false);
    expect(answer?.message).toEqual({
      type: 'result',
      task: 'collada',
      id: 20,
      words: BigUint64Array.of(6n),
      attached: [image, null],
    });
    expect(answer?.transfer).toHaveLength(2);
    // The 3D Tiles module is not needed for it
    expect(tiles3dWasm.runModelTask).not.toHaveBeenCalled();
    expect(fetches.some(({ url }) => url.includes('isard_tiles3d'))).toBe(false);
  });

  test('aborted while the module downloads its textures: answered as aborted', async () => {
    colladaWasm.runColladaTask.mockImplementationOnce(
      (_url, _content, _images, signal) =>
        new Promise<never>((_, reject) =>
          signal.addEventListener('abort', () => reject(new DOMException('aborted', 'AbortError'))),
        ),
    );
    collada(22);
    for (let i = 0; i < 100 && colladaWasm.runColladaTask.mock.calls.length < 1; i += 1) {
      await new Promise((r) => setTimeout(r, 0));
    }
    send({ type: 'cancel', id: 22 });

    const [answer] = await answered(1);

    expect(answer?.message).toMatchObject({ type: 'error', id: 22, aborted: true });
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
  const ifc = (id: number, extra: Model = {}) =>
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
    colladaWasm.runColladaTask.mockClear();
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
      type: 'result',
      task: 'ifc',
      id: 30,
      words: new BigUint64Array(2),
      attached: { storey: 0, summary: '{"storeys":[],"elements":[]}' },
      more: true,
    });
    expect(first?.transfer).toHaveLength(1);
    expect(last?.message).toEqual({
      type: 'result',
      task: 'ifc',
      id: 30,
      words: new BigUint64Array(2),
      attached: { storey: 1 },
      kept: true,
    });
    // Neither the 3D Tiles module nor the COLLADA one is needed for it
    expect(tiles3dWasm.runModelTask).not.toHaveBeenCalled();
    expect(colladaWasm.runColladaTask).not.toHaveBeenCalled();
    send({ type: 'forget', id: 30 });
  });

  test('a storey without geometry is left out, but the last one ends the job', async () => {
    ifcWasm.storeys = [[], [5], []];
    ifc(35);

    const [first, last] = await answered(2);

    expect(first?.message).toMatchObject({ type: 'result', attached: { storey: 1 }, more: true });
    expect(first?.message).toHaveProperty('attached.summary');
    expect(last?.message).toMatchObject({ type: 'result', attached: { storey: 2 }, kept: true });
    expect(last?.message).not.toHaveProperty('attached.summary');
    send({ type: 'forget', id: 35 });
  });

  test("the file kept answers its elements' properties until its model is forgotten, then is closed", async () => {
    ifc(34);
    await answered(2);
    replies.length = 0;
    send({ type: 'start', task: 'ifcProperties', id: -1, model: 34, element: 2 });
    send({ type: 'forget', id: 34 });
    send({ type: 'start', task: 'ifcProperties', id: -2, model: 34, element: 2 });

    const [kept, forgotten] = await answered(2);

    expect(kept?.message).toEqual({
      type: 'result',
      task: 'ifcProperties',
      id: -1,
      attached: '{"Attributes":{"Name":"element 2"}}',
    });
    expect(ifcWasm.free).toHaveBeenCalledTimes(1);
    expect(forgotten?.message).toEqual({ type: 'result', task: 'ifcProperties', id: -2, attached: '{}' });
  });

  test('aborted between two storeys: the next not meshed, answered as aborted, the file closed', async () => {
    ifc(36);
    await answered(1);
    send({ type: 'cancel', id: 36 });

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
    send({ type: 'cancel', id: 31 });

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

    expect(read?.message).toMatchObject({ type: 'result', task: 'ifc', id: 33 });
    send({ type: 'forget', id: 33 });
  });
});

describe("a point cloud's task", () => {
  const input = Uint8Array.of(4, 1, 2);

  beforeEach(() => {
    pointsWasm.runPointCloudTask.mockClear();
    potreeWasm.runPointCloudTask.mockClear();
  });

  test('run by the point cloud module, loaded once with the request rules, its words transferred', async () => {
    send({ type: 'start', task: 'pointCloud', id: 1, input });

    const [answer] = await answered(1);

    expect(pointsWasm.init).toHaveBeenCalledWith({ module_or_path: expect.any(Promise) });
    expect(fetches.map(({ url }) => url)).toContain('https://example.org/isard_points_bg.wasm');
    expect(pointsWasm.setRequestHeaders).toHaveBeenCalled();
    expect(pointsWasm.runPointCloudTask.mock.calls[0]?.[0]).toEqual(input);

    const words = (answer?.message as { words: BigUint64Array } | undefined)?.words ?? new BigUint64Array();

    expect(answer?.message).toMatchObject({ type: 'result', task: 'pointCloud' });
    expect([...words]).toEqual([5n]);
    expect(answer?.transfer).toEqual([words.buffer]);
    send({ type: 'start', task: 'pointCloud', id: 2, input });
    await answered(2);
    expect(pointsWasm.init).toHaveBeenCalledTimes(1);
    // A DEFAULT node, not BROTLI: the Potree module not loaded
    expect(potreeWasm.init).not.toHaveBeenCalled();
  });

  test("a Potree BROTLI node's by the Potree module, loaded then", async () => {
    send({ type: 'start', task: 'pointCloud', id: 3, input: Uint8Array.of(9) });
    await answered(1);
    expect(potreeWasm.init).toHaveBeenCalledWith({ module_or_path: expect.any(Promise) });
    expect(fetches.map(({ url }) => url)).toContain('https://example.org/isard_potree_bg.wasm');
    expect(potreeWasm.runPointCloudTask).toHaveBeenCalledTimes(1);
    expect(pointsWasm.runPointCloudTask).not.toHaveBeenCalled();
  });

  test('a failure is an error; an aborted task is answered as aborted', async () => {
    pointsWasm.runPointCloudTask.mockImplementationOnce(async () => {
      throw new Error('isard: cloud.copc.laz: HTTP 500');
    });
    send({ type: 'start', task: 'pointCloud', id: 4, input });
    expect((await answered(1))[0]?.message).toMatchObject({ type: 'error', id: 4, aborted: false });

    pointsWasm.runPointCloudTask.mockImplementationOnce(
      (_input, signal) =>
        new Promise((_, reject) =>
          signal.addEventListener('abort', () => reject(new DOMException('aborted', 'AbortError'))),
        ),
    );
    send({ type: 'start', task: 'pointCloud', id: 5, input });
    await new Promise((r) => setTimeout(r, 0));
    send({ type: 'cancel', id: 5 });
    expect((await answered(2))[1]?.message).toMatchObject({ type: 'error', id: 5, aborted: true });
  });
});

describe("a raster tile's image", () => {
  // 3 × 3, each pixel's red its index
  const threeByThree = () => new Uint8ClampedArray(Array.from({ length: 9 }).flatMap((_, i) => [i, 0, 0, 255]));

  test('is answered with its four edges as the engine reads them, the bitmap and edges transferred', async () => {
    decodedPixels = threeByThree();
    send({ type: 'start', task: 'image', id: -1, blob: new Blob([new Uint8Array([1])]), size: 3 });

    const [answer] = await answered(1);
    const message = answer?.message as Extract<TaskReply, { task: 'image' }>;
    const reds = Array.from({ length: 12 }).map((_, i) => message.attached.edges[i * 4]);

    // As `raster::blank::edges` (crates/domain/layers/src/xyz/blank.rs): top and bottom rows, left and right columns
    expect(reds).toEqual([0, 1, 2, 6, 7, 8, 0, 3, 6, 2, 5, 8]);
    expect(answer?.transfer).toEqual([message.attached.bitmap, message.attached.edges.buffer]);
  });

  test('aborted while it decodes: answered as aborted, its bitmap closed', async () => {
    decodedPixels = threeByThree();
    closedImages = 0;
    send({ type: 'start', task: 'image', id: -2, blob: new Blob([new Uint8Array([1])]), size: 3 });
    send({ type: 'cancel', id: -2 });

    const [answer] = await answered(1);

    expect(answer?.message).toMatchObject({ type: 'error', id: -2, aborted: true });
    expect(closedImages).toBe(1);
  });
});

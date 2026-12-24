/**
 * What each kind of task gives back, recorded on the decoding workers' former protocol (before slice 27.2a made the
 * workers' protocols one; the Draco, KTX2 and compression cases before slice 27.2c moved them into the 3D Tiles module)
 * and compared since: a task's words, what comes with them (images prepared for the GPU, an image's edges, pixels), how
 * many buffers are transferred, a failure and whether it is an abort. The wasm modules are the shared fakes: what is
 * compared is everything around them (the order of the calls, what is transferred, what an abort answers).
 *
 *   ISARD_RECORD_TASK_RESULTS=1 bun test test/decoding/task-results.test.ts    records the fixture again
 */
import { afterAll, expect, mock, test } from 'bun:test';
import { readFileSync, writeFileSync } from 'node:fs';
import { handleMessage } from '../../src/decoding/task-runner.ts';
import type { TaskReply, TaskRequest } from '../../src/decoding/tasks.ts';
import {
  bitmap,
  colladaWasm,
  ktx2Wasm,
  pointsWasm,
  potreeWasm,
  setGlobals,
  taskOutput,
  tiles3dWasm,
} from '../shared/fakes.ts';

const FIXTURE = new URL('../../../../tests/fixtures/task-results.json', import.meta.url).pathname;

const gridWasm = {
  runGridsTask: mock(async (_input: Uint8Array, _signal: AbortSignal) => BigUint64Array.of(11n, 12n)),
  runStreetWindTask: mock(async (_input: Uint8Array, _signal: AbortSignal) => BigUint64Array.of(13n)),
};

mock.module('../../src/wasm/isard_grid.js', () => ({
  default: async () => ({}),
  runGridsTask: (input: Uint8Array, signal: AbortSignal) => gridWasm.runGridsTask(input, signal),
  runStreetWindTask: (input: Uint8Array, signal: AbortSignal) => gridWasm.runStreetWindTask(input, signal),
  setRequestHeaders: () => undefined,
  setUrlCheck: () => undefined,
}));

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

/** 4 × 4, each pixel's red its index */
const sixteen = () => new Uint8ClampedArray(Array.from({ length: 16 }).flatMap((_, i) => [i, 0, 0, 255]));

const restore = setGlobals({
  fetch: async () => new Response(new Uint8Array([1, 2, 3])),
  createImageBitmap: async () => ({ pixels: sixteen(), close: () => undefined }),
  OffscreenCanvas: FakeCanvas,
});

afterAll(restore);

/** What a task gave, whatever the protocol that carried it */
interface Given {
  words?: BigUint64Array;
  /** What comes with the words, or in their place: prepared images, a raster tile's image and edges, pixels */
  attached?: unknown;
  error?: string;
  aborted?: boolean;
  /** How many buffers and bitmaps the reply transferred */
  transferred: number;
}

/** A task as the test names it: its kind, its input, and for the kinds the page starts itself what it gives */
type Asked =
  | { kind: 'tiles3d' | 'pointCloud' | 'grids' | 'streetWind'; input: Uint8Array<ArrayBuffer> }
  | { kind: 'model'; format: 'glb' | 'collada'; url: string; given?: { images: Record<string, string> } }
  | { kind: 'image' | 'pixels'; blob: Blob; size: number };

let nextId = 9000;

const init = (): void =>
  handleMessage(
    {
      type: 'modules',
      modules: {
        tiles3d: 'https://example.org/isard_tiles3d_bg.wasm',
        draco: 'd.wasm',
        ktx2: 'k.wasm',
        collada: 'c.wasm',
        ifc: 'i.wasm',
        points: 'https://example.org/isard_points_bg.wasm',
        potree: 'https://example.org/isard_potree_bg.wasm',
        sog: 'https://example.org/isard_sog_bg.wasm',
        grid: 'https://example.org/isard_grid_bg.wasm',
      },
      formats: { astc: false, bptc: false, etc: false, s3tc: false },
    },
    () => undefined,
  );

const request = (id: number, asked: Asked): TaskRequest => {
  if (asked.kind === 'model') {
    const input = new TextEncoder().encode(`${asked.format} ${asked.url}`);

    return { type: 'start', id, task: 'model', input, ...(asked.given ? { given: asked.given } : {}) };
  }
  if ('blob' in asked) {
    return { type: 'start', id, task: asked.kind, blob: asked.blob, size: asked.size };
  }

  return { type: 'start', id, task: asked.kind, input: asked.input };
};

const given = (reply: TaskReply, transferred: number): Given => {
  if (reply.type === 'error') return { error: reply.error, aborted: reply.aborted, transferred };

  return {
    ...('words' in reply ? { words: reply.words } : {}),
    ...('attached' in reply && reply.attached !== undefined ? { attached: reply.attached } : {}),
    transferred,
  };
};

/** Runs a task to its reply; `started` is called once it is started (to cancel it) */
const run = (asked: Asked, started?: (cancel: () => void) => void): Promise<Given> =>
  new Promise((resolve) => {
    const id = nextId++;

    handleMessage(request(id, asked), (reply, transfer = []) => resolve(given(reply, transfer.length)));
    started?.(() => handleMessage({ type: 'cancel', id }, () => undefined));
  });

/** A value as JSON holds it: words as decimal strings, bytes as numbers, a bitmap by its name */
const plain = (value: unknown): unknown => {
  if (value instanceof BigUint64Array) return Array.from(value, String);
  if (ArrayBuffer.isView(value)) return Array.from(value as Uint8Array);
  if (Array.isArray(value)) return value.map(plain);
  if (value && typeof value === 'object') {
    if ('close' in value) return 'bitmap';

    return Object.fromEntries(Object.entries(value).map(([key, v]) => [key, plain(v)]));
  }

  return value;
};

const untilAborted = (_input: Uint8Array, signal: AbortSignal) =>
  new Promise<BigUint64Array<ArrayBuffer>>((_, reject) => {
    signal.addEventListener('abort', () => reject(new DOMException('aborted', 'AbortError')));
  });

test('each kind of task gives what it gave before the two protocols became one', async () => {
  const results: Record<string, unknown> = {};
  const record = async (name: string, task: Promise<Given>) => {
    results[name] = plain(await task);
  };

  init();

  const texture = { format: 0x83f0, levels: [{ width: 4, height: 4, data: new Uint8Array(8) }] };
  const words = (...values: bigint[]) => {
    const output = taskOutput(0n);

    output.words = BigUint64Array.from(values);
    output.transfer = [output.words.buffer];

    return output;
  };
  const withImages = (output: ReturnType<typeof taskOutput>, images: object[]) => {
    const withThem = taskOutput(0n, images);

    return { ...withThem, words: output.words, transfer: [output.words.buffer, ...withThem.transfer.slice(1)] };
  };

  tiles3dWasm.runTiles3dTask.mockImplementationOnce(async () => withImages(words(7n, 8n), [bitmap()]));
  await record("a 3D Tiles content, its tile's image a bitmap", run({ kind: 'tiles3d', input: Uint8Array.of(1) }));

  tiles3dWasm.runTiles3dTask.mockImplementationOnce(async () => words(3n));
  await record('a 3D Tiles content with nothing at its URL', run({ kind: 'tiles3d', input: Uint8Array.of(2) }));

  tiles3dWasm.runTiles3dTask.mockImplementationOnce(async () => {
    throw new Error('HTTP 500');
  });
  await record('a 3D Tiles content whose download fails', run({ kind: 'tiles3d', input: Uint8Array.of(3) }));

  // Draco geometry, a KTX2 image, an opaque image to compress: in the 3D Tiles module since slice 27.2c, a content
  // with Draco or KTX2 handed to the module built with them
  tiles3dWasm.runTiles3dTask.mockImplementationOnce(async () => ({
    module: 'ktx2',
    content: Uint8Array.of(1),
    requests: [],
  }));
  ktx2Wasm.runTiles3dTask.mockImplementationOnce(async () => withImages(words(1n, 9n), [texture]));
  await record(
    'a 3D Tiles content with Draco geometry and a KTX2 image',
    run({ kind: 'tiles3d', input: Uint8Array.of(5) }),
  );

  tiles3dWasm.runTiles3dTask.mockImplementationOnce(async () => withImages(words(10n), [bitmap()]));
  await record(
    "a 3D Tiles content asking for compression, its image's sides not multiples of 4: a bitmap",
    run({ kind: 'tiles3d', input: Uint8Array.of(6) }),
  );

  tiles3dWasm.runModelTask.mockImplementationOnce(async () => ({
    module: 'draco',
    content: Uint8Array.of(1),
    requests: [{}],
  }));
  tiles3dWasm.runModelTask.mockImplementationOnce(async () => words(1n, 6n));
  await record(
    'a glTF binary model with Draco geometry',
    run({ kind: 'model', format: 'glb', url: 'https://example.org/d.glb' }),
  );

  tiles3dWasm.runModelTask.mockImplementationOnce(async () => withImages(words(5n), [bitmap()]));
  await record('a glTF binary model', run({ kind: 'model', format: 'glb', url: 'https://example.org/a.glb' }));

  colladaWasm.colladaImages.mockImplementation(() => []);
  await record('a COLLADA model', run({ kind: 'model', format: 'collada', url: 'https://example.org/a.dae' }));

  // A COLLADA document's textures: one the page gave, one next to the document, one not there (left empty)
  const fetched: string[] = [];
  const textures: Record<string, number[]> = {};
  const fetchBefore = globalThis.fetch;
  const bodies: Record<string, number[]> = {
    'https://example.org/models/a.dae': [1, 2, 3],
    'blob:https://example.org/given': [7],
    'https://example.org/models/tex/b.png': [8, 9],
  };

  globalThis.fetch = (async (url: string | URL | Request) => {
    const href = String(url instanceof Request ? url.url : url);
    const body = bodies[href];

    fetched.push(href);

    return body ? new Response(Uint8Array.from(body)) : new Response(null, { status: 404 });
  }) as typeof fetch;
  colladaWasm.colladaImages.mockImplementationOnce(() => ['a.png', 'tex/b.png', 'missing.png']);
  colladaWasm.decodeCollada.mockImplementationOnce((_document, paths, images) => {
    paths.forEach((path, i) => {
      textures[path] = Array.from(images[i] ?? []);
    });

    return BigUint64Array.of(4n, 2n);
  });
  await record(
    'a COLLADA model with textures',
    run({
      kind: 'model',
      format: 'collada',
      url: 'https://example.org/models/a.dae',
      given: { images: { 'a.png': 'blob:https://example.org/given' } },
    }),
  );
  globalThis.fetch = fetchBefore;
  results['a COLLADA model with textures, fetched'] = fetched.toSorted();
  results['a COLLADA model with textures, its textures'] = textures;

  await record("a point cloud's node", run({ kind: 'pointCloud', input: Uint8Array.of(4, 1, 2) }));
  potreeWasm.runPointCloudTask.mockImplementation(async () => BigUint64Array.of(6n));
  await record("a Potree BROTLI node's", run({ kind: 'pointCloud', input: Uint8Array.of(9, 1, 2) }));

  pointsWasm.runPointCloudTask.mockImplementationOnce(untilAborted);
  await record(
    "a point cloud's node cancelled",
    run({ kind: 'pointCloud', input: Uint8Array.of(4) }, (cancel) => setTimeout(cancel, 5)),
  );

  await record('a file of grids', run({ kind: 'grids', input: Uint8Array.of(1) }));
  await record("a street wind layer's square", run({ kind: 'streetWind', input: Uint8Array.of(1) }));
  gridWasm.runGridsTask.mockImplementationOnce(async () => {
    throw new Error('not a GRIB2 file');
  });
  await record('a file of grids that is none', run({ kind: 'grids', input: Uint8Array.of(2) }));

  const blob = new Blob([new Uint8Array([1])]);

  await record("a raster tile's image and its edges", run({ kind: 'image', blob, size: 4 }));
  await record("an image's pixels", run({ kind: 'pixels', blob, size: 4 }));

  if (process.env.ISARD_RECORD_TASK_RESULTS) writeFileSync(FIXTURE, `${JSON.stringify(results, null, 2)}\n`);

  expect(results).toEqual(JSON.parse(readFileSync(FIXTURE, 'utf8')));
});

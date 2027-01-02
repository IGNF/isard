/** The page's pool of task workers (src/decoding/task-pool.ts): where a task goes, what follows its replies */

import { afterAll, afterEach, beforeEach, describe, expect, mock, spyOn, test } from 'bun:test';
import { copyFile, mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';
import { TaskPool, type TaskTaker, taskHost } from '../../src/decoding/task-pool.ts';
import type { TaskReply, TaskRequest, WorkerMessage } from '../../src/decoding/tasks.ts';
import type { Engine } from '../../src/generated/wasm/isard_webgpu.js';
import { REQUEST_CHANNEL } from '../../src/util/request-timing.ts';
import { setGlobals } from '../shared/fakes.ts';

/** A worker stand-in that keeps the messages it gets, and what each transferred */
class FakeWorker {
  static all: FakeWorker[] = [];
  messages: TaskRequest[] = [];
  transfers: Transferable[][] = [];
  terminated = false;
  onmessage: ((event: MessageEvent<WorkerMessage>) => void) | null = null;
  onerror: ((event: ErrorEvent) => void) | null = null;
  onmessageerror: (() => void) | null = null;

  constructor(
    readonly url: string | URL,
    readonly options: WorkerOptions,
  ) {
    FakeWorker.all.push(this);
  }

  postMessage(message: TaskRequest, transfer: Transferable[] = []) {
    this.messages.push(message);
    this.transfers.push(transfer);
  }

  terminate() {
    this.terminated = true;
  }

  reply(data: WorkerMessage) {
    this.onmessage?.({ data } as MessageEvent<WorkerMessage>);
  }

  /** Fails: to load, or once it said `started` by an error nobody caught in it; returns whether the default handling was prevented */
  crash(message = 'boom'): boolean {
    let prevented = false;

    this.onerror?.({
      message,
      preventDefault() {
        prevented = true;
      },
    } as ErrorEvent);

    return prevented;
  }

  /** The tasks it was started, by their numbers */
  started(): number[] {
    return this.messages.flatMap((m) => (m.type === 'start' ? [m.id] : []));
  }

  /** The messages it got of one type */
  got<T extends TaskRequest['type']>(type: T): Extract<TaskRequest, { type: T }>[] {
    return this.messages.filter((m): m is Extract<TaskRequest, { type: T }> => m.type === type);
  }
}

const restore = setGlobals({ Worker: FakeWorker });

afterAll(restore);

const modules = {
  tiles3d: 'tiles3d.wasm',
  draco: 'draco.wasm',
  ktx2: 'ktx2.wasm',
  collada: 'collada.wasm',
  ifc: 'ifc.wasm',
  points: 'points.wasm',
  potree: 'potree.wasm',
  sog: 'sog.wasm',
  grid: 'grid.wasm',
  vectorTiles: 'https://example.org/isard_vector_tiles_bg.wasm',
};
const formats = { astc: true, bptc: false, etc: false, s3tc: true };
const words = BigUint64Array.of(1n);
/** A task's input, as the engine writes it (opaque here) */
const input = () => new Uint8Array([1]);

const pool = (size = 2) => new TaskPool('decoder.js', size, 'decoder.page.js', modules, formats);
const signal = () => new AbortController().signal;
const worker = (i: number) => FakeWorker.all[i] as FakeWorker;
/** A taker that keeps what it is given */
const taker = () => {
  const taken = { results: [] as TaskReply[], errors: [] as Error[] };
  const take: TaskTaker = {
    result: (answer) => taken.results.push(answer),
    failed: (error) => taken.errors.push(error),
  };

  return { taken, take };
};
const nobody: TaskTaker = { result: () => undefined, failed: () => undefined };
const bitmap = () => {
  const image = {
    closed: false,
    close: () => {
      image.closed = true;
    },
  };

  return image as unknown as ImageBitmap & { closed: boolean };
};

beforeEach(() => {
  FakeWorker.all = [];
});

describe('workers', () => {
  test('start with the first task, each told where the modules are and what the GPU reads', () => {
    const tasks = pool(3);

    expect(FakeWorker.all).toHaveLength(0);
    tasks.start({ task: 'tiles3d', input: input() }, nobody);
    expect(FakeWorker.all).toHaveLength(3);
    expect(worker(0).options).toEqual({ type: 'module' });
    FakeWorker.all.forEach((w) => {
      // Each of 3 workers keeps its share of the 192 MB of source tiles
      expect(w.messages[0]).toEqual({
        type: 'modules',
        modules,
        formats,
        keptBytes: 64 << 20,
        requestChannel: REQUEST_CHANNEL,
      });
    });
  });

  test("a task's message carries its number, its name and its input, the input's buffer transferred", () => {
    const tasks = pool(1);
    const bytes = input();
    const request = tasks.start({ task: 'pointCloud', input: bytes }, nobody);

    expect(worker(0).got('start')).toEqual([{ type: 'start', id: request, task: 'pointCloud', input: bytes }]);
    expect(worker(0).transfers.at(-1)).toEqual([bytes.buffer]);
  });

  test('tasks go to the least busy worker; a last reply frees its worker, one with more to come does not', () => {
    const tasks = pool(2);
    const a = tasks.start({ task: 'tiles3d', input: input() }, nobody);
    const b = tasks.start({ task: 'tiles3d', input: input() }, nobody);

    expect(worker(0).started()).toEqual([a]);
    expect(worker(1).started()).toEqual([b]);
    worker(1).reply({ type: 'result', id: b, task: 'ifc', words, more: true });

    const c = tasks.start({ task: 'tiles3d', input: input() }, nobody);

    expect(worker(0).started()).toEqual([a, c]);
    worker(0).reply({ type: 'result', id: a, task: 'tiles3d', words, attached: [] });
    worker(0).reply({ type: 'result', id: c, task: 'tiles3d', words, attached: [] });

    const d = tasks.start({ task: 'tiles3d', input: input() }, nobody);

    expect(worker(0).started()).toEqual([a, c, d]);
  });

  test('a worker a large file made outgrow is stopped once idle, the next task starting another there', () => {
    const tasks = pool(1);
    const file = tasks.start({ task: 'pointCloud', input: input() }, nobody);
    const tile = tasks.start({ task: 'pointCloud', input: input() }, nobody);

    worker(0).reply({ type: 'result', id: file, task: 'pointCloud', words, outgrown: true });
    // Its other task goes to its end
    expect(worker(0).terminated).toBe(false);
    worker(0).reply({ type: 'result', id: tile, task: 'pointCloud', words, outgrown: true });
    expect(worker(0).terminated).toBe(true);
    expect(FakeWorker.all).toHaveLength(1);

    const next = tasks.start({ task: 'pointCloud', input: input() }, nobody);

    expect(FakeWorker.all).toHaveLength(2);
    expect(worker(1).started()).toEqual([next]);
    worker(1).reply({ type: 'result', id: next, task: 'pointCloud', words });
    expect(worker(1).terminated).toBe(false);
  });

  test('a worker outgrown that keeps an IFC file is stopped once the file is let go', () => {
    const tasks = pool(1);
    const model = tasks.start({ task: 'ifc', input: input() }, nobody);

    worker(0).reply({ type: 'result', id: model, task: 'ifc', words, kept: true, outgrown: true });
    expect(worker(0).terminated).toBe(false);
    tasks.forget(model);
    expect(worker(0).terminated).toBe(true);
  });

  test('the tasks of one affinity key go to the same worker, whatever its load', () => {
    const tasks = pool(3);
    const key = 7n;
    const same = [1, 2, 3].map(() => tasks.start({ task: 'tiles3d', input: input() }, nobody, { affinity: key }));

    expect(worker(0).started()).toEqual(same);
    expect(worker(1).started()).toEqual([]);
  });

  test('the keys of a row of tiles are shared among the workers in turn, each key then staying with its own', () => {
    const tasks = pool(4);
    // Keys as the engine packs them: the row in the low bits, so the same remainder for the whole row
    const row = Array.from({ length: 8 }, (_, x) => (14n << 58n) | (BigInt(8298 + x) << 29n) | 5634n);
    const start = (affinity: bigint) => tasks.start({ task: 'tiles3d', input: input() }, nobody, { affinity });
    const first = row.map(start);
    const again = row.map(start);

    [0, 1, 2, 3].forEach((w) => {
      expect(worker(w).started()).toEqual([first, again].flatMap((ids) => ids.filter((_, x) => x % 4 === w)));
    });
  });

  test('a state broadcast goes to every worker, and to those that start later', () => {
    const late = pool(2);
    const state = Uint8Array.of(9);

    late.broadcast('tiles3d', 3, state);
    expect(FakeWorker.all).toHaveLength(0);
    late.start({ task: 'tiles3d', input: input() }, nobody);
    expect(worker(1).got('broadcast')).toEqual([{ type: 'broadcast', task: 'tiles3d', version: 3, state }]);
    late.broadcast('tiles3d', 4, state);
    expect(
      worker(0)
        .got('broadcast')
        .map((m) => m.version),
    ).toEqual([3, 4]);
  });
});

describe('workers started ahead', () => {
  /** The smallest WebAssembly module: its magic number and version, nothing in it */
  const emptyModule = Uint8Array.of(0, 0x61, 0x73, 0x6d, 1, 0, 0, 0);
  const told = (w: FakeWorker) => w.got('vectorTilesModule').map((m) => m.module);
  const answers = (response: () => Response) => {
    const download = spyOn(globalThis, 'fetch').mockImplementation((async () => response()) as unknown as typeof fetch);

    return { download, settled: () => new Promise((resolve) => setTimeout(resolve, 5)) };
  };

  afterEach(() => {
    mock.restore();
  });

  test('start at once; the vector tiles module, downloaded and compiled once by the page, is given to all of them', async () => {
    const { download, settled } = answers(() => new Response(emptyModule));
    const tasks = pool(2);

    tasks.loadVectorTilesAhead();
    tasks.loadVectorTilesAhead();
    expect(FakeWorker.all).toHaveLength(2);
    FakeWorker.all.forEach((w) => {
      expect(w.messages.map((m) => m.type)).toEqual(['modules', 'vectorTilesModule']);
      expect(told(w)).toEqual(['coming']);
    });
    await settled();
    expect(download).toHaveBeenCalledTimes(1);

    const [, module] = told(worker(0));

    expect(module).toBeInstanceOf(WebAssembly.Module);
    expect(told(worker(1))[1]).toBe(module);
  });

  test('a worker started in the place of a lost one is given the module too', async () => {
    const { download, settled } = answers(() => new Response(emptyModule));
    const tasks = pool(1);

    tasks.loadVectorTilesAhead();
    await settled();
    worker(0).reply({ type: 'started' });
    tasks.start({ task: 'tiles3d', input: input() }, nobody);
    worker(0).crash();
    tasks.start({ task: 'tiles3d', input: input() }, nobody);
    expect(told(worker(1))).toEqual(told(worker(0)).slice(1));
    expect(download).toHaveBeenCalledTimes(1);
  });

  test('a module the page cannot have is left to each worker', async () => {
    const { settled } = answers(() => new Response(null, { status: 404 }));
    const tasks = pool(2);

    tasks.loadVectorTilesAhead();
    await settled();
    expect(FakeWorker.all.map(told)).toEqual([
      ['coming', 'failed'],
      ['coming', 'failed'],
    ]);
  });

  test('nothing is loaded ahead in the page, nor once every worker failed', () => {
    const inPage = pool(0);

    inPage.loadVectorTilesAhead();
    expect(FakeWorker.all).toHaveLength(0);

    const tasks = pool(1);

    tasks.start({ task: 'tiles3d', input: input() }, nobody);
    worker(0).crash();
    tasks.loadVectorTilesAhead();
    expect(FakeWorker.all).toHaveLength(1);
    expect(worker(0).got('vectorTilesModule')).toEqual([]);
  });
});

describe('the state of one layer', () => {
  const state = Uint8Array.of(9);

  test('broadcast under its key goes to every worker, and to those that start later, each layer its own', () => {
    const tasks = pool(2);

    tasks.broadcast('vectors', 1, state, 7);
    tasks.broadcast('vectors', 2, state, 7);
    tasks.broadcast('vectors', 5, state, 8);
    expect(FakeWorker.all).toHaveLength(0);
    tasks.start({ task: 'tiles3d', input: input() }, nobody);
    FakeWorker.all.forEach((w) => {
      // The last state of each layer, not the ones it replaced
      expect(w.got('broadcast')).toEqual([
        { type: 'broadcast', task: 'vectors', version: 2, state, key: 7 },
        { type: 'broadcast', task: 'vectors', version: 5, state, key: 8 },
      ]);
    });
  });

  test('forgotten: by every worker, once, and not given to those that start later', () => {
    const tasks = pool(1);

    tasks.broadcast('place', 1, state, 3);
    tasks.start({ task: 'tiles3d', input: input() }, nobody);
    tasks.forgetLayerState('place', 3);
    tasks.forgetLayerState('place', 3);
    expect(worker(0).got('broadcast').slice(1)).toEqual([
      { type: 'broadcast', task: 'place', key: 3, version: 0, state: null },
    ]);

    const late = pool(1);

    late.broadcast('place', 1, state, 4);
    late.forgetLayerState('place', 4);
    late.start({ task: 'tiles3d', input: input() }, nobody);
    expect(worker(1).got('broadcast')).toEqual([]);
  });
});

describe("a vector tile's task", () => {
  test('transfers its input and the tiles covering it', () => {
    const tasks = pool(1);
    const bytes = input();
    const covered = Float64Array.of(1, 2, 3);

    tasks.start({ task: 'vectors', key: 1, input: bytes, covered, priority: 'low' }, nobody);
    expect(worker(0).transfers.at(-1)).toEqual([bytes.buffer, covered.buffer]);
    tasks.start({ task: 'vectors', key: 1, input: bytes, priority: 'low' }, nobody);
    expect(worker(0).transfers.at(-1)).toEqual([bytes.buffer]);
  });
});

describe('the tiles of files', () => {
  /** The worker a task went to, and the task */
  const lastStarted = () =>
    FakeWorker.all
      .flatMap((w, index) => w.got('start').map((asked) => ({ index, asked })))
      .sort((a, b) => b.asked.id - a.asked.id)[0] ?? { index: -1, asked: { id: -1 } };

  test("a COG's tile: an image or its values, undefined where the file has none", async () => {
    const tasks = pool(1);
    const image = bitmap();
    const values = { values: new Float32Array(4), width: 2, height: 2 };
    const answers = [image, values, undefined].map(async (attached) => {
      const tile = tasks.cogTile('cog://https://example.org/a.tif/3/5/6', { min: 0 }, 'auto', signal());
      const { asked } = lastStarted();

      expect(asked).toMatchObject({ task: 'cog', url: 'cog://https://example.org/a.tif/3/5/6', read: { min: 0 } });
      worker(0).reply({ type: 'result', id: asked.id, task: 'cog', attached });

      return tile;
    });

    expect(await Promise.all(answers)).toEqual([image, values, undefined]);
  });

  test("a COG's tiles go by blocks of 4 × 4 of a level to the same worker", () => {
    const tasks = pool(3);
    const workerOf = (level: number, column: number, row: number) => {
      void tasks.cogTile(`cog://https://example.org/a.tif/${level}/${column}/${row}`, {}, 'auto', signal());

      return lastStarted().index;
    };
    const block = [workerOf(5, 8, 4), workerOf(5, 11, 7), workerOf(5, 9, 6)];

    expect(new Set(block).size).toBe(1);
    // Some other blocks go elsewhere: not everything on one worker
    expect(new Set([0, 4, 8, 12, 16, 20].map((column) => workerOf(5, column, 4))).size).toBeGreaterThan(1);
  });

  test("a NITF image's tiles all go to the worker of their file, its picture resolved, undefined past the image", async () => {
    const tasks = pool(3);
    const file = 'nitf://https://example.org/a.ntf/0';
    const first = tasks.nitfTile(`${file}/2/1/1`, 'high', signal());
    const { index, asked } = lastStarted();
    const picture = new Uint8Array(4);

    expect(asked).toMatchObject({ task: 'nitfTile', url: `${file}/2/1/1`, priority: 'high' });
    worker(index).reply({ type: 'result', id: asked.id, task: 'nitfTile', attached: picture });
    expect(await first).toBe(picture);

    const past = tasks.nitfTile(`${file}/9/300/7`, 'auto', signal());
    const other = lastStarted();

    expect(other.index).toBe(index);
    worker(index).reply({ type: 'result', id: other.asked.id, task: 'nitfTile', attached: undefined });
    expect(await past).toBeUndefined();
  });

  test('a signal aborted already: rejected as cancelled, no worker started', async () => {
    const tasks = pool(1);
    const controller = new AbortController();

    controller.abort();
    expect(await tasks.cogTile('cog://a.tif/0/0/0', {}, 'auto', controller.signal).catch((e: Error) => e.name)).toBe(
      'AbortError',
    );
    expect(await tasks.nitfTile('nitf://a.ntf/0/0/0/0', 'auto', controller.signal).catch((e: Error) => e.name)).toBe(
      'AbortError',
    );
    expect(await tasks.run({ task: 'tiles3d', input: input() }, controller.signal).catch((e: Error) => e.name)).toBe(
      'AbortError',
    );
    expect(FakeWorker.all).toHaveLength(0);
  });
});

describe('replies', () => {
  test("a result goes to its task's taker, each part of a task that goes on too; an error fails it", () => {
    const tasks = pool(1);
    const model = taker();
    const failing = taker();
    const a = tasks.start({ task: 'ifc', input: input() }, model.take);
    const b = tasks.start({ task: 'pointCloud', input: input() }, failing.take);

    worker(0).reply({ type: 'result', id: a, task: 'ifc', words, attached: { storey: 0 }, more: true });
    worker(0).reply({ type: 'result', id: a, task: 'ifc', words, attached: { storey: 1 } });
    worker(0).reply({ type: 'error', id: b, error: 'HTTP 500', aborted: false });

    expect(model.taken.results).toHaveLength(2);
    expect(failing.taken.errors.map(String)).toEqual(['Error: HTTP 500']);
  });

  test('replies to unknown or ended tasks are ignored', () => {
    const tasks = pool(1);
    const { taken, take } = taker();
    const a = tasks.start({ task: 'pointCloud', input: input() }, take);

    worker(0).reply({ type: 'result', id: a, task: 'pointCloud', words });
    worker(0).reply({ type: 'result', id: a, task: 'pointCloud', words });
    worker(0).reply({ type: 'result', id: 999_999, task: 'pointCloud', words });
    expect(taken.results).toHaveLength(1);
  });
});

describe('cancel', () => {
  test("a signal's listener goes once its task ended, by a result or an error", async () => {
    const tasks = pool(1);
    const lasting = signal();
    const [added, removed] = [spyOn(lasting, 'addEventListener'), spyOn(lasting, 'removeEventListener')];
    const runs = [1, 2].map(() => tasks.run({ task: 'tiles3d', input: input() }, lasting));
    const [a = 0, b = 0] = worker(0).started();

    worker(0).reply({ type: 'result', id: a, task: 'tiles3d', words, attached: [] });
    worker(0).reply({ type: 'error', id: b, error: 'HTTP 500', aborted: false });
    await Promise.allSettled(runs);
    expect(added).toHaveBeenCalledTimes(2);
    expect(removed.mock.calls.map(([, listener]) => listener)).toEqual(
      added.mock.calls.map(([, listener]) => listener),
    );
  });

  test('goes to the worker running the task, only while it runs; its taker is told with an AbortError', () => {
    const tasks = pool(2);
    const { taken, take } = taker();
    const a = tasks.start({ task: 'tiles3d', input: input() }, take);

    tasks.cancel(a);
    expect(worker(0).got('cancel')).toEqual([{ type: 'cancel', id: a }]);
    expect(worker(1).got('cancel')).toEqual([]);
    worker(0).reply({ type: 'error', id: a, error: 'AbortError', aborted: true });
    expect(taken.errors.map((e) => e.name)).toEqual(['AbortError']);
    tasks.cancel(a);
    expect(worker(0).got('cancel')).toHaveLength(1);
  });

  test('a result that crossed the cancellation is let go: its bitmaps closed, what the worker kept forgotten', () => {
    const tasks = pool(1);
    const { taken, take } = taker();
    const image = bitmap();
    const a = tasks.start({ task: 'glb', input: input() }, take);

    tasks.cancel(a);
    worker(0).reply({ type: 'result', id: a, task: 'glb', words, attached: [image, null], kept: true });
    expect(image.closed).toBe(true);
    expect(worker(0).got('forget')).toEqual([{ type: 'forget', id: a }]);
    expect(taken.results).toEqual([]);
    expect(taken.errors.map((e) => e.name)).toEqual(['AbortError']);
  });
});

describe('what a worker keeps for a task', () => {
  test('is asked of that worker, and forgotten once', async () => {
    const tasks = pool(2);
    const busy = tasks.start({ task: 'tiles3d', input: input() }, nobody);
    const model = tasks.start({ task: 'ifc', input: input() }, nobody);

    expect(worker(0).started()).toEqual([busy]);
    worker(1).reply({ type: 'result', id: model, task: 'ifc', words, attached: { storey: 0 }, kept: true });

    const properties = tasks.ifcProperties(model, 12);
    const [asked] = worker(1).got('start').slice(-1);

    expect(asked).toMatchObject({ task: 'ifcProperties', model, element: 12 });
    worker(1).reply({ type: 'result', id: asked?.id ?? 0, task: 'ifcProperties', attached: '{"a":1}' });
    expect(await properties).toBe('{"a":1}');

    tasks.forget(model);
    tasks.forget(model);
    expect(worker(1).got('forget')).toEqual([{ type: 'forget', id: model }]);
    expect(await tasks.ifcProperties(model, 12)).toBe('{}');
  });
});

describe('failures', () => {
  test('a worker whose script never ran fails its tasks only, with a hint, and is not started again', () => {
    const tasks = pool(2);
    const [first, second] = [taker(), taker()];

    tasks.start({ task: 'tiles3d', input: input() }, first.take);
    tasks.start({ task: 'tiles3d', input: input() }, second.take);
    expect(worker(0).crash('not found')).toBe(true);
    expect(first.taken.errors[0]?.message).toContain('decoder.js failed: not found');
    expect(first.taken.errors[0]?.message).toContain('workerUrl');
    expect(second.taken.errors).toEqual([]);
    expect(worker(0).terminated).toBe(true);

    const next = tasks.start({ task: 'tiles3d', input: input() }, nobody);

    expect(worker(1).started()).toContain(next);
    expect(FakeWorker.all).toHaveLength(2);
  });

  describe('of a worker whose script ran (an error nobody caught: a trap of one of its modules)', () => {
    test("its tasks fail and it is stopped; the page's next COG tile goes to a new worker in its place", async () => {
      const tasks = pool(3);
      const url = 'cog://https://example.org/a.tif/5/8/4';
      const tile = tasks.cogTile(url, {}, 'auto', signal());
      const place = FakeWorker.all.findIndex((w) => w.started().length > 0);

      worker(place).reply({ type: 'started' });
      worker(place).crash('unreachable');
      await expect(tile).rejects.toThrow('decoder.js failed: unreachable');
      expect(worker(place).terminated).toBe(true);
      // Nothing started before a task needs it: a worker that always fails restarts at the pace of the tasks
      expect(FakeWorker.all).toHaveLength(3);

      const again = tasks.cogTile(url, {}, 'auto', signal());
      const [asked] = worker(3).got('start');

      expect(asked).toMatchObject({ task: 'cog', url });
      worker(3).reply({ type: 'result', id: asked?.id ?? 0, task: 'cog', attached: undefined });
      expect(await again).toBeUndefined();
      // The other workers kept their places, and the new one its own: no fifth worker
      void tasks.cogTile(url, {}, 'auto', signal());
      expect(worker(3).started()).toHaveLength(2);
      expect(FakeWorker.all).toHaveLength(4);
      expect(FakeWorker.all.filter((w) => w.terminated)).toHaveLength(1);
    });

    test('the new worker is told what the first was, the states as last broadcast, those of the pause too', () => {
      const tasks = pool(1);
      const [first, last] = [Uint8Array.of(1), Uint8Array.of(2)];

      tasks.broadcast('vectors', 1, first, 7);
      tasks.start({ task: 'tiles3d', input: input() }, nobody);
      worker(0).reply({ type: 'started' });
      worker(0).crash();
      tasks.broadcast('vectors', 2, last, 7);
      tasks.start({ task: 'tiles3d', input: input() }, nobody);
      expect(worker(1).messages.map((m) => m.type)).toEqual(['modules', 'broadcast', 'start']);
      expect(worker(1).got('broadcast')).toEqual([
        { type: 'broadcast', task: 'vectors', version: 2, state: last, key: 7 },
      ]);
    });

    test('its place counts as idle, and a reply it had sent changes nothing', () => {
      const tasks = pool(2);
      const lost = taker();
      const [a] = [1, 2, 3].map(() => tasks.start({ task: 'tiles3d', input: input() }, lost.take));

      worker(0).reply({ type: 'started' });
      worker(0).crash();
      expect(lost.taken.errors).toHaveLength(2);

      const next = tasks.start({ task: 'tiles3d', input: input() }, nobody);

      expect(worker(2).started()).toEqual([next]);
      worker(0).reply({ type: 'result', id: a ?? 0, task: 'tiles3d', words, attached: [] });
      expect(lost.taken.results).toEqual([]);
      // One task on each of the two workers: the next goes to the first of them, the one after to the other
      tasks.start({ task: 'tiles3d', input: input() }, nobody);
      tasks.start({ task: 'tiles3d', input: input() }, nobody);
      expect([worker(1).started().length, worker(2).started().length]).toEqual([2, 2]);
    });

    test("an IFC model's file it kept: the properties being read fail, those asked later say so, until it is forgotten", async () => {
      const tasks = pool(1);
      const model = tasks.start({ task: 'ifc', input: input() }, nobody);

      worker(0).reply({ type: 'started' });
      worker(0).reply({ type: 'result', id: model, task: 'ifc', words, attached: { storey: 0 }, kept: true });

      const properties = tasks.ifcProperties(model, 12);

      worker(0).crash('unreachable');
      await expect(properties).rejects.toThrow('unreachable');
      await expect(tasks.ifcProperties(model, 12)).rejects.toThrow('went with the worker that kept its file');
      tasks.forget(model);
      expect(await tasks.ifcProperties(model, 12)).toBe('{}');
    });
  });

  test('an unreadable message fails the worker too', () => {
    const tasks = pool(1);
    const { taken, take } = taker();

    tasks.start({ task: 'tiles3d', input: input() }, take);
    worker(0).onmessageerror?.();
    expect(taken.errors[0]?.message).toContain('unreadable');
  });

  test('with every worker failed, tasks fail later (not within their start) and no worker restarts', async () => {
    const tasks = pool(1);

    tasks.start({ task: 'tiles3d', input: input() }, nobody);
    worker(0).crash();

    const { taken, take } = taker();

    tasks.start({ task: 'tiles3d', input: input() }, take);
    expect(taken.errors).toEqual([]);
    await Promise.resolve();
    expect(taken.errors[0]?.message).toContain('decoder.js failed');
    expect(FakeWorker.all).toHaveLength(1);
  });
});

describe('destroy', () => {
  test('terminates the workers; the tasks in flight end as cancelled, not as failures to report', async () => {
    const tasks = pool(2);
    const { taken, take } = taker();

    tasks.start({ task: 'tiles3d', input: input() }, take);

    const run = tasks.run({ task: 'tiles3d', input: input() });

    tasks.destroy();
    expect(FakeWorker.all.every((w) => w.terminated)).toBe(true);
    expect(taken.errors[0]?.message).toContain('destroyed');
    expect(taken.errors[0]?.name).toBe('AbortError');
    expect(await run.catch((error: unknown) => error instanceof DOMException && error.name)).toBe('AbortError');
  });

  test('starts no worker again: a task asked after it ends as cancelled', async () => {
    const tasks = pool(2);

    tasks.destroy();
    expect(await tasks.run({ task: 'tiles3d', input: input() }).catch((e: Error) => e.name)).toBe('AbortError');
    expect(FakeWorker.all).toHaveLength(0);
  });
});

describe("raster tiles' images", () => {
  const blob = new Blob([new Uint8Array([1])]);

  test('go to a worker and resolve with the image and its edges', async () => {
    const tasks = pool(1);
    const decoded = tasks.decodeImage(blob, 256, new AbortController().signal);
    const [asked] = worker(0).got('start');
    const image = { bitmap: bitmap(), edges: new Uint8Array(4) };

    expect(asked).toMatchObject({ task: 'image', blob, size: 256 });
    worker(0).reply({ type: 'result', id: asked?.id ?? 0, task: 'image', attached: image });
    expect(await decoded).toBe(image);
  });

  test("a relief's pixels go to a worker as data and resolve with the bytes", async () => {
    const tasks = pool(1);
    const read = tasks.decodePixels(blob, 256, new AbortController().signal);
    const [asked] = worker(0).got('start');
    const pixels = new Uint8Array(4);

    expect(asked).toMatchObject({ task: 'pixels', blob, size: 256 });
    worker(0).reply({ type: 'result', id: asked?.id ?? 0, task: 'pixels', attached: pixels });
    expect(await read).toBe(pixels);
  });

  test("their signal cancels the worker's task, the promise rejecting; one aborted already is not sent", async () => {
    const tasks = pool(1);
    const controller = new AbortController();
    const decoded = tasks.decodeImage(blob, 256, controller.signal);

    await Promise.resolve();

    const [asked] = worker(0).got('start');

    controller.abort();
    expect(worker(0).got('cancel')).toEqual([{ type: 'cancel', id: asked?.id ?? 0 }]);
    worker(0).reply({ type: 'error', id: asked?.id ?? 0, error: 'AbortError', aborted: true });
    await expect(decoded).rejects.toThrow('aborted');
    await expect(tasks.decodeImage(blob, 256, controller.signal)).rejects.toThrow('aborted');
    await Promise.resolve();
    expect(worker(0).got('start')).toHaveLength(1);
  });

  test('with every worker failed: null, the engine decoding them in the page, the failure said once', async () => {
    const tasks = pool(1);
    const warn = spyOn(console, 'warn').mockImplementation(() => undefined);

    tasks.start({ task: 'tiles3d', input: input() }, nobody);
    worker(0).crash();
    expect(await tasks.decodeImage(blob, 256, new AbortController().signal)).toBeNull();
    expect(await tasks.decodeImage(blob, 256, new AbortController().signal)).toBeNull();
    expect(await tasks.decodePixels(blob, 256, new AbortController().signal)).toBeNull();
    expect(warn).toHaveBeenCalledTimes(1);
    warn.mockRestore();
  });
});

test('the same block of several files is spread over the workers', () => {
  const tasks = pool(4);

  for (let file = 0; file < 16; file += 1) {
    tasks.cogTile(`cog://https://example.org/${file}.tif/3/4/4`, {}, 'auto', signal()).catch(() => undefined);
  }

  expect(FakeWorker.all.filter((w) => w.started().length > 0).length).toBeGreaterThan(1);
});

describe('without workers', () => {
  test('the tasks run in the page, from their file loaded with the first one; no feature file is read there', async () => {
    const tasks = pool(0);

    expect(tasks.inPage).toBe(true);
    expect(
      await tasks.readFeatures({ url: 'a.geojson', format: 'geojson' }, 'points', {} as WebAssembly.Module),
    ).toBeNull();
    expect(FakeWorker.all).toHaveLength(0);
  });

  test('a task goes to the page, which is told what a worker is told, and its result comes back', async () => {
    const runner = new URL('./page-runner-stand-in.ts', import.meta.url).href;
    const { messages } = await import('./page-runner-stand-in.ts');
    const tasks = new TaskPool('decoder.js', 0, runner, modules, formats);
    const state = Uint8Array.of(9);

    tasks.broadcast('tiles3d', 2, state);

    const result = await tasks.run({ task: 'pointCloud', input: new Uint8Array(8) });

    expect(result).toMatchObject({ task: 'pointCloud', words: new BigUint64Array(1) });
    expect(messages.map((m) => m.type)).toEqual(['modules', 'broadcast', 'start']);
    expect(FakeWorker.all).toHaveLength(0);
  });

  test('a pool destroyed gives up its task in the page', async () => {
    const runner = new URL('./page-runner-stand-in.ts', import.meta.url).href;
    const { messages } = await import('./page-runner-stand-in.ts');
    const tasks = new TaskPool('decoder.js', 0, runner, modules, formats);
    const from = messages.length;
    // The stand-in answers no tile
    const tile = tasks.cogTile('cog://https://example.org/a.tif/0/0/0', {}, 'auto', signal()).catch((e: Error) => e);

    await Bun.sleep(0);
    tasks.destroy();
    await tile;
    await Bun.sleep(0);
    expect(messages.slice(from).map((m) => m.type)).toEqual(['modules', 'start', 'cancel']);
  });

  test('a file of the tasks that does not load fails the task that asked for it; the next task loads it again', async () => {
    const folder = await mkdtemp(join(tmpdir(), 'isard-runner-'));
    const file = join(folder, 'runner.ts');
    const tasks = new TaskPool('decoder.js', 0, pathToFileURL(file).href, modules, formats);

    await expect(tasks.run({ task: 'pointCloud', input: input() })).rejects.toThrow('runner.ts');
    await Bun.sleep(0);
    await copyFile(new URL('./page-runner-stand-in.ts', import.meta.url), file);
    expect(await tasks.run({ task: 'pointCloud', input: new Uint8Array(8) })).toMatchObject({ task: 'pointCloud' });
    await rm(folder, { recursive: true });
  });
});

describe("the engine's tasks", () => {
  /** The engine's side: its host on a pool of one worker, and what the engine is called with for its models */
  const hosted = () => {
    const tasks = pool(1);
    const engine = { taskArrived: mock(), taskFailed: mock() };
    const host = taskHost(tasks, engine as unknown as Engine, { given: () => undefined, requests: new Map() });

    return { tasks, engine, host };
  };
  const started = (i: number) => worker(0).started()[i] as number;

  test('a result goes to the answer its task was started with, its images beside its words', () => {
    const { engine, host } = hosted();
    const [tile, nodes] = [mock(), mock()];
    const image = bitmap();

    // Two kinds of task may have the same number
    host.start('tiles3d', 4, input(), undefined, true, tile);
    host.start('pointCloud', 4, input(), undefined, true, nodes);
    worker(0).reply({ type: 'result', id: started(1), task: 'pointCloud', words });
    worker(0).reply({ type: 'result', id: started(0), task: 'tiles3d', words, attached: [image, null] });
    expect(nodes.mock.calls).toEqual([[4, words, undefined]]);
    expect(tile.mock.calls).toEqual([[4, words, [image, null]]]);
    expect(image.closed).toBe(false);
    expect(engine.taskArrived).not.toHaveBeenCalled();
  });

  test('a failure goes to the same answer, after the start', async () => {
    const { tasks, engine, host } = hosted();
    const answer = mock();

    host.start('grids', 1, input(), undefined, true, answer);
    worker(0).reply({ type: 'error', id: started(0), error: 'HTTP 500', aborted: false });
    expect(answer.mock.calls).toEqual([[1, undefined, undefined, 'Error: HTTP 500']]);
    // No worker any more: told all the same, never within the engine's own call
    tasks.destroy();
    host.start('grids', 2, input(), undefined, true, answer);
    expect(answer).toHaveBeenCalledTimes(1);
    await Bun.sleep(0);
    expect(answer).toHaveBeenCalledTimes(2);
    expect(engine.taskFailed).not.toHaveBeenCalled();
  });

  test('a task cancelled as its engine goes (a GPU lost, a map destroyed) is never answered, its images closed', () => {
    const { tasks, host } = hosted();
    const answer = mock();
    const image = bitmap();

    host.start('tiles3d', 1, input(), undefined, true, answer);
    host.start('streetWind', 2, input(), undefined, true, answer);
    host.cancel('tiles3d', 1);
    host.cancel('streetWind', 2);
    worker(0).reply({ type: 'result', id: started(0), task: 'tiles3d', words, attached: [image] });
    tasks.destroy();
    expect(image.closed).toBe(true);
    expect(answer).not.toHaveBeenCalled();
  });

  test("a map destroyed with a task in flight tells its answer, which the engine's promises wait for", () => {
    const { tasks, host } = hosted();
    const answer = mock();

    host.start('grids', 1, input(), undefined, true, answer);
    tasks.destroy();
    expect(answer.mock.calls).toEqual([[1, undefined, undefined, 'AbortError: isard: the task workers are destroyed']]);
  });
});

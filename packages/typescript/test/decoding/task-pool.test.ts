/** The page's pool of task workers (src/decoding/task-pool.ts): where a task goes, what follows its replies */
import { afterAll, beforeEach, describe, expect, spyOn, test } from 'bun:test';
import { TaskPool, type TaskTaker } from '../../src/decoding/task-pool.ts';
import type { TaskReply, TaskRequest } from '../../src/decoding/tasks.ts';
import { setGlobals } from '../shared/fakes.ts';

/** A worker stand-in that keeps the messages it gets, and what each transferred */
class FakeWorker {
  static all: FakeWorker[] = [];
  messages: TaskRequest[] = [];
  transfers: Transferable[][] = [];
  terminated = false;
  onmessage: ((event: MessageEvent<TaskReply>) => void) | null = null;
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

  reply(data: TaskReply) {
    this.onmessage?.({ data } as MessageEvent<TaskReply>);
  }

  /** Fails to load; returns whether the default handling was prevented */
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
      expect(w.messages[0]).toEqual({ type: 'modules', modules, formats, keptBytes: 64 << 20 });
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

  test('the tasks of one affinity key go to the same worker, whatever its load', () => {
    const tasks = pool(3);
    const key = 7n;
    const same = [1, 2, 3].map(() => tasks.start({ task: 'tiles3d', input: input() }, nobody, { affinity: key }));

    expect(worker(1).started()).toEqual(same);
    expect(worker(0).started()).toEqual([]);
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
  test('a worker that fails fails its tasks only, with a hint, and leaves the pool', () => {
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
  test('terminates the workers and fails the tasks in flight', () => {
    const tasks = pool(2);
    const { taken, take } = taker();

    tasks.start({ task: 'tiles3d', input: input() }, take);
    tasks.destroy();
    expect(FakeWorker.all.every((w) => w.terminated)).toBe(true);
    expect(taken.errors[0]?.message).toContain('destroyed');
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
    expect(decoded).rejects.toThrow('aborted');
    expect(tasks.decodeImage(blob, 256, controller.signal)).rejects.toThrow('aborted');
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

describe('without workers', () => {
  test('the tasks run in the page, from their file loaded with the first one; no feature file is read there', async () => {
    const tasks = pool(0);

    expect(tasks.inPage).toBe(true);
    expect(
      await tasks.readFeatures({ url: 'a.geojson', format: 'geojson' }, 'points', {} as WebAssembly.Module),
    ).toBeNull();
    expect(FakeWorker.all).toHaveLength(0);
  });
});

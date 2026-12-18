import { describe, expect, spyOn, test } from 'bun:test';
import { vectorTilesModule } from '../../src/decoding/basemap/module.ts';
import type { BasemapRequest, BasemapResponse } from '../../src/decoding/basemap/protocol.ts';
import { BasemapWorkers, type PoolWorker, rendererKey, tilePriority, workerIndex } from '../../src/map/workerpool.ts';

/** A worker stand-in that keeps the messages it gets */
class FakeWorker {
  messages: BasemapRequest[] = [];
  terminated = false;
  onmessage: PoolWorker['onmessage'] = null;
  onerror: PoolWorker['onerror'] = null;
  onmessageerror: PoolWorker['onmessageerror'] = null;
  /** The page's geodesy module (`loadGeodesy`), once compiled */
  geodesy?: WebAssembly.Module;
  /** Where the modules are, as the pool said when it started the worker (whatever map another test left it) */
  modules?: string;
  postMessage(message: BasemapRequest) {
    if (message.type === 'geodesy') this.geodesy = message.module;
    else if (message.type === 'modules') this.modules = message.url;
    else this.messages.push(message);
  }
  terminate() {
    this.terminated = true;
  }
  /** Answers a request */
  reply(data: BasemapResponse) {
    this.onmessage?.call(this as unknown as Worker, { data } as MessageEvent<BasemapResponse>);
  }
  /** Fails to load */
  crash() {
    this.onerror?.call(this as unknown as Worker, { message: 'boom', preventDefault() {} } as ErrorEvent);
  }
}

const pool = (count: number) => {
  const workers: FakeWorker[] = [];
  const p = new BasemapWorkers(count, 'worker.js', () => {
    const w = new FakeWorker();

    workers.push(w);

    return w as unknown as PoolWorker;
  });

  return { p, workers };
};

const work = { type: 'vectors', key: 'k', input: new Uint8Array() } as const;
const lastId = (w: FakeWorker) => {
  const m = w.messages.at(-1);

  return m && 'id' in m ? m.id : -1;
};

describe('pool keys and workers', () => {
  test('renderer keys are unique across the VectorTiles of a pool', () => {
    const { p } = pool(1);
    const [a, b] = [p.namespace(), p.namespace()];

    expect(a).not.toBe(b);
    expect(rendererKey(a, 0)).not.toBe(rendererKey(b, 0));
    expect(rendererKey(a, 0)).not.toBe(rendererKey(a, 1));
  });

  test('a vector tile always goes to the same worker, within the pool', () => {
    (
      [
        [3, 4, 5],
        [14, 8300, 5600],
        [0, 0, 0],
      ] as const
    ).forEach(([z, x, y]) => {
      const i = workerIndex(z, x, y, 3);

      expect(i).toBe(workerIndex(z, x, y, 3));
      expect(i).toBeGreaterThanOrEqual(0);
      expect(i).toBeLessThan(3);
    });
  });
});

describe('pool requests', () => {
  test('answers go to their request; ids are unique across owners', async () => {
    const { p, workers } = pool(1);
    const w = workers[0] as FakeWorker;
    const a = p.request(w as unknown as PoolWorker, work, {});
    const ida = lastId(w);
    const b = p.request(w as unknown as PoolWorker, work, {});
    const idb = lastId(w);

    expect(ida).not.toBe(idb);
    w.reply({ id: idb, missing: true });
    w.reply({ id: ida, error: 'nope' });
    expect(await b).toEqual({ id: idb, missing: true });
    await expect(a).rejects.toThrow('nope');
    expect(p.size).toBe(0);
  });

  test('the first malformed vector tile reported once, whichever worker met it; every one an error', async () => {
    const { p, workers } = pool(2);
    const warn = spyOn(console, 'warn').mockImplementation(() => undefined);
    const asked = workers.map((w) => [w, p.request(w as unknown as PoolWorker, work, {}), lastId(w)] as const);

    asked.forEach(([w, , id]) => {
      w.reply({ id, error: `isard: the vector tile ${id} is malformed`, malformed: true });
    });
    await Promise.all(asked.map(([, request]) => expect(request).rejects.toThrow('is malformed')));
    expect(warn).toHaveBeenCalledTimes(1);
    warn.mockRestore();
  });

  test('cancel stops the requests of one owner only, and tells the worker', async () => {
    const { p, workers } = pool(1);
    const w = workers[0] as FakeWorker;
    const [mine, other] = [{}, {}];
    const a = p.request(w as unknown as PoolWorker, work, mine);
    const ida = lastId(w);
    const b = p.request(w as unknown as PoolWorker, work, other);
    const idb = lastId(w);

    p.cancel(mine);
    await expect(a).rejects.toThrow('destroyed');
    expect(w.messages).toContainEqual({ type: 'abort', id: ida });
    expect(w.terminated).toBe(false);
    w.reply({ id: idb, missing: true });
    expect(await b).toEqual({ id: idb, missing: true });
  });

  test('an abort signal rejects its request once', async () => {
    const { p, workers } = pool(1);
    const w = workers[0] as FakeWorker;
    const controller = new AbortController();
    const a = p.request(w as unknown as PoolWorker, work, {}, controller.signal);
    const id = lastId(w);

    controller.abort();
    await expect(a).rejects.toThrow('aborted');
    expect(w.messages).toContainEqual({ type: 'abort', id });
    // A late answer is ignored
    w.reply({ id, missing: true });
    expect(p.size).toBe(0);
  });

  test('a failed worker fails its requests, not the others', async () => {
    const { p, workers } = pool(2);
    const [w0, w1] = workers as [FakeWorker, FakeWorker];
    const a = p.request(w0 as unknown as PoolWorker, work, {});
    const b = p.request(w1 as unknown as PoolWorker, work, {});
    const idb = lastId(w1);

    w0.crash();
    await expect(a).rejects.toThrow('basemapWorkerUrl');
    w1.reply({ id: idb, missing: true });
    expect(await b).toEqual({ id: idb, missing: true });
  });

  test('a worker that died before answering hands its tiles to the others; with none left, requests fail at once', async () => {
    const { p, workers } = pool(2);
    const [w0, w1] = workers as [FakeWorker, FakeWorker];
    // A tile of each worker
    const tiles = [0, 1, 2, 3, 4, 5, 6, 7].map((x) => [10, x, 3] as const);
    const of0 = tiles.find(([z, x, y]) => p.worker(z, x, y) === (w0 as unknown as PoolWorker));

    expect(of0).toBeDefined();
    w0.crash();

    const [z, x, y] = of0 ?? [0, 0, 0];

    expect(p.worker(z, x, y)).toBe(w1 as unknown as PoolWorker);
    // A request still sent to it fails at once, not never
    await expect(p.request(w0 as unknown as PoolWorker, work, {})).rejects.toThrow('basemapWorkerUrl');
    w1.crash();
    await expect(p.request(p.worker(z, x, y), work, {})).rejects.toThrow('basemapWorkerUrl');
  });

  test('a worker that answered once and then errs is kept', async () => {
    const { p, workers } = pool(1);
    const w = workers[0] as FakeWorker;
    const a = p.request(w as unknown as PoolWorker, work, {});

    w.reply({ id: lastId(w), missing: true });
    await a;
    w.crash();

    const b = p.request(w as unknown as PoolWorker, work, {});

    w.reply({ id: lastId(w), missing: true });
    expect(await b).toEqual({ id: lastId(w), missing: true });
  });

  test('broadcast reaches every worker; terminate stops them and fails what is pending', async () => {
    const { p, workers } = pool(3);

    p.broadcast({ type: 'drop', key: 'v0:r0' });
    workers.forEach((w) => {
      expect(w.messages).toEqual([{ type: 'drop', key: 'v0:r0' }]);
    });

    const a = p.request(workers[0] as unknown as PoolWorker, work, {});

    p.terminate();
    await expect(a).rejects.toThrow('destroyed');
    workers.forEach((w) => {
      expect(w.terminated).toBe(true);
    });
    await expect(p.request(workers[0] as unknown as PoolWorker, work, {})).rejects.toThrow('destroyed');
  });
});

describe("the modules' location", () => {
  /** A pool started while the page knows where the vector tiles module is (`GeoMap` sets it), or not */
  const startedWith = (url: string | undefined) => {
    const before = vectorTilesModule.url;

    if (url === undefined) delete vectorTilesModule.url;
    else vectorTilesModule.url = url;

    const started = pool(2);

    if (before === undefined) delete vectorTilesModule.url;
    else vectorTilesModule.url = before;

    return started;
  };

  test('each worker is told where the modules are as it starts: a map without vector tiles reads files in them too', () => {
    const { p, workers } = startedWith('https://example.org/isard_vector_tiles_bg.wasm');
    const signal = new AbortController().signal;

    expect(workers.map((w) => w.modules)).toEqual([
      'https://example.org/isard_vector_tiles_bg.wasm',
      'https://example.org/isard_vector_tiles_bg.wasm',
    ]);

    // The works of the files' tiles say nothing of it themselves, a COG's and a NITF image's alike
    void p.cogTile('cog://https://example.org/a.tif/0/1/2', {}, signal, {}).catch(() => undefined);
    void p.nitfTile('nitf://https://example.org/a.ntf/0/3/1/2', 'auto', signal, {}).catch(() => undefined);

    const works = workers.flatMap((w) => w.messages).filter((m) => m.type === 'cog' || m.type === 'nitfTile');

    expect(works).toHaveLength(2);
    works.forEach((work) => {
      expect(work).not.toHaveProperty('module');
    });
    p.terminate();
  });

  test('nothing sent where the page does not know it', () => {
    const { p, workers } = startedWith(undefined);

    expect(workers.map((w) => w.modules)).toEqual([undefined, undefined]);
    p.terminate();
  });
});

describe('tilePriority', () => {
  const camera = { center: [0, 0] as [number, number], zoom: 4 };

  test('high near the center, low far away or finer than the view', () => {
    // Level 5 tiles cover zoom 4; the center is at tile (16, 16)
    expect(tilePriority(5, 16, 16, camera)).toBe('high');
    expect(tilePriority(5, 18, 16, camera)).toBe('auto');
    expect(tilePriority(5, 25, 16, camera)).toBe('low');
    expect(tilePriority(8, 128, 128, camera)).toBe('low');
  });

  test('across the antimeridian, the short way', () => {
    expect(tilePriority(5, 0, 16, { center: [179, 0], zoom: 4 })).toBe('high');
  });
});

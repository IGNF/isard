/** The pool the tasks of a map's tiles run on (src/map/engines.ts, `MapEngines.tileTasks`): the map's own, shared by
 * its vector tiles, or one of another count of workers */

import { afterAll, beforeEach, describe, expect, test } from 'bun:test';
import { keptShare, type TaskRequest } from '../../src/decoding/tasks.ts';
import { defaultWorkerCount, type EngineClass } from '../../src/engine-loader.ts';
import { MapEngines } from '../../src/map/engines.ts';
import { REQUEST_CHANNEL } from '../../src/util/request-timing.ts';
import { setGlobals } from '../shared/fakes.ts';

/** A worker stand-in that keeps the messages it gets */
class FakeWorker {
  static all: FakeWorker[] = [];
  messages: TaskRequest[] = [];
  terminated = false;

  constructor() {
    FakeWorker.all.push(this);
  }

  postMessage(message: TaskRequest) {
    this.messages.push(message);
  }

  terminate() {
    this.terminated = true;
  }
}

const restore = setGlobals({ Worker: FakeWorker });

afterAll(restore);
beforeEach(() => {
  FakeWorker.all = [];
});

/** A quality of at most 2 workers, keeping 64 MB of source tiles together */
const QUALITY = { workers: 2, cachedMegabytes: 64 };
/** The workers of the map's own pool at that quality, on this machine */
const SHARED = defaultWorkerCount(QUALITY.workers);
/** The engines of a map (no engine is made here: its class is never called) */
const engines = (workers?: number | false) =>
  new MapEngines({} as EngineClass, workers === undefined ? {} : { workers }, () => QUALITY);

describe("the pool of a map's tiles' tasks", () => {
  test("is the map's, the same for each of its vector tiles, its workers started by who uses it", () => {
    const map = engines();
    const [first, second] = [map.tileTasks(), map.tileTasks(SHARED)];

    expect(first.own).toBe(false);
    expect(second).toEqual({ pool: first.pool, own: false });
    // A map without tiles of the kind starts no worker
    expect(FakeWorker.all).toHaveLength(0);
    first.pool.loadVectorTilesAhead();
    expect(FakeWorker.all).toHaveLength(SHARED);
    // Each worker keeps its share of the megabytes of the map's quality
    expect(FakeWorker.all[0]?.messages[0]).toMatchObject({
      type: 'modules',
      keptBytes: keptShare(SHARED, QUALITY.cachedMegabytes),
      requestChannel: REQUEST_CHANNEL,
    });
  });

  test("another count of workers than the map's: a pool of its own each time, for who asked to stop", () => {
    const map = engines();
    const shared = map.tileTasks();
    const [three, again] = [map.tileTasks(SHARED + 1), map.tileTasks(SHARED + 1)];

    expect(three.own).toBe(true);
    expect(three.pool).not.toBe(shared.pool);
    expect(again.pool).not.toBe(three.pool);
    three.pool.loadVectorTilesAhead();
    expect(FakeWorker.all).toHaveLength(SHARED + 1);
  });

  test('never runs in the page: at least one worker, even for a map without workers', () => {
    const { pool } = engines(false).tileTasks(0);

    expect(pool.inPage).toBe(false);
    pool.loadVectorTilesAhead();
    expect(FakeWorker.all).toHaveLength(1);
  });

  test("once the map is destroyed: its pool's workers stopped, no other pool started", () => {
    const map = engines();
    const { pool } = map.tileTasks();

    pool.loadVectorTilesAhead();
    map.destroy();
    expect(FakeWorker.all.every((worker) => worker.terminated)).toBe(true);
    expect(() => map.tileTasks()).toThrow('the map was destroyed');
    expect(() => map.tileTasks(SHARED + 1)).toThrow('the map was destroyed');
  });
});

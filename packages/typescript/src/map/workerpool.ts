/** The pool of basemap workers the vector tiles share: a vector tile always goes to the same worker (its decoded copy
 * kept there), the requests of an owner cancelled together, the renderers broadcast to every worker */

import { type Job, SOURCE_CACHE } from '../cartography/resample.ts';
import type { BasemapRequest, BasemapResponse, BasemapWork, Priority } from '../decoding/basemap/protocol.ts';
import { assetUrl } from '../engine-loader.ts';
import { crsDefinitionsAfter, onGeodesy } from '../geodesy/module.ts';
import type { PngEncoding } from '../relief/terrain.ts';
import { mercatorX, mercatorY } from '../util/geo.ts';
import { hasRules, onRequestRules, requestRules } from '../util/requests.ts';
import type { Camera } from '../wasm/isard_webgpu.js';
import type { GridDescription } from '../weather/grid-module.ts';

/** Default size of a basemap worker pool: cores - 1, 1 to `most` (4 by default, fewer at a lower quality) */
export const defaultWorkerCount = (most = 4): number => {
  return Math.min(most, Math.max(1, (typeof navigator !== 'undefined' ? navigator.hardwareConcurrency || 2 : 2) - 1));
};

/** Default URL of the basemap worker: in the page's assets folder (`isard/vite`), else next to the module */
export const defaultWorkerUrl = (assetsUrl?: string | URL): string | URL => {
  return assetUrl('basemap.worker.js', undefined, assetsUrl);
};

/** Fetch priority of a raster tile drawn by the workers: 'high' near the center of the view, at the current zoom or
 * coarser; 'low' far from it or finer (prefetch); 'auto' between */
export const tilePriority = (z: number, x: number, y: number, camera: Pick<Camera, 'center' | 'zoom'>): Priority => {
  // A raster tile of level z covers the map at zoom z - 1
  if (z - 1 > camera.zoom + 1) return 'low';

  const n = 2 ** z;
  const [lon, lat] = camera.center;
  const cx = mercatorX(lon) * n;
  const cy = mercatorY(lat) * n;
  // Across the antimeridian, the short way
  const along = Math.abs(x + 0.5 - cx) % n;
  const dx = Math.min(along, n - along);
  const d = Math.hypot(dx, y + 0.5 - cy);

  if (d <= 1.5) return 'high';

  return d >= 4 ? 'low' : 'auto';
};

/** The worker of a vector tile among `count`: always the same one */
export const workerIndex = (vz: number, vx: number, vy: number, count: number): number => {
  // Unsigned: every worker gets its share
  return ((Math.imul(vx, 73856093) ^ Math.imul(vy, 19349663) ^ vz) >>> 0) % Math.max(1, count);
};

/** The worker-side key of a renderer: unique across the `VectorTiles` sharing a pool */
export const rendererKey = (namespace: string, n: number): string => {
  return `${namespace}:r${n}`;
};

/** What the pool needs of a worker (a `Worker`, or a stand-in in tests) */
export type PoolWorker = Pick<Worker, 'postMessage' | 'terminate' | 'onmessage' | 'onerror' | 'onmessageerror'>;

/**
 * @internal Workers drawing vector tiles, shared by the `VectorTiles` of a map: each vector tile always goes to the
 * same worker, which keeps it decoded for every style drawn from it. Requests are tracked one by one, with their
 * owner, so that one `VectorTiles` going away cancels its own requests only.
 */
export class BasemapWorkers {
  private readonly workers: [PoolWorker, ...PoolWorker[]];
  private readonly pending = new Map<
    number,
    { resolve: (r: BasemapResponse) => void; reject: (e: Error) => void; worker: PoolWorker; owner: object }
  >();
  private next = 1;
  /** The workers that answered once (they loaded), and those that failed before: dead, their error given at once to
   * any request still sent their way */
  private readonly answered = new WeakSet<PoolWorker>();
  private readonly dead = new Map<PoolWorker, Error>();
  /** Whether a malformed vector tile was reported: the first one only, whichever worker and layer met it (the others
   * fail as it does, asked for again later) */
  private malformedReported = false;
  /** The worker the next file of grids goes to, in turn */
  private turn = 0;
  private namespaces = 0;
  /** How many of the CRSs the page registered by a proj4 definition the workers were sent (`crsDefinitionsAfter`) */
  private crsDefinitionsSent = 0;
  private terminated = false;
  /** Stops following the page's request rules */
  private readonly unfollow: () => void;

  constructor(
    readonly count: number,
    readonly url: string | URL,
    create: (url: string | URL) => PoolWorker = (u) => new Worker(u, { type: 'module' }),
  ) {
    const start = (): PoolWorker => {
      const worker = create(url);

      // The geodesy module the page compiled, once a CRS has (its bundle has not the bytes): before any request of
      // that CRS, messages arriving in order
      onGeodesy((module) => {
        worker.postMessage({ type: 'geodesy', module } satisfies BasemapRequest);
      });

      worker.onmessage = ({ data }: MessageEvent<BasemapResponse>) => {
        this.answered.add(worker);

        const p = this.pending.get(data.id);

        if (!p) return;
        this.pending.delete(data.id);
        if ('error' in data) {
          if (data.malformed && !this.malformedReported) {
            this.malformedReported = true;
            console.warn(`${data.error} (the next malformed tiles not reported)`);
          }
          p.reject(new Error(data.error));
        } else p.resolve(data);
      };
      // A worker that fails to load (a bundler serving it from elsewhere) or to read a message fails its requests; one
      // that never answered is dead: its tiles go to the others, and with none left every request fails at once
      worker.onerror = (event) => {
        event.preventDefault();

        const error = this.fail(
          worker,
          `the vector basemap worker ${url} failed${event.message ? `: ${event.message}` : ''}`,
        );

        if (!this.answered.has(worker)) this.dead.set(worker, error);
      };
      worker.onmessageerror = () => this.fail(worker, `the vector basemap worker ${url} sent an unreadable message`);

      const rules = requestRules();

      if (hasRules(rules)) worker.postMessage({ type: 'requests', rules } satisfies BasemapRequest);

      return worker;
    };

    this.workers = [start(), ...Array.from({ length: Math.max(1, count) - 1 }, start)];
    this.unfollow = onRequestRules((rules) => {
      this.workers.forEach((w) => {
        w.postMessage({ type: 'requests', rules } satisfies BasemapRequest);
      });
    });
  }

  /** A prefix for the renderer keys of one `VectorTiles` */
  namespace(): string {
    return `v${this.namespaces++}`;
  }

  /** Requests in progress */
  get size(): number {
    return this.pending.size;
  }

  /** Rejects the requests of a failed worker, with the error returned */
  private fail(worker: PoolWorker, message: string): Error {
    const error = new Error(
      `isard: ${message}. If a bundler moves the worker, give its URL in the \`basemapWorkerUrl\` option (see "With a bundler" in the guide)`,
    );

    this.pending.forEach((p, id) => {
      if (p.worker !== worker) return;
      this.pending.delete(id);
      p.reject(error);
    });

    return error;
  }

  /** The worker of a vector tile: always the same one, or the next living one if it died */
  worker(vz: number, vx: number, vy: number): PoolWorker {
    return this.living(workerIndex(vz, vx, vy, this.workers.length));
  }

  /** The worker at `index`, or the next one that has not died (the first one when all have) */
  private living(index: number): PoolWorker {
    const { workers } = this;
    const at = (k: number) => workers[(index + k) % workers.length] ?? workers[0];
    const k = workers.findIndex((_, k) => !this.dead.has(at(k)));

    return at(Math.max(0, k));
  }

  /** Sends a message to every worker (a renderer, or its removal, or where the vector tiles module is) */
  broadcast(
    message: Extract<
      BasemapRequest,
      { type: 'init' } | { type: 'drop' } | { type: 'vectorTilesModule' } | { type: 'vectorStyle' }
    >,
  ): void {
    if (this.terminated) return;

    // A renderer tells the workers how many they are: they share the decoded tiles' budget
    const sent = message.type === 'init' ? { ...message, workers: this.workers.length } : message;

    // A sprite image is copied to each worker (structured clone)
    this.workers.forEach((w) => {
      w.postMessage(sent);
    });
  }

  /** The CRSs the page registered by a proj4 definition since the last request, as their parameters, to every worker
   * ahead of it (messages arrive in order): a CRS registered by its definition is reprojected in the workers too */
  private sendCrsDefinitions(): void {
    const definitions = crsDefinitionsAfter(this.crsDefinitionsSent);

    if (!definitions) return;
    this.crsDefinitionsSent += definitions.names.length;
    this.workers.forEach((w) => {
      w.postMessage({ type: 'crs', ...definitions } satisfies BasemapRequest);
    });
  }

  /** Asks a worker for a tile's image or labels, on behalf of `owner` */
  request(worker: PoolWorker, work: BasemapWork, owner: object, signal?: AbortSignal): Promise<BasemapResponse> {
    return new Promise<BasemapResponse>((resolve, reject) => {
      if (this.terminated) return reject(new DOMException('isard: vector tiles destroyed', 'AbortError'));
      if (signal?.aborted) return reject(new DOMException('isard: aborted', 'AbortError'));

      const dead = this.dead.get(worker);

      if (dead) return reject(dead);

      const id = this.next++;
      const abort = () => {
        if (!this.pending.delete(id)) return;
        worker.postMessage({ type: 'abort', id } satisfies BasemapRequest);
        reject(new DOMException('isard: aborted', 'AbortError'));
      };
      // The listener goes once the request is settled
      const settle = () => signal?.removeEventListener('abort', abort);

      this.pending.set(id, {
        resolve: (r) => {
          settle();
          resolve(r);
        },
        reject: (e) => {
          settle();
          reject(e);
        },
        worker,
        owner,
      });
      signal?.addEventListener('abort', abort, { once: true });
      this.sendCrsDefinitions();
      worker.postMessage({ ...work, id } satisfies BasemapRequest);
    });
  }

  /** The altitudes of a PNG relief tile `z`/`x`/`y` at `url`, decoded by a worker (see `fetchHeights`) */
  heights(
    url: string,
    encoding: PngEncoding,
    floor: number | undefined,
    [z, x, y]: [number, number, number],
    signal: AbortSignal,
    owner: object,
  ): Promise<Float32Array | null> {
    const work: BasemapWork = { type: 'heights', url, encoding, ...(floor === undefined ? {} : { floor }) };

    return this.request(this.worker(z, x, y), work, owner, signal).then((r) => ('heights' in r ? r.heights : null));
  }

  /** Mercator tile `z`/`x`/`y` reprojected by a worker from the source images of its plan (see `resampler`) */
  reproject(
    job: Job,
    [z, x, y]: [number, number, number],
    signal: AbortSignal,
    owner: object,
  ): Promise<ImageBitmap | null> {
    // Blocks of 4 × 4 Mercator tiles go to the same worker: neighbours share source tiles, each worker keeps its share
    const worker = this.worker(Math.max(0, z - 2), x >> 2, y >> 2);
    const cached = Math.max(16, Math.ceil(SOURCE_CACHE / this.workers.length));
    const work: BasemapWork = { type: 'reproject', job, cached };

    return this.request(worker, work, owner, signal).then((r) => ('image' in r ? r.image : null));
  }

  /** The values of Mercator tile `z`/`x`/`y` of a COG drawn by a worker from the tiles of its plan (the relief) */
  values(
    job: Job,
    [z, x, y]: [number, number, number],
    signal: AbortSignal,
    owner: object,
  ): Promise<Float32Array | null> {
    // As `reproject`: neighbours share source tiles
    const worker = this.worker(Math.max(0, z - 2), x >> 2, y >> 2);
    const cached = Math.max(16, Math.ceil(SOURCE_CACHE / this.workers.length));
    const work: BasemapWork = { type: 'values', job, cached };

    return this.request(worker, work, owner, signal).then((r) => ('heights' in r ? r.heights : null));
  }

  /** A GRIB2 or NetCDF file (its URL, fetched by the worker, or its bytes, transferred) read into grids by the grid
   * module (`module`), in the next worker */
  grids(
    source: { url: string } | { bytes: ArrayBuffer },
    module: string,
    signal: AbortSignal | undefined,
    owner: object,
  ): Promise<{ grids: GridDescription[]; values: Float32Array[] }> {
    const work: BasemapWork = { type: 'grids', module, ...source };

    this.turn = (this.turn + 1) % this.workers.length;

    return this.request(this.living(this.turn), work, owner, signal).then((r) =>
      'grids' in r ? { grids: r.grids, values: r.values } : { grids: [], values: [] },
    );
  }

  /** Cancels the requests of an owner (the workers stop them) */
  cancel(owner: object): void {
    this.pending.forEach((p, id) => {
      if (p.owner !== owner) return;
      this.pending.delete(id);
      p.worker.postMessage({ type: 'abort', id } satisfies BasemapRequest);
      p.reject(new DOMException('isard: vector tiles destroyed', 'AbortError'));
    });
  }

  /** Stops the workers; their requests fail */
  terminate(): void {
    if (this.terminated) return;
    this.terminated = true;
    this.unfollow();
    this.workers.forEach((w) => {
      w.terminate();
    });

    const pending = [...this.pending.values()];

    this.pending.clear();
    pending.forEach((p) => {
      p.reject(new DOMException('isard: vector tiles destroyed', 'AbortError'));
    });
  }
}

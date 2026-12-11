/**
 * Pool of decoding workers for 3D Tiles content and point clouds, and the raster tiles whose edges are read. The engine
 * calls `load`, `loadPoints`, `loadPointsFile`, `loadPotree`, `decodeImage` and `abort` (`TileLoaderLike`); the main
 * thread then only uploads the decoded arrays to the GPU.
 */

import type { GeometryKind } from '../data/columns.ts';
import type { FeatureFileRead, FeatureFileSource } from '../data/files.ts';
import { hasRules, onRequestRules, requestRules } from '../util/requests.ts';
import type { TextureFormats } from '../wasm/isard_ktx2.js';
import type { DecodedTile, TileLoaderLike } from '../wasm/isard_tiles3d.js';
import {
  type DecodedImage,
  type DecodedModel,
  type DecoderModules,
  type IfcStoreyPart,
  type ModelFormat,
  type ModelGiven,
  modelLoad,
  type WorkerReply,
  type WorkerRequest,
} from './protocol.ts';

interface Pending {
  resolve: (result: DecodedModel | Uint8Array<ArrayBuffer> | DecodedImage | FeatureFileRead | string) => void;
  reject: (error: Error) => void;
  worker: Worker;
  /** An IFC file's storeys before its last, as each arrives */
  storey?: (part: IfcStoreyPart) => void;
}

export class TileLoader implements TileLoaderLike {
  private workers: Worker[] = [];
  /** Requests in flight per worker */
  private readonly busy = new Map<Worker, number>();
  private readonly pending = new Map<number, Pending>();
  /** Every worker failed: why */
  private failed: Error | undefined;
  /** The failure was said for the raster tiles, decoded in the page since */
  private failureSaid = false;
  /** The next id of a request the page makes itself (a raster tile's image, an IFC element's properties): negative,
   * apart from the engine's ids (its tiles, points and models) */
  private nextOwn = -1;
  /** The worker keeping each IFC model's file open (by the model's request), for its elements' properties */
  private readonly ifcFiles = new Map<number, Worker>();
  /** The page's request rules, sent to the workers as they change */
  private readonly unfollow = onRequestRules((rules) => {
    this.workers.forEach((worker) => {
      this.send(worker, { type: 'requests', rules });
    });
  });

  constructor(
    /** URL of the 3D Tiles module, for the workers */
    private readonly tiles3d: string,
    private readonly workerUrl: string | URL,
    private readonly size: number,
    /** URLs of the Draco, KTX2 and COLLADA modules, for the workers */
    private readonly decoders: DecoderModules,
    private readonly formats: TextureFormats,
    /** URL of the point cloud module, for the workers */
    private readonly points: string = '',
    /** URL of the SOG module, for the workers */
    private readonly sog: string = '',
    /** URL of the Potree module, for the workers */
    private readonly potree: string = '',
  ) {}

  /** Called by the engine: fetch and decode off the main thread, on the least busy worker */
  load(
    id: number,
    url: string,
    transform: Float64Array,
    yUp: boolean,
    reload: boolean,
    priority?: 'high' | 'low',
    quantized = false,
    compressed = false,
  ): Promise<DecodedTile> {
    return this.job<DecodedTile>(id, {
      type: 'load',
      id,
      url,
      transform,
      yUp,
      reload,
      quantized,
      compressed,
      ...(priority ? { priority } : {}),
    });
  }

  /** @internal A model layer's file (`ModelTaskHost.start`), fetched and decoded on the least busy worker (`modelLoad`);
   * `given`: what the page gives with it (a COLLADA document's textures, web-ifc's folder); an IFC file's storeys
   * before its last handed to `storey` as each arrives, its file kept open by the worker until `forget` */
  loadModel(
    id: number,
    url: string,
    format: ModelFormat,
    given: ModelGiven | undefined,
    storey?: (part: IfcStoreyPart) => void,
  ): Promise<DecodedModel> {
    return this.job<DecodedModel>(id, modelLoad(id, url, format, given), storey);
  }

  /** @internal The model of request `id` is let go (`ModelTaskHost.forget`): the IFC file a worker keeps for it closed */
  forget(id: number): void {
    const worker = this.ifcFiles.get(id);

    if (!worker) return;
    this.ifcFiles.delete(id);
    this.send(worker, { type: 'forget', id });
  }

  /** @internal The properties of element `element` of the IFC model of request `model`, read from its file by the
   * worker keeping it (`IfcFile.properties`' JSON); `{}` for a model whose file is not kept */
  ifcProperties(model: number, element: number): Promise<string> {
    const worker = this.ifcFiles.get(model);

    if (!worker) return Promise.resolve('{}');

    const id = this.nextOwn--;

    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve: resolve as Pending['resolve'], reject, worker });
      this.send(worker, { type: 'ifcProperties', id, model, element });
    });
  }

  /** A load on the least busy worker, its reply settling the promise (an IFC file's storeys before its last to
   * `storey`) */
  private job<T extends DecodedModel>(
    id: number,
    message: Extract<WorkerRequest, { type: 'load' }>,
    storey?: (part: IfcStoreyPart) => void,
  ): Promise<T> {
    if (this.failed) return Promise.reject(this.failed);

    const worker = this.leastBusy();

    this.busy.set(worker, (this.busy.get(worker) ?? 0) + 1);

    return new Promise<T>((resolve, reject) => {
      this.pending.set(id, { resolve: resolve as Pending['resolve'], reject, worker, ...(storey ? { storey } : {}) });
      this.send(worker, message);
    });
  }

  /** Called by the engine: the points of a COPC node, fetched (a range request) and decoded off the main thread */
  loadPoints(
    id: number,
    url: string,
    offset: number,
    size: number,
    laz: Uint8Array,
    layout: Float64Array,
    grid: Float64Array,
    count: number,
    priority?: 'high' | 'low',
  ): Promise<Uint8Array<ArrayBuffer>> {
    if (this.failed) return Promise.reject(this.failed);

    const worker = this.leastBusy();

    this.busy.set(worker, (this.busy.get(worker) ?? 0) + 1);

    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve: resolve as Pending['resolve'], reject, worker });

      const message = { type: 'points', id, url, offset, size, laz, layout, grid, count } as const;

      this.send(worker, { ...message, ...(priority ? { priority } : {}) });
    });
  }

  /** Called by the engine: the files of a vector tile of LiDAR HD's tiles (`tile`: zoom, column, row) at `url`, fetched
   * and read off the main thread, as bytes (`isard_lidar::files::to_bytes`) */
  loadLidarHdTile(id: number, url: string, tile: Uint32Array): Promise<Uint8Array<ArrayBuffer>> {
    if (this.failed) return Promise.reject(this.failed);

    const worker = this.leastBusy();

    this.busy.set(worker, (this.busy.get(worker) ?? 0) + 1);

    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve: resolve as Pending['resolve'], reject, worker });
      this.send(worker, { type: 'lidarHdTile', id, url, tile: [...tile] });
    });
  }

  /** Called by the engine: the points of an EPT node, its whole LAZ file fetched and decoded off the main thread */
  loadPointsFile(
    id: number,
    url: string,
    grid: Float64Array,
    priority?: 'high' | 'low',
  ): Promise<Uint8Array<ArrayBuffer>> {
    if (this.failed) return Promise.reject(this.failed);

    const worker = this.leastBusy();

    this.busy.set(worker, (this.busy.get(worker) ?? 0) + 1);

    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve: resolve as Pending['resolve'], reject, worker });
      this.send(worker, { type: 'pointsFile', id, url, grid, ...(priority ? { priority } : {}) });
    });
  }

  /** Called by the engine: the points of a Potree node, its range (2.0) or whole file (1.x, `size` 0) fetched and decoded off the main thread */
  loadPotree(
    id: number,
    url: string,
    offset: number,
    size: number,
    layout: Float64Array,
    grid: Float64Array,
    count: number,
    priority?: 'high' | 'low',
  ): Promise<Uint8Array<ArrayBuffer>> {
    if (this.failed) return Promise.reject(this.failed);

    const worker = this.leastBusy();

    this.busy.set(worker, (this.busy.get(worker) ?? 0) + 1);

    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve: resolve as Pending['resolve'], reject, worker });

      const message = { type: 'potree', id, url, offset, size, layout, grid, count } as const;

      this.send(worker, { ...message, ...(priority ? { priority } : {}) });
    });
  }

  /**
   * Called by the engine: a raster tile's image decoded at `size` × `size` off the main thread, with its four edges'
   * pixels (the orthophotos padded with white, `raster::blank`); null once every worker failed, the engine decoding
   * it in the page then
   */
  decodeImage(blob: Blob, size: number, signal: AbortSignal): Promise<DecodedImage | null> {
    if (this.failed) {
      if (!this.failureSaid) console.warn(`${this.failed.message}: raster tiles decoded in the page`);
      this.failureSaid = true;

      return Promise.resolve(null);
    }
    if (signal.aborted) return Promise.reject(new DOMException('image aborted', 'AbortError'));

    const id = this.nextOwn--;
    const worker = this.leastBusy();

    this.busy.set(worker, (this.busy.get(worker) ?? 0) + 1);

    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve: resolve as Pending['resolve'], reject, worker });
      signal.addEventListener('abort', () => this.abort(id), { once: true });
      this.send(worker, { type: 'image', id, blob, size });
    });
  }

  /**
   * Called by the engine: an image's pixels at `size` × `size` read off the main thread, as data (a relief's PNG
   * tiles); null once every worker failed, the engine reading it in the page then
   */
  decodePixels(blob: Blob, size: number, signal: AbortSignal): Promise<Uint8Array | null> {
    if (this.failed) return Promise.resolve(null);
    if (signal.aborted) return Promise.reject(new DOMException('image aborted', 'AbortError'));

    const id = this.nextOwn--;
    const worker = this.leastBusy();

    this.busy.set(worker, (this.busy.get(worker) ?? 0) + 1);

    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve: resolve as Pending['resolve'], reject, worker });
      signal.addEventListener('abort', () => this.abort(id), { once: true });
      this.send(worker, { type: 'pixels', id, blob, size });
    });
  }

  /** A feature layer's file read in a worker (`data/files.ts`), the page's compiled features module sent with it;
   * null once every worker failed, the page reading it then */
  readFeatures(
    file: FeatureFileSource,
    kind: GeometryKind,
    module: WebAssembly.Module,
  ): Promise<FeatureFileRead | null> {
    if (this.failed) return Promise.resolve(null);

    const id = this.nextOwn--;
    const worker = this.leastBusy();

    this.busy.set(worker, (this.busy.get(worker) ?? 0) + 1);

    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve: resolve as Pending['resolve'], reject, worker });
      this.send(worker, { type: 'features', id, file, kind, module });
    });
  }

  abort(id: number): void {
    const pending = this.pending.get(id);

    if (pending) this.send(pending.worker, { type: 'abort', id });
  }

  destroy(): void {
    this.unfollow();
    this.workers.forEach((worker) => {
      worker.terminate();
    });
    this.workers = [];
    this.busy.clear();
    this.ifcFiles.clear();
    this.pending.forEach(({ reject }) => {
      reject(new Error('isard: the decoding workers are destroyed'));
    });
    this.pending.clear();
  }

  /** Workers start with the first tile or image: a map without 3D Tiles nor orthophotos padded with white costs nothing */
  private leastBusy(): Worker {
    if (this.workers.length === 0) {
      Array.from({ length: this.size }).forEach(() => {
        const worker = new Worker(this.workerUrl, { type: 'module' });

        worker.onmessage = (event: MessageEvent<WorkerReply>) => this.receive(worker, event.data);
        // A worker that fails to load (a bundler serving it from elsewhere) or to read a message fails its requests
        worker.onerror = (event) => {
          event.preventDefault();
          this.fail(worker, `the decoding worker ${this.workerUrl} failed${event.message ? `: ${event.message}` : ''}`);
        };
        worker.onmessageerror = () =>
          this.fail(worker, `the decoding worker ${this.workerUrl} sent an unreadable message`);

        const { tiles3d, decoders, formats, points, sog, potree } = this;

        this.send(worker, { type: 'init', tiles3d, decoders, formats, points, sog, potree });

        const rules = requestRules();

        if (hasRules(rules)) this.send(worker, { type: 'requests', rules });
        this.workers.push(worker);
        this.busy.set(worker, 0);
      });
    }

    const load = (worker: Worker) => this.busy.get(worker) ?? 0;

    return this.workers.reduce((best, worker) => (load(worker) < load(best) ? worker : best));
  }

  private send(worker: Worker, message: WorkerRequest): void {
    worker.postMessage(message);
  }

  private receive(worker: Worker, reply: WorkerReply): void {
    const pending = this.pending.get(reply.id);

    // An IFC file's storey before its last: its job goes on
    if (reply.type === 'ifcStorey' && !reply.last) {
      pending?.storey?.(reply);

      return;
    }
    // An element's properties: not a job of the pool's count
    if (reply.type !== 'ifcProperties') this.busy.set(worker, Math.max(0, (this.busy.get(worker) ?? 1) - 1));
    if (!pending) return;
    this.pending.delete(reply.id);
    if (reply.type === 'tile') pending.resolve(reply.tile);
    else if (reply.type === 'model') pending.resolve(reply.words);
    else if (reply.type === 'ifcStorey') {
      this.ifcFiles.set(reply.id, worker);
      pending.resolve(reply);
    } else if (reply.type === 'ifcProperties') pending.resolve(reply.properties);
    else if (reply.type === 'points') pending.resolve(reply.vertices);
    else if (reply.type === 'image') pending.resolve(reply.image);
    else if (reply.type === 'pixels') pending.resolve(reply.pixels);
    else if (reply.type === 'features') pending.resolve(reply.features);
    else if (reply.aborted) pending.reject(new DOMException(`tile ${reply.id} aborted`, 'AbortError'));
    else pending.reject(new Error(reply.error));
  }

  /** Rejects the requests of a failed worker */
  private fail(worker: Worker, message: string): void {
    const error = new Error(
      `isard: ${message}. If a bundler moves the worker, give its URL in the \`workerUrl\` option (see "With a bundler" in the guide)`,
    );

    this.pending.forEach((pending, id) => {
      if (pending.worker !== worker) return;
      this.pending.delete(id);
      pending.reject(error);
    });
    // Out of the pool: when none is left, the next requests fail at once
    worker.terminate();
    this.workers = this.workers.filter((w) => w !== worker);
    this.busy.delete(worker);
    if (this.workers.length === 0) this.failed = error;
  }
}

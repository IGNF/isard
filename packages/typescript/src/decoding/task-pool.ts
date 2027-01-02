/**
 * The page's pool of task workers: it creates them with the first task (or ahead of it, `loadVectorTilesAhead`),
 * routes each task (the least busy worker, or the one of its affinity key, or the one that keeps what another task
 * left), follows the replies by the task's number, cancels. It computes nothing. Without workers (`workers: false`)
 * the same tasks run in the page, from a file loaded by URL with the first task (`decoder.page.js`): what the page
 * runs this way holds its thread.
 *
 * An error nobody caught in a worker (a wasm module's trap) leaves its modules in no known state: the worker is
 * stopped, the tasks it was running fail, and the next task sent to its place starts another there. So is a worker whose
 * modules a large file made grow, once it runs nothing: their memory never shrinks.
 *
 * The engine's tasks come through `taskHost`, at the end of the file: it starts each on the pool and hands its result
 * back. The engine also calls `decodeImage`, `decodePixels` and `abort` (`TileLoaderLike`) for its raster tiles.
 */

import type { CogRead, CogTile } from '../cartography/archives.ts';
import type { GeometryKind } from '../data/columns.ts';
import type { FeatureFileRead, FeatureFileSource } from '../data/files.ts';
import type { TextureFormats } from '../generated/wasm/isard_tiles3d.js';
import type { Engine, TaskHost, TileLoaderLike } from '../generated/wasm/isard_webgpu.js';
import { compileModule } from '../util/compile.ts';
import { errorAskingAgain } from '../util/fetch.ts';
import { REQUEST_CHANNEL } from '../util/request-timing.ts';
import { hasRules, onRequestRules, requestRules } from '../util/requests.ts';
import {
  closeBitmaps,
  type DecodedImage,
  keptShare,
  MODEL_TASKS,
  type ModelGiven,
  type ModelTask,
  modelUrl,
  type Priority,
  type SharedModule,
  type TaskAsked,
  type TaskModules,
  type TaskName,
  type TaskReply,
  type TaskRequest,
  type TaskResult,
  type WorkerMessage,
} from './tasks.ts';

/** A reply that is a result: `more` when its task goes on, `kept` when its worker keeps something for it */
export type TaskAnswer = Extract<TaskReply, { type: 'result' }>;

/** Who started a task: given each of its results (the last one has no `more`), or why it failed; an `AbortError`
 * when it was cancelled */
export interface TaskTaker {
  result: (answer: TaskAnswer) => void;
  failed: (error: Error) => void;
}

/** Which worker runs a task: the one of its affinity key (the tasks of one key on the same worker), or the one that
 * keeps what task `beside` left; the least busy otherwise */
export interface TaskPlace {
  affinity?: bigint | undefined;
  beside?: number;
}

/** A worker, or the page running the tasks itself */
interface Channel {
  post: (message: TaskRequest, transfer?: Transferable[]) => void;
  stop: () => void;
  /** Tasks in flight */
  busy: number;
  /** Its script loaded and ran */
  started: boolean;
  /** It was stopped, as it failed or had outgrown: the next task sent to it starts another in its place */
  lost: boolean;
  /** Its modules take more than a worker keeps once idle (`TaskReply`) */
  outgrown: boolean;
}

interface Pending {
  channel: Channel;
  taker: TaskTaker;
  cancelled: boolean;
}

/** The tasks' file is shared by the page's maps (one module for every pool running in the page), so their numbers
 * are the page's, not a pool's */
let nextRequest = 1;
/** The keys of the layers' states, the page's too */
let nextLayerKey = 1;

/** A key no other layer of the page broadcasts its state under (`TaskPool.broadcast`) */
export const newLayerKey = (): number => nextLayerKey++;

/** A number from a text, the same each time: the tiles of one file on the same worker */
const hashOf = (text: string): bigint =>
  BigInt([...text].reduce((sum, character) => (sum * 31 + character.charCodeAt(0)) >>> 0, 0));

const destroyedError = (): DOMException => new DOMException('isard: the task workers are destroyed', 'AbortError');

const aborted = (request: number): DOMException => new DOMException(`task ${request} aborted`, 'AbortError');

/** Affinity keys whose worker is remembered: past what the workers keep of their tiles, so a tile seen again after that
 * is read again whichever worker gets it */
const KEYS_REMEMBERED = 4096;

export class TaskPool implements TileLoaderLike {
  private channels: Channel[] = [];
  private readonly pending = new Map<number, Pending>();
  /** The worker that keeps something for a task that ended (an IFC model's file, for its elements' properties) */
  private readonly kept = new Map<number, Channel>();
  /** What a worker kept for these tasks went with it, and why it failed */
  private readonly keptLost = new Map<number, Error>();
  /** The worker given to each affinity key, the first ones forgotten past `KEYS_REMEMBERED` */
  private readonly workerOfKey = new Map<bigint, number>();
  /** The number of the worker the next new key goes to (a remainder of it: the count grows) */
  private nextWorker = 0;
  /** The state the tasks of each name share, as last broadcast: given to each worker as it starts */
  private readonly states = new Map<
    string,
    { task: TaskName; key: number | undefined; version: number; state: Uint8Array<ArrayBuffer> }
  >();
  /** The vector tiles module the page compiles for its workers, once asked for: given to each worker as it starts */
  private vectorTiles: SharedModule | undefined;
  /** Stopped (`destroy`): no worker is started any more */
  private destroyed = false;
  /** Every worker failed: why */
  private failed: Error | undefined;
  /** The failure was said for the raster tiles, decoded in the page since */
  private failureSaid = false;
  /** The page's request rules, sent to the workers as they change */
  private readonly unfollow = onRequestRules((rules) => {
    this.channels.forEach((channel) => {
      channel.post({ type: 'requests', rules });
    });
  });

  /**
   * `size` workers running `workerUrl`; 0: the tasks run in the page, from the file at `pageUrl`. `modules`: where
   * the workers load the wasm modules from; `formats`: the compressed texture formats the GPU reads; `keptMegabytes`:
   * the source tiles its workers keep together for their vector tiles' tasks (the map's quality)
   */
  constructor(
    private readonly workerUrl: string | URL,
    private readonly size: number,
    private readonly pageUrl: string,
    private readonly modules: TaskModules,
    private readonly formats: TextureFormats,
    private readonly keptMegabytes?: number,
  ) {}

  /** No workers: the tasks run in the page */
  get inPage(): boolean {
    return this.size === 0;
  }

  /** The state the tasks named `task` share from now on, in place of the one before (`Tasks::broadcast`) */
  broadcast(task: TaskName, version: number, state: Uint8Array<ArrayBuffer>, key?: number): void {
    this.states.set(`${task}:${key ?? ''}`, { task, key, version, state });
    this.channels.forEach((channel) => {
      channel.post({ type: 'broadcast', task, version, state, ...(key === undefined ? {} : { key }) });
    });
  }

  /** The layer sharing a state under `key` among the tasks named `task` is gone: its state forgotten everywhere */
  forgetLayerState(task: TaskName, key: number): void {
    if (!this.states.delete(`${task}:${key}`)) return;
    this.channels.forEach((channel) => {
      channel.post({ type: 'broadcast', task, key, version: 0, state: null });
    });
  }

  /**
   * Starts the workers now, not with the first task, and compiles the vector tiles module for them meanwhile: a map
   * with vector tiles asks for it as soon as it knows, so that the workers are ready while its style downloads. One
   * download and one compilation (off the page's thread) for every worker, those started later too. Nothing when the
   * tasks run in the page (`workers: false`): it loads the module with the first task
   */
  loadVectorTilesAhead(): void {
    if (this.destroyed || this.failed || this.inPage || this.vectorTiles) return;
    this.shareVectorTiles('coming');
    this.startChannels();
    compileModule(this.modules.vectorTiles, 'the vector tiles module').then(
      (module) => this.shareVectorTiles(module),
      () => this.shareVectorTiles('failed'),
    );
  }

  private shareVectorTiles(module: SharedModule): void {
    this.vectorTiles = module;
    this.channels.forEach((channel) => {
      channel.post({ type: 'vectorTilesModule', module });
    });
  }

  /** Starts a task: its number, which `cancel` and `forget` name. Its input's buffer is transferred to the worker */
  start(asked: TaskAsked, taker: TaskTaker, place: TaskPlace = {}): number {
    const request = nextRequest++;
    const channel = this.failed || this.destroyed ? undefined : this.channelFor(place);

    if (!channel) {
      const error = this.destroyed
        ? destroyedError()
        : (this.failed ?? new Error('isard: no worker to run the task on'));

      // Later, as a reply comes: who starts a task (the engine, inside its own call) is not called back within it
      queueMicrotask(() => taker.failed(error));

      return request;
    }

    channel.busy += 1;
    this.pending.set(request, { channel, taker, cancelled: false });
    const covered = 'covered' in asked && asked.covered ? [asked.covered.buffer] : [];

    channel.post({ type: 'start', id: request, ...asked }, 'input' in asked ? [asked.input.buffer, ...covered] : []);

    return request;
  }

  /** Task `request` is no longer wanted: aborted where it runs, its taker told so (`AbortError`); a result that
   * crossed the cancellation is let go (its bitmaps closed, what its worker kept forgotten) */
  cancel(request: number): void {
    const pending = this.pending.get(request);

    if (!pending) return;
    pending.cancelled = true;
    pending.channel.post({ type: 'cancel', id: request });
  }

  /** `TileLoaderLike`: the engine's name for `cancel` */
  abort(request: number): void {
    this.cancel(request);
  }

  /** The result of task `request` is let go: what its worker kept for it goes too (`Tasks::forget`) */
  forget(request: number): void {
    this.keptLost.delete(request);

    const channel = this.kept.get(request);

    if (!channel) return;
    this.kept.delete(request);
    channel.post({ type: 'forget', id: request });
    this.stopOutgrown(channel);
  }

  /** A task run to its last result; `signal` cancels it (the promise then rejects with an `AbortError`); a signal
   * aborted already: rejected at once, nothing sent to a worker */
  run(asked: TaskAsked, signal?: AbortSignal, place?: TaskPlace): Promise<TaskResult> {
    if (signal?.aborted) return Promise.reject(new DOMException('task aborted before it started', 'AbortError'));

    return new Promise((resolve, reject) => {
      const cancel = () => this.cancel(request);
      // The listener goes once the task ended: a signal may outlive many tasks
      const ended = () => signal?.removeEventListener('abort', cancel);
      const request = this.start(
        asked,
        {
          result: (answer) => {
            ended();
            resolve(answer);
          },
          failed: (error) => {
            ended();
            reject(error);
          },
        },
        place,
      );

      signal?.addEventListener('abort', cancel, { once: true });
    });
  }

  /**
   * Called by the engine: a raster tile's image decoded at `size` × `size` off the main thread, with its four edges'
   * pixels (the orthophotos padded with white, `raster::blank`); null once every worker failed, the engine decoding
   * it in the page then
   */
  async decodeImage(blob: Blob, size: number, signal: AbortSignal): Promise<DecodedImage | null> {
    if (this.failed) {
      if (!this.failureSaid) console.warn(`${this.failed.message}: raster tiles decoded in the page`);
      this.failureSaid = true;

      return null;
    }

    const result = await this.run({ task: 'image', blob, size }, signal);

    return result.task === 'image' ? result.attached : null;
  }

  /**
   * Called by the engine: an image's pixels at `size` × `size` read off the main thread, as data (a relief's PNG
   * tiles); null once every worker failed, the engine reading it in the page then
   */
  async decodePixels(blob: Blob, size: number, signal: AbortSignal): Promise<Uint8Array | null> {
    if (this.failed) return null;

    const result = await this.run({ task: 'pixels', blob, size }, signal);

    return result.task === 'pixels' ? result.attached : null;
  }

  /** The tile of a COG at `url` (`cog://<file>/<level>/<column>/<row>`) read and decoded by a worker: an image, or
   * its values; undefined where the file has none. Blocks of 4 × 4 tiles of a file's level go to the same worker,
   * which keeps the file open */
  async cogTile(url: string, read: CogRead, priority: Priority, signal: AbortSignal): Promise<CogTile | undefined> {
    const [, file = url, level = 0, column = 0, row = 0] = /^(.*)\/(\d+)\/(\d+)\/(\d+)$/.exec(url) ?? [];
    const affinity = hashOf(`${file}/${level}/${Number(column) >> 2}/${Number(row) >> 2}`);
    const result = await this.run({ task: 'cog', url, read, priority }, signal, { affinity });

    return result.task === 'cog' ? result.attached : undefined;
  }

  /** The picture of the tile of a NITF file's image at `url` (`nitf://<file>/<image>/{z}/{x}/{y}`), made by a worker;
   * undefined past the image. Every tile of a file goes to the same worker, which reads the file once */
  async nitfTile(url: string, priority: Priority, signal: AbortSignal): Promise<Uint8Array<ArrayBuffer> | undefined> {
    // The file and its image: the URL without its tile's level, column and row
    const affinity = hashOf(url.split('/').slice(0, -3).join('/'));
    const result = await this.run({ task: 'nitfTile', url, priority }, signal, { affinity });

    return result.task === 'nitfTile' ? result.attached : undefined;
  }

  /** A feature layer's file read in a worker (`data/files.ts`), the page's compiled features module sent with it;
   * null without workers or once they all failed, the page reading it then */
  async readFeatures(
    file: FeatureFileSource,
    kind: GeometryKind,
    module: WebAssembly.Module,
  ): Promise<FeatureFileRead | null> {
    if (this.failed || this.inPage) return null;

    const result = await this.run({ task: 'features', file, kind, module });

    return result.task === 'features' ? result.attached : null;
  }

  /** The properties of element `element` of the IFC model of task `model`, read from its file by the worker keeping
   * it (`IfcFile.properties`' JSON); `{}` for a model whose file is not kept, rejected when it went with its worker */
  async ifcProperties(model: number, element: number): Promise<string> {
    const cause = this.keptLost.get(model);

    if (cause) {
      throw new Error("isard: an IFC model's properties went with the worker that kept its file: add its layer again", {
        cause,
      });
    }
    if (!this.kept.has(model)) return '{}';

    const result = await this.run({ task: 'ifcProperties', model, element }, undefined, { beside: model });

    return result.task === 'ifcProperties' ? result.attached : '{}';
  }

  /** Stops the workers; the tasks in flight end as cancelled (`AbortError`): a map destroyed while it loads has
   * no failure to report */
  destroy(): void {
    this.destroyed = true;
    this.unfollow();
    // The page running the tasks itself is not stopped as a worker is: told to give up its tasks and what it kept
    if (this.inPage) {
      this.pending.forEach((_, request) => {
        this.cancel(request);
      });
      this.kept.forEach((channel, id) => {
        channel.post({ type: 'forget', id });
      });
    }
    this.channels.forEach((channel) => {
      channel.stop();
    });
    this.channels = [];
    this.kept.clear();
    this.keptLost.clear();

    const pending = [...this.pending.values()];

    this.pending.clear();
    pending.forEach(({ taker }) => {
      taker.failed(destroyedError());
    });
  }

  /** The workers (or the page in their place) started, unless they are already */
  private startChannels(): void {
    if (this.channels.length > 0) return;
    this.channels = Array.from({ length: Math.max(1, this.size) }, () => this.newChannel());
  }

  /** The number of the worker that runs the tasks of an affinity key: the one its first task was given, each new key
   * to the next worker in turn (the keys of neighbouring tiles are close: a remainder of the key itself gives a whole
   * row of tiles to one worker) */
  private workerOf(affinity: bigint): number {
    const given = this.workerOfKey.get(affinity);

    if (given !== undefined) return given;

    const next = this.nextWorker;
    const [oldest] = this.workerOfKey.keys();

    this.nextWorker += 1;
    this.workerOfKey.set(affinity, next);
    if (this.workerOfKey.size > KEYS_REMEMBERED && oldest !== undefined) this.workerOfKey.delete(oldest);

    return next;
  }

  /** The worker of a task; the workers start with the first one: a map without any costs nothing. A lost worker is
   * replaced here, not as it fails: one that always fails is started again no faster than tasks are asked for */
  private channelFor({ affinity, beside }: TaskPlace): Channel | undefined {
    this.startChannels();

    const keeper = beside === undefined ? undefined : this.kept.get(beside);

    if (keeper) return keeper;

    const chosen =
      affinity === undefined
        ? this.channels.reduce((best, channel) => (channel.busy < best.busy ? channel : best))
        : this.channels[this.workerOf(affinity) % this.channels.length];

    if (!chosen?.lost) return chosen;

    const replacement = this.newChannel();

    this.channels[this.channels.indexOf(chosen)] = replacement;

    return replacement;
  }

  /** A worker (or the page in its place) started, told before its first task where the modules are, the request
   * rules, the shared states */
  private newChannel(): Channel {
    const channel = this.inPage ? this.page() : this.worker();
    const rules = requestRules();
    const keptBytes = keptShare(Math.max(1, this.size), this.keptMegabytes);

    channel.post({
      type: 'modules',
      modules: this.modules,
      formats: this.formats,
      keptBytes,
      requestChannel: REQUEST_CHANNEL,
    });
    if (hasRules(rules)) channel.post({ type: 'requests', rules });
    if (this.vectorTiles) channel.post({ type: 'vectorTilesModule', module: this.vectorTiles });
    this.states.forEach(({ task, key, version, state }) => {
      channel.post({ type: 'broadcast', task, version, state, ...(key === undefined ? {} : { key }) });
    });

    return channel;
  }

  private worker(): Channel {
    const worker = new Worker(this.workerUrl, { type: 'module' });
    const channel: Channel = {
      post: (message, transfer = []) => worker.postMessage(message, transfer),
      stop: () => worker.terminate(),
      busy: 0,
      started: false,
      lost: false,
      outgrown: false,
    };

    worker.onmessage = ({ data }: MessageEvent<WorkerMessage>) => {
      if (data.type === 'started') channel.started = true;
      else this.receive(channel, data);
    };
    worker.onerror = (event) => {
      event.preventDefault();
      this.fail(channel, `the decoding worker ${this.workerUrl} failed${event.message ? `: ${event.message}` : ''}`);
    };
    worker.onmessageerror = () =>
      this.fail(channel, `the decoding worker ${this.workerUrl} sent an unreadable message`);

    return channel;
  }

  /** The page running the tasks itself: their file loaded by URL, each message handled once it is; a file that does
   * not load fails the tasks asked so far, and the next task loads it again */
  private page(): Channel {
    const runner: Promise<typeof import('./task-runner.ts')> = import(/* @vite-ignore */ this.pageUrl);
    const channel: Channel = {
      post: (message) => {
        runner.then(
          ({ handleMessage }) => handleMessage(message, (reply) => this.receive(channel, reply)),
          (error: unknown) => this.lose(channel, error instanceof Error ? error : new Error(String(error))),
        );
      },
      stop: () => undefined,
      busy: 0,
      started: false,
      lost: false,
      outgrown: false,
    };

    return channel;
  }

  private receive(channel: Channel, reply: TaskReply): void {
    const pending = this.pending.get(reply.id);

    // Its task goes on (an IFC file's storeys before its last)
    if (reply.type === 'result' && reply.more) {
      if (pending && !pending.cancelled) pending.taker.result(reply);

      return;
    }
    if (!pending) {
      // Its pool destroyed meanwhile: the result let go
      if (reply.type === 'result') closeBitmaps(reply);
      if (reply.type === 'result' && reply.kept) channel.post({ type: 'forget', id: reply.id });

      return;
    }
    channel.busy -= 1;
    channel.outgrown = reply.outgrown === true;
    this.pending.delete(reply.id);
    if (reply.type === 'error') {
      pending.taker.failed(reply.aborted ? aborted(reply.id) : errorAskingAgain(reply.error, reply.askAgain));
    } else if (pending.cancelled) {
      closeBitmaps(reply);
      if (reply.kept) channel.post({ type: 'forget', id: reply.id });
      pending.taker.failed(aborted(reply.id));
    } else {
      if (reply.kept) this.kept.set(reply.id, channel);
      pending.taker.result(reply);
    }
    this.stopOutgrown(channel);
  }

  /** Stops a worker whose modules outgrew what one keeps, once it runs nothing and keeps nothing for a task that ended.
   * Not the page running the tasks itself, whose modules are its own */
  private stopOutgrown(channel: Channel): void {
    if (!channel.outgrown || channel.busy > 0 || channel.lost || this.inPage) return;
    if ([...this.kept.values()].includes(channel)) return;
    channel.lost = true;
    channel.stop();
  }

  /** A channel stopped: the tasks it was running fail with `error`, as will those asking for what it kept */
  private lose(channel: Channel, error: Error): void {
    if (channel.lost) return;
    channel.lost = true;
    channel.busy = 0;
    channel.stop();
    this.kept.forEach((keeper, request) => {
      if (keeper !== channel) return;
      this.kept.delete(request);
      this.keptLost.set(request, error);
    });
    this.pending.forEach((pending, request) => {
      if (pending.channel !== channel) return;
      this.pending.delete(request);
      pending.taker.failed(error);
    });
  }

  /** A worker failed. One whose script never ran (a bundler serving it from elsewhere) is not started again: out of
   * the pool, and when none is left the next tasks fail at once */
  private fail(channel: Channel, message: string): void {
    const hint = channel.started
      ? ''
      : '. If a bundler moves the worker, give its URL in the `workerUrl` option (see "With a bundler" in the guide)';
    const error = new Error(`isard: ${message}${hint}`);

    if (!channel.started) {
      this.channels = this.channels.filter((c) => c !== channel);
      if (this.channels.length === 0) this.failed = error;
    }
    this.lose(channel, error);
  }
}

/** The names of the tasks the engine starts (`setTasks`) */
const ENGINE_TASKS = ['tiles3d', 'pointCloud', 'grids', 'streetWind', ...MODEL_TASKS] as const;

/** What the page knows of its model files, for their tasks: what it gave with the file at a URL, and the pool's request
 * of each model layer's file, by layer, written here while the model is kept */
export interface ModelFilesGiven {
  given: (url: string) => ModelGiven | undefined;
  requests: Map<number, number>;
}

/**
 * The tasks of `engine` on the pool (`TaskHost`): each started under its name with a copy of its input, its result (its
 * words, the images a worker prepared) or its failure given to the `answer` it was started with. A model's goes to the
 * engine itself (`taskArrived`, an IFC file's storeys as each arrives; `taskFailed`), and its file goes with what the
 * page gave for it (`models`). A task the engine cancelled or forgot (its layer removed, or the engine freed: a device
 * lost, the map destroyed) hands nothing back, and what a worker kept for it goes; the next engine asks again. The
 * engine's `urgent` is not read: none of these tasks' downloads takes a priority
 */
export const taskHost = (pool: TaskPool, engine: Engine, models: ModelFilesGiven): TaskHost => {
  // The pool's request of each task the engine follows: running, or ended with something kept for it
  const requests = new Map<string, number>();
  const named = (name: string) => ENGINE_TASKS.find((task) => task === name);
  const letGo = (name: string, id: number) => {
    const key = `${name}:${id}`;
    const request = requests.get(key);

    if (request === undefined) return;
    requests.delete(key);
    if (models.requests.get(id) === request) models.requests.delete(id);
    pool.cancel(request);
    pool.forget(request);
  };

  return {
    broadcast: (name, version, state) => {
      const task = named(name);

      // The state is a view of the engine's memory: copied to be kept and posted
      if (task) pool.broadcast(task, version, state.slice());
    },
    start: (name, id, view, affinity, _urgent, answer) => {
      const task = named(name);

      if (!task) return console.error(`isard: the engine started a task the page does not know: ${name}`);

      const key = `${task}:${id}`;
      // The input is a view of the engine's memory: copied, else posting it to a worker copies the whole memory
      const input = view.slice();
      const model = MODEL_TASKS.find((name): name is ModelTask => name === task);
      const given = model ? models.given(modelUrl(input)) : undefined;
      const request = pool.start(
        model ? { task: model, input, ...(given ? { given } : {}) } : { task, input },
        {
          result: (ended) => {
            // A result without words is none of the engine's tasks'; a vector tile's has words but its own way to
            // the engine (`VectorTiles`), named here for the type alone
            if (requests.get(key) !== request || !('words' in ended) || ended.task === 'vectors') return;
            if (!ended.more && !ended.kept) requests.delete(key);

            const attached = 'attached' in ended ? ended.attached : undefined;

            if (answer) answer(id, ended.words, attached);
            else if (model) engine.taskArrived(id, ended.words, attached, !ended.more);
          },
          failed: (error) => {
            if (requests.get(key) !== request) return;
            requests.delete(key);
            if (answer) answer(id, undefined, undefined, String(error));
            else if (model) engine.taskFailed(id, String(error));
          },
        },
        { affinity },
      );

      requests.set(key, request);
      if (model) models.requests.set(id, request);
    },
    cancel: letGo,
    forget: letGo,
  };
};

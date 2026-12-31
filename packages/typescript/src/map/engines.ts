/**
 * The engine a map runs, made asynchronously (its device asked for), and the two pools of workers its tasks run on:
 * the decoding tasks' (3D Tiles, point clouds, models), started with the first engine, and the tiles' tasks' (vector
 * tiles, placed things, the tiles of files), started with the first of them.
 */

import { cogTile } from '../cartography/archives.ts';
import { nitfTilePicture } from '../cartography/nitf.ts';
import { givenWith } from '../city/model-numbers.ts';
import type { GeometryKind } from '../data/columns.ts';
import {
  compiledFeaturesModule,
  type FeatureFileRead,
  type FeatureFileSource,
  readFeatureFile,
} from '../data/files.ts';
import type { TaskPool } from '../decoding/task-pool.ts';
import { MODEL_TASKS, type ModelTask, modelUrl } from '../decoding/tasks.ts';
import { defaultWorkerCount, type EngineClass, startTaskPool } from '../engine-loader.ts';
import type { Engine, TaskHost } from '../generated/wasm/isard_webgpu.js';
import type { ReadsCogTile, Settings } from '../settings.ts';
import { applySettings, type NitfTiles } from '../settings.ts';
import type { GeoMapOptions } from '../types.ts';
import { absoluteUrl } from '../util/absolute-url.ts';
import { withXrAdapters } from './xr.ts';

/** What making the engine and its workers needs */
export type Tiles3dEngineOptions = Pick<
  GeoMapOptions,
  | 'workers'
  | 'workerUrl'
  | 'pointsWasmUrl'
  | 'tiles3dWasmUrl'
  | 'gridWasmUrl'
  | 'vectorTilesWasmUrl'
  | 'assetsUrl'
  | 'quality'
  | 'antialias'
>;

/** What the pool of the tiles' tasks takes of the map's quality: its most workers, the megabytes of source tiles they
 * keep together */
type TilesQuality = () => { workers: number; cachedMegabytes: number };

/** The names of the tasks the engine starts (`setTasks`) */
const ENGINE_TASKS = ['tiles3d', 'pointCloud', 'grids', 'streetWind', ...MODEL_TASKS] as const;

/**
 * The tasks of `engine` on the pool (`TaskHost`): each started under its name with a copy of its input, its results
 * handed to the engine (`taskArrived`: its words, the images a worker prepared, an IFC file's storeys as each
 * arrives), its failure said (`taskFailed`). A task the engine cancelled or forgot (its layer removed, or the engine
 * freed: a device lost, the map destroyed) hands nothing back, and what a worker kept for it goes; the next engine
 * asks again. A model's file goes with what the page gave for it (`givenWith`); `modelRequests` follows each model
 * layer's task while its model is kept. The engine's `urgent` is not read: none of these tasks' downloads takes a
 * priority
 */
const taskHost = (pool: TaskPool, engine: Engine, modelRequests: Map<number, number>): TaskHost => {
  // The pool's request of each task the engine follows: running, or ended with something kept for it
  const requests = new Map<string, number>();
  const named = (name: string) => ENGINE_TASKS.find((task) => task === name);
  const letGo = (name: string, id: number) => {
    const key = `${name}:${id}`;
    const request = requests.get(key);

    if (request === undefined) return;
    requests.delete(key);
    if (modelRequests.get(id) === request) modelRequests.delete(id);
    pool.cancel(request);
    pool.forget(request);
  };

  return {
    broadcast: (name, version, state) => {
      const task = named(name);

      // The state is a view of the engine's memory: copied to be kept and posted
      if (task) pool.broadcast(task, version, state.slice());
    },
    start: (name, id, view, affinity) => {
      const task = named(name);

      if (!task) return console.error(`isard: the engine started a task the page does not know: ${name}`);

      const key = `${task}:${id}`;
      // The input is a view of the engine's memory: copied, else posting it to a worker copies the whole memory
      const input = view.slice();
      const model = MODEL_TASKS.find((name): name is ModelTask => name === task);
      const given = model ? givenWith(modelUrl(input)) : undefined;
      const request = pool.start(
        model ? { task: model, input, ...(given ? { given } : {}) } : { task, input },
        {
          result: (answer) => {
            // A result without words is none of the engine's tasks'; a vector tile's has words but its own way to
            // the engine (`VectorTiles`), named here for the type alone
            if (requests.get(key) !== request || !('words' in answer) || answer.task === 'vectors') return;
            if (!answer.more && !answer.kept) requests.delete(key);
            engine.taskArrived(
              task,
              id,
              answer.words,
              'attached' in answer ? answer.attached : undefined,
              !answer.more,
            );
          },
          failed: (error) => {
            if (requests.get(key) !== request) return;
            requests.delete(key);
            engine.taskFailed(task, id, String(error));
          },
        },
        { affinity },
      );

      requests.set(key, request);
      if (model) modelRequests.set(id, request);
    },
    cancel: letGo,
    forget: letGo,
  };
};

/** The engine class of a map (the engine on wgpu through WebGPU: one module, 3D Tiles included) and the workers
 * decoding its 3D Tiles, started with the first engine */
export class MapEngines {
  private readonly engineClass: EngineClass;
  /** The pool the map's tasks run on, for every engine of the map: its workers, or the page without them */
  private pool: TaskPool | undefined;
  private readonly options: Tiles3dEngineOptions;
  /** The pool's request of each model layer's file, by layer (the same across engines), for an IFC element's
   * properties */
  private readonly modelRequests = new Map<number, number>();

  /** The pool the tasks of the map's tiles run on (`tileTasks`), started with the first of them */
  private tilePool: TaskPool | undefined;
  private readonly quality: TilesQuality;
  private destroyed = false;

  /** `quality`: the map's, read when the pool of its tiles' tasks starts */
  constructor(engineClass: EngineClass, options: Tiles3dEngineOptions, quality: TilesQuality) {
    this.engineClass = engineClass;
    this.options = { ...options };
    this.quality = quality;
  }

  /**
   * The pool the tasks of the map's tiles run on: the vector layers' tiles, the placed things, the tiles of COGs and
   * of NITF images. A second pool of the one worker script, beside the decoding tasks' (3D Tiles, point clouds,
   * models), so that a vector tile never waits behind a long decoding: one pool for both would have to be measured no
   * slower first. At least one worker: these tasks never run in the page. `workers`: another count than
   * the map's gives a pool of its own (`own`: stopped by who asked for it)
   */
  tileTasks(workers?: number): { pool: TaskPool; own: boolean } {
    // Workers started after the map went would never be stopped
    if (this.destroyed) throw new Error('isard: the map was destroyed');

    const { workers: most, cachedMegabytes: keptMegabytes } = this.quality();
    const shared = defaultWorkerCount(most);
    const count = Math.max(1, workers ?? shared);
    const start = () => startTaskPool(this.options, undefined, { workers: count, keptMegabytes });

    if (count !== shared) return { pool: start(), own: true };
    this.tilePool ??= start();

    return { pool: this.tilePool, own: false };
  }

  /** A COG's tile read and decoded by a worker (in the page without them): an image for a raster, values for the
   * relief */
  readonly cogTile: ReadsCogTile = (url, priority, signal, read) =>
    this.fileTasks()?.cogTile(url, read, priority, signal) ?? cogTile(url, priority, signal, read);

  /** The picture of a NITF image's tile (`nitf://<file>/<image>/{z}/{x}/{y}`), made by a worker (in the page without
   * them); undefined past the image */
  readonly nitfTile: NitfTiles = (url, priority, signal) =>
    this.fileTasks()?.nitfTile(url, priority, signal) ?? nitfTilePicture(url, priority);

  /** The workers reading the tiles of files: the tiles' pool, unless the map has no workers (`workers: false` or 0,
   * or none in this browser): that is done in the page then */
  private fileTasks(): TaskPool | undefined {
    const { workers } = this.options;

    if (this.destroyed || workers === false || (workers !== undefined && workers <= 0)) return undefined;
    if (typeof Worker === 'undefined' || typeof OffscreenCanvas === 'undefined') return undefined;

    return this.tileTasks().pool;
  }

  /** A new engine drawing on `canvas` (its device asked for), with the settings and the decoding workers; `refused`:
   * see `applySettings` */
  async create(
    canvas: HTMLCanvasElement,
    redraw: () => void,
    settings: Settings,
    refused?: (error: unknown) => void,
  ): Promise<Engine> {
    // On an adapter fit for immersive sessions where the browser binds WebXR to WebGPU
    const engine = await withXrAdapters(() => this.engineClass.create(canvas, redraw, this.options.antialias));

    try {
      applySettings(engine, settings, this.nitfTile, refused);
    } catch (error) {
      engine.free();
      throw error;
    }
    this.pool ??= startTaskPool(this.options, engine);
    // Without workers the engine decodes its raster tiles' images itself
    if (!this.pool.inPage) engine.setTileLoader(this.pool);
    engine.setTasks(taskHost(this.pool, engine, this.modelRequests));

    return engine;
  }

  /** The properties of element `element` of the IFC model of layer `layer` (a picked element: its attributes and its
   * property and quantity sets by name), read from its file by the worker keeping it; `{}` for another layer, rejected
   * when that worker failed */
  async ifcProperties(layer: number, element: number): Promise<Record<string, unknown>> {
    const request = this.modelRequests.get(layer);

    if (request === undefined || !this.pool) return {};

    return JSON.parse(await this.pool.ifcProperties(request, element)) as Record<string, unknown>;
  }

  /** A feature layer's file read off the page by a decoding worker, the page's compiled features module sent with it;
   * in the page without workers (or once they all failed) */
  async readFeatures(file: FeatureFileSource, kind: GeometryKind): Promise<FeatureFileRead> {
    const module = compiledFeaturesModule();
    // A URL relative to the page, not to the worker
    const absolute = file.url === undefined ? file : { ...file, url: absoluteUrl(file.url) };
    const read = await this.pool?.readFeatures(absolute, kind, module);

    return read ?? readFeatureFile(absolute, kind, module);
  }

  /** The matrix of a custom layer's model at a position */
  customMatrix(lon: number, lat: number, altitude: number): Float32Array | undefined {
    return this.engineClass.customMatrix(lon, lat, altitude);
  }

  /** Stops the workers of both pools */
  destroy(): void {
    this.destroyed = true;
    this.tilePool?.destroy();
    this.pool?.destroy();
  }
}

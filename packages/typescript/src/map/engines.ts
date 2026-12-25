/**
 * The engine a map runs, made asynchronously (its device asked for), and the workers decoding its 3D Tiles, started
 * with the first one.
 */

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
import { type EngineClass, startTaskPool } from '../engine-loader.ts';
import type { Settings } from '../settings.ts';
import { applySettings, type NitfTiles } from '../settings.ts';
import type { GeoMapOptions } from '../types.ts';
import type { Engine, TaskHost } from '../wasm/isard_webgpu.js';
import { withXrAdapters } from './xr.ts';

/** What making the engine and its workers needs */
export type Tiles3dEngineOptions = Pick<
  GeoMapOptions,
  'workers' | 'workerUrl' | 'pointsWasmUrl' | 'tiles3dWasmUrl' | 'assetsUrl' | 'quality' | 'antialias'
>;

/** The names of the tasks the engine starts (`setTasks`) */
const ENGINE_TASKS = ['tiles3d', 'pointCloud', 'grids', 'streetWind', ...MODEL_TASKS] as const;

/**
 * The tasks of `engine` on the pool (`TaskHost`): each started under its name with a copy of its input, its results
 * handed to the engine (`taskArrived`: its words, the images a worker prepared, an IFC file's storeys as each
 * arrives), its failure said (`taskFailed`). A task the engine cancelled or forgot (its layer removed, or the engine
 * freed: a device lost, the map destroyed) hands nothing back, and what a worker kept for it goes; the next engine
 * asks again. A model's file goes with what the page gave for it (`givenWith`); `modelRequests` follows each model
 * layer's task while its model is kept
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
            if (requests.get(key) !== request || !('words' in answer)) return;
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

  constructor(engineClass: EngineClass, options: Tiles3dEngineOptions) {
    this.engineClass = engineClass;
    this.options = { ...options };
  }

  /** A new engine drawing on `canvas` (its device asked for), with the settings and the decoding workers */
  async create(
    canvas: HTMLCanvasElement,
    redraw: () => void,
    settings: Settings,
    nitfTiles: NitfTiles,
  ): Promise<Engine> {
    // On an adapter fit for immersive sessions where the browser binds WebXR to WebGPU
    const engine = await withXrAdapters(() => this.engineClass.create(canvas, redraw, this.options.antialias));

    applySettings(engine, settings, nitfTiles);
    this.pool ??= startTaskPool(this.options, engine);
    // Without workers the engine decodes its raster tiles' images itself
    if (!this.pool.inPage) engine.setTileLoader(this.pool);
    engine.setTasks(taskHost(this.pool, engine, this.modelRequests));

    return engine;
  }

  /** The properties of element `element` of the IFC model of layer `layer` (a picked element: its attributes and its
   * property and quantity sets by name), read from its file by the worker keeping it; `{}` for another layer */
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
    const base = globalThis.location?.href;
    const absolute =
      file.url !== undefined && base !== undefined ? { ...file, url: new URL(file.url, base).href } : file;
    const read = await this.pool?.readFeatures(absolute, kind, module);

    return read ?? readFeatureFile(absolute, kind, module);
  }

  /** Height of the geoid above the ellipsoid at a position, in metres */
  geoidHeight(lon: number, lat: number): number {
    return this.engineClass.geoidHeight(lon, lat);
  }

  /** The matrix of a custom layer's model at a position */
  customMatrix(lon: number, lat: number, altitude: number): Float32Array | undefined {
    return this.engineClass.customMatrix(lon, lat, altitude);
  }

  /** Stops the decoding workers */
  destroy(): void {
    this.pool?.destroy();
  }
}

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
import { type TaskPool, taskHost } from '../decoding/task-pool.ts';
import { defaultWorkerCount, type EngineClass, startTaskPool } from '../engine-loader.ts';
import type { Engine } from '../generated/wasm/isard_webgpu.js';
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
    engine.setTasks(taskHost(this.pool, engine, { given: givenWith, requests: this.modelRequests }));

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

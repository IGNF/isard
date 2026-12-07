/**
 * The engine a map runs, made asynchronously (its device asked for), and the workers decoding its 3D Tiles, started
 * with the first one.
 */

import type { TileLoader } from '../decoding/loader.ts';
import type { PageDecoder } from '../decoding/page-decoder.ts';
import { type EngineClass, startPageDecoder, startTileLoader } from '../engine-loader.ts';
import type { Settings } from '../settings.ts';
import type { GeoMapOptions } from '../types.ts';
import type { Engine, ModelTaskHost } from '../wasm/isard_webgpu.js';
import { applySettings } from './engine-settings.ts';
import { withXrAdapters } from './xr.ts';

/** What making the engine and its workers needs */
export type Tiles3dEngineOptions = Pick<
  GeoMapOptions,
  'workers' | 'workerUrl' | 'pointsWasmUrl' | 'tiles3dWasmUrl' | 'assetsUrl' | 'quality' | 'antialias'
>;

/** The model layers' files at rest, as the engine asks for them */
const AT_REST = new Float64Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]);

/** The model tasks of `engine` on the decoding workers, or in the page without them (`ModelTaskHost`): each file fetched and decoded there as a
 * glTF at rest, y-up, its images decoded by the browser, then handed back to the engine. An engine destroyed meanwhile
 * (a device lost) takes nothing: the next one asks for its models again */
const modelTasks = (loader: Pick<TileLoader | PageDecoder, 'load' | 'abort'>, engine: Engine): ModelTaskHost => {
  const handBack = (give: () => void) => {
    try {
      give();
    } catch {
      // The engine was freed: its layers are the next engine's, which loads them again
    }
  };

  return {
    start: (layer, request, url) => {
      loader.load(request, url, AT_REST, true, false, 'high').then(
        (decoded) => handBack(() => engine.modelArrived(layer, decoded)),
        (error: unknown) => handBack(() => engine.modelFailed(layer, String(error))),
      );
    },
    cancel: (request) => loader.abort(request),
  };
};

/** The engine class of a map (the engine on wgpu through WebGPU: one module, 3D Tiles included) and the workers
 * decoding its 3D Tiles, started with the first engine */
export class MapEngines {
  private readonly engineClass: EngineClass;
  private loader: TileLoader | undefined;
  private readonly options: Tiles3dEngineOptions;

  constructor(engineClass: EngineClass, options: Tiles3dEngineOptions) {
    this.engineClass = engineClass;
    this.options = { ...options };
  }

  /** A new engine drawing on `canvas` (its device asked for), with the settings and the decoding workers */
  async create(canvas: HTMLCanvasElement, redraw: () => void, settings: Settings): Promise<Engine> {
    // On an adapter fit for immersive sessions where the browser binds WebXR to WebGPU
    const engine = await withXrAdapters(() => this.engineClass.create(canvas, redraw, this.options.antialias));

    applySettings(engine, settings);
    this.loader ??= startTileLoader(this.options, engine);
    if (this.loader) engine.setTileLoader(this.loader);
    // Without workers the page decodes its models itself, with the same job
    engine.setModelTasks(modelTasks(this.loader ?? startPageDecoder(this.options, engine), engine));

    return engine;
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
    this.loader?.destroy();
  }
}

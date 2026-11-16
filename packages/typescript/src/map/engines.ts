/**
 * The engine a map runs, made asynchronously (its device asked for), and the workers decoding its 3D Tiles, started
 * with the first one.
 */

import type { TileLoader } from '../decoding/loader.ts';
import { type EngineClass, type EngineKind, engineUrl, loadEngine, startTileLoader } from '../engine-loader.ts';
import type { Settings } from '../settings.ts';
import type { GeoMapOptions } from '../types.ts';
import type { Engine } from '../wasm/isard_webgpu.js';
import { applySettings } from './engine-settings.ts';
import { withXrAdapters } from './xr.ts';

/** What making the engine and its workers needs */
export type Tiles3dEngineOptions = Pick<
  GeoMapOptions,
  | 'workers'
  | 'workerUrl'
  | 'decoders'
  | 'pointsWasmUrl'
  | 'tiles3dWasmUrl'
  | 'webgl2WasmUrl'
  | 'assetsUrl'
  | 'quality'
  | 'antialias'
>;

/** The engine class of a map (the engine on wgpu, through WebGPU or its WebGL2 fallback: one module, 3D Tiles
 * included) and the workers decoding its 3D Tiles, started with the first engine */
export class MapEngines {
  private engineClass: EngineClass;
  /** What the engine draws through: WebGPU, or its WebGL2 fallback (`fallBack`) */
  #renderer: EngineKind;
  private loader: TileLoader | undefined;
  private readonly options: Tiles3dEngineOptions;

  constructor(engineClass: EngineClass, renderer: EngineKind, options: Tiles3dEngineOptions) {
    this.engineClass = engineClass;
    this.#renderer = renderer;
    this.options = { ...options };
  }

  get renderer(): EngineKind {
    return this.#renderer;
  }

  /** The next engines through WebGL2 (a device WebGPU keeps losing or no longer gives): its module loaded */
  async fallBack(): Promise<void> {
    if (this.#renderer === 'webgl2') return;

    const bindings = await loadEngine('webgl2', engineUrl('webgl2', this.options));

    this.engineClass = bindings.Engine;
    this.#renderer = 'webgl2';
  }

  /** A new engine drawing on `canvas` (its device asked for), with the settings and the decoding workers */
  async create(canvas: HTMLCanvasElement, redraw: () => void, settings: Settings): Promise<Engine> {
    // Through WebGPU, on an adapter fit for immersive sessions where the browser binds WebXR to WebGPU
    const make = () => this.engineClass.create(canvas, redraw, this.options.antialias);
    const engine = this.#renderer === 'webgpu' ? await withXrAdapters(make) : await make();

    applySettings(engine, settings);
    this.loader ??= startTileLoader(this.options, engine);
    if (this.loader) engine.setTileLoader(this.loader);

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

/**
 * The engine a map runs, made asynchronously (its device asked for), and the workers decoding its 3D Tiles, started
 * with the first one.
 */

import type { TileLoader } from '../decoding/loader.ts';
import { type EngineClass, startTileLoader } from '../engine-loader.ts';
import type { Settings } from '../settings.ts';
import type { GeoMapOptions } from '../types.ts';
import type { Engine } from '../wasm/isard_webgpu.js';
import { applySettings } from './engine-settings.ts';
import { withXrAdapters } from './xr.ts';

/** What making the engine and its workers needs */
export type Tiles3dEngineOptions = Pick<
  GeoMapOptions,
  'workers' | 'workerUrl' | 'pointsWasmUrl' | 'tiles3dWasmUrl' | 'assetsUrl' | 'quality' | 'antialias'
>;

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

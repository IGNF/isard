/**
 * The engine a map runs, made asynchronously (its device asked for), and the workers decoding its 3D Tiles, started
 * with the first one.
 */

import type { TileLoader } from '../decoding/loader.ts';
import { type EngineClass, startTileLoader } from '../engine-loader.ts';
import type { Engine } from '../engine-type.ts';
import type { Settings } from '../settings.ts';
import type { GeoMapOptions } from '../types.ts';
import { applySettings } from './engine-settings.ts';

/** What making the engine and its workers needs */
export type Tiles3dEngineOptions = Pick<
  GeoMapOptions,
  'workers' | 'workerUrl' | 'decoders' | 'pointsWasmUrl' | 'tiles3dWasmUrl' | 'assetsUrl' | 'quality' | 'antialias'
>;

/** The methods of the WebGL2 engine the engine on wgpu does not have yet, by name, as the pages call them (#146: the
 * port's progress) */
const missing = new Set<string>();

/**
 * The engine on wgpu while it is ported (#146): a method it does not have yet does nothing and is listed in
 * `window.__isardMissing`, so that a map runs on what is there
 */
const porting = (engine: Engine): Engine =>
  new Proxy(engine, {
    get: (target, name) => {
      const value: unknown = Reflect.get(target, name);

      if (typeof value === 'function') return value.bind(target);
      // A property it has, undefined or not
      if (value !== undefined || typeof name !== 'string' || name === 'then' || name in target) return value;

      return () => {
        if (!missing.has(name)) {
          missing.add(name);
          Reflect.set(globalThis, '__isardMissing', [...missing].sort());
        }
      };
    },
  });

/** The engine class of a map (the engine on wgpu, through WebGPU or its WebGL2 fallback: one module, 3D Tiles
 * included) and the workers decoding its 3D Tiles, started with the first engine */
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
    const engine = porting(await this.engineClass.create(canvas, redraw, this.options.antialias));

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

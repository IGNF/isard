/**
 * The engine a map runs, made asynchronously (its device asked for), and the workers decoding its 3D Tiles, started
 * with the first one.
 */

import { givenWith } from '../city/model-numbers.ts';
import type { TileLoader } from '../decoding/loader.ts';
import type { PageDecoder } from '../decoding/page-decoder.ts';
import type { DecodedModel } from '../decoding/protocol.ts';
import { type EngineClass, startPageDecoder, startTileLoader } from '../engine-loader.ts';
import type { Settings } from '../settings.ts';
import type { IfcSummary } from '../types.api.ts';
import type { GeoMapOptions } from '../types.ts';
import type { Engine, ModelTaskHost } from '../wasm/isard_webgpu.js';
import { applySettings } from './engine-settings.ts';
import { withXrAdapters } from './xr.ts';

/** What making the engine and its workers needs */
export type Tiles3dEngineOptions = Pick<
  GeoMapOptions,
  'workers' | 'workerUrl' | 'pointsWasmUrl' | 'tiles3dWasmUrl' | 'assetsUrl' | 'quality' | 'antialias'
>;

/** A decoded model's bitmaps closed: nothing takes them (a COLLADA document's words have none) */
const closeBitmaps = (decoded: DecodedModel): void => {
  if (decoded instanceof BigUint64Array || 'words' in decoded) return;
  decoded.primitives.forEach((primitive) => {
    primitive.bitmap?.close();
  });
};

/**
 * The model tasks of `engine` on the decoding workers, or in the page without them (`ModelTaskHost`): each file
 * fetched and decoded there at rest, y-up (`modelLoad`): a glTF binary as a 3D Tiles content, its images decoded by
 * the browser; a COLLADA document, its textures fetched next to it or given by the page (`givenWith`), as a mesh in
 * words; an IFC file meshed by web-ifc (from the folder the page gives), as a mesh in words with its summary, parsed
 * here. A task the engine cancelled (its layer removed, or the engine freed: a device lost, the map destroyed) hands
 * nothing back, its bitmaps closed; the next engine asks for its models again
 */
const modelTasks = (loader: Pick<TileLoader | PageDecoder, 'loadModel' | 'abort'>, engine: Engine): ModelTaskHost => {
  const cancelled = new Set<number>();

  return {
    start: (layer, request, url, format) => {
      loader.loadModel(request, url, format, givenWith(url)).then(
        (decoded) => {
          if (cancelled.delete(request)) closeBitmaps(decoded);
          else if ('ifc' in decoded) engine.modelArrived(layer, decoded.words, JSON.parse(decoded.ifc) as IfcSummary);
          else engine.modelArrived(layer, decoded, undefined);
        },
        (error: unknown) => {
          if (!cancelled.delete(request)) engine.modelFailed(layer, String(error));
        },
      );
    },
    cancel: (request) => {
      cancelled.add(request);
      loader.abort(request);
    },
  };
};

/** The engine class of a map (the engine on wgpu through WebGPU: one module, 3D Tiles included) and the workers
 * decoding its 3D Tiles, started with the first engine */
export class MapEngines {
  private readonly engineClass: EngineClass;
  private loader: TileLoader | undefined;
  /** Without workers (`workers: false`), the decoding jobs the page runs itself, for every engine of the map */
  private pageDecoder: PageDecoder | undefined;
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
    const decoding = this.loader ?? this.pageDecoderFor(engine);

    engine.setModelTasks(modelTasks(decoding, engine));

    return engine;
  }

  /** The page decoder, made with the first engine (the GPU's texture formats it reads are the same for the next) */
  private pageDecoderFor(engine: Engine): PageDecoder {
    this.pageDecoder ??= startPageDecoder(this.options, engine);

    return this.pageDecoder;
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

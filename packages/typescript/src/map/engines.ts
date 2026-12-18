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
import type { TileLoader } from '../decoding/loader.ts';
import type { PageDecoder } from '../decoding/page-decoder.ts';
import type { IfcStoreyPart, PreparedImage } from '../decoding/protocol.ts';
import { type EngineClass, startPageDecoder, startTileLoader } from '../engine-loader.ts';
import type { Settings } from '../settings.ts';
import type { IfcSummary } from '../types.api.ts';
import type { GeoMapOptions } from '../types.ts';
import type {
  Engine,
  FieldTaskHost,
  ModelTaskHost,
  PointCloudTaskHost,
  Tiles3dTaskHost,
} from '../wasm/isard_webgpu.js';
import { applySettings, type NitfTiles } from './engine-settings.ts';
import { withXrAdapters } from './xr.ts';

/** What making the engine and its workers needs */
export type Tiles3dEngineOptions = Pick<
  GeoMapOptions,
  'workers' | 'workerUrl' | 'pointsWasmUrl' | 'tiles3dWasmUrl' | 'assetsUrl' | 'quality' | 'antialias'
>;

/** The bitmaps among images a worker prepared closed: nothing takes them */
const closeBitmaps = (images: PreparedImage[] | undefined): void => {
  images?.forEach((image) => {
    if (image && 'close' in image) image.close();
  });
};

/**
 * The 3D Tiles contents' tasks of `engine` on the decoding workers, or in the page without them (`Tiles3dTaskHost`):
 * each task's words and images handed to the engine (`tiles3dArrived`), its failure said (`tiles3dFailed`); a task the
 * engine cancelled hands nothing back, its bitmaps closed
 */
const tiles3dTasks = (
  loader: Pick<TileLoader | PageDecoder, 'loadTiles3d' | 'abort'>,
  engine: Engine,
): Tiles3dTaskHost => {
  // The tasks running, and those among them the engine cancelled (one that already finished is not kept)
  const running = new Set<number>();
  const cancelled = new Set<number>();
  const settled = (request: number): boolean => {
    running.delete(request);

    return cancelled.delete(request);
  };

  return {
    start: (request, input) => {
      running.add(request);
      // The input is a view of the engine's memory: copied, else posting it to a worker copies the whole memory
      loader.loadTiles3d(request, input.slice()).then(
        ({ words, images }) => {
          if (settled(request)) closeBitmaps(images);
          else engine.tiles3dArrived(request, words, images);
        },
        (error: unknown) => {
          if (!settled(request)) engine.tiles3dFailed(request, String(error));
        },
      );
    },
    cancel: (request) => {
      if (!running.has(request)) return;
      cancelled.add(request);
      loader.abort(request);
    },
  };
};

/**
 * Tasks of `engine` whose result is words on the decoding workers, or in the page without them (`load`): each task's
 * words handed to the engine (`arrived`), its failure said (`failed`); a task the engine cancelled hands nothing back.
 * The point clouds' (`PointCloudTaskHost`), the files of grids' and the street wind's (`FieldTaskHost`)
 */
const wordTasks = (
  load: (request: number, input: Uint8Array<ArrayBuffer>) => Promise<{ words: BigUint64Array<ArrayBuffer> }>,
  abort: (request: number) => void,
  arrived: (request: number, words: BigUint64Array<ArrayBuffer>) => void,
  failed: (request: number, error: string) => void,
): PointCloudTaskHost & FieldTaskHost => {
  // The tasks running, and those among them the engine cancelled (one that already finished is not kept)
  const running = new Set<number>();
  const cancelled = new Set<number>();
  const settled = (request: number): boolean => {
    running.delete(request);

    return cancelled.delete(request);
  };

  return {
    start: (request, input) => {
      running.add(request);
      // The input is a view of the engine's memory: copied, else posting it to a worker copies the whole memory
      load(request, input.slice()).then(
        ({ words }) => {
          if (!settled(request)) arrived(request, words);
        },
        (error: unknown) => {
          if (!settled(request)) failed(request, String(error));
        },
      );
    },
    cancel: (request) => {
      if (!running.has(request)) return;
      cancelled.add(request);
      abort(request);
    },
  };
};

/** What the model tasks use of the decoding workers, or of the page decoding without them */
type ModelDecoding = Pick<TileLoader | PageDecoder, 'loadModel' | 'abort' | 'forget'>;

/**
 * The model tasks of `engine` on the decoding workers, or in the page without them (`ModelTaskHost`): each file
 * fetched and decoded there at rest (`modelLoad`): a glTF binary as a mesh in words, its images prepared for the GPU
 * there; a COLLADA document, its textures fetched next to it or given by the page (`givenWith`), as a mesh in
 * words; an IFC file meshed by web-ifc (from the folder the page gives) storey by storey, each storey handed to the
 * engine as it arrives (its summary, with the first, parsed here), its file kept open there for its elements'
 * properties until the engine forgets it. A task the engine cancelled (its layer removed, or the engine freed: a
 * device lost, the map destroyed) hands nothing back, its bitmaps closed, an IFC file then closed; the next engine
 * asks for its models again. `requests` follows each layer's request while its model is kept
 */
const modelTasks = (loader: ModelDecoding, engine: Engine, requests: Map<number, number>): ModelTaskHost => {
  const cancelled = new Set<number>();
  // The layer of a request no longer followed
  const unfollow = (request: number) => {
    requests.forEach((r, layer) => {
      if (r === request) requests.delete(layer);
    });
  };

  return {
    start: (layer, request, url, format) => {
      const storeyArrived = ({ words, storey, summary, last }: IfcStoreyPart) => {
        if (cancelled.has(request)) return;
        engine.ifcStoreyArrived(
          layer,
          words,
          storey,
          summary === undefined ? undefined : (JSON.parse(summary) as IfcSummary),
          last,
        );
      };

      requests.set(layer, request);
      loader.loadModel(request, url, format, givenWith(url), storeyArrived).then(
        (decoded) => {
          if (cancelled.delete(request)) {
            if (!('storey' in decoded)) closeBitmaps(decoded.images);
            loader.forget(request);
          } else if ('storey' in decoded) storeyArrived(decoded);
          else engine.modelArrived(layer, decoded.words, decoded.images);
        },
        (error: unknown) => {
          if (!cancelled.delete(request)) engine.modelFailed(layer, String(error));
        },
      );
    },
    cancel: (request) => {
      cancelled.add(request);
      unfollow(request);
      loader.abort(request);
    },
    forget: (request) => {
      unfollow(request);
      loader.forget(request);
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
  /** The request of each model layer's file, by layer (the same across engines), for an IFC element's properties */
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
    this.loader ??= startTileLoader(this.options, engine);
    if (this.loader) engine.setTileLoader(this.loader);
    // Without workers the page decodes its models itself, with the same job
    const decoding = this.loader ?? this.pageDecoderFor(engine);

    engine.setModelTasks(modelTasks(decoding, engine, this.modelRequests));
    engine.setTiles3dTasks(tiles3dTasks(decoding, engine));
    engine.setPointCloudTasks(
      wordTasks(
        (request, input) => decoding.loadPointCloud(request, input),
        (request) => decoding.abort(request),
        (request, words) => engine.pointCloudArrived(request, words),
        (request, error) => engine.pointCloudFailed(request, error),
      ),
    );
    engine.setGridTasks(
      wordTasks(
        (request, input) => decoding.loadGrids(request, input),
        (request) => decoding.abort(request),
        (request, words) => engine.gridsArrived(request, words),
        (request, error) => engine.gridsFailed(request, error),
      ),
    );
    engine.setStreetWindTasks(
      wordTasks(
        (request, input) => decoding.loadStreetWind(request, input),
        (request) => decoding.abort(request),
        (request, words) => engine.streetWindArrived(request, words),
        (request, error) => engine.streetWindFailed(request, error),
      ),
    );

    return engine;
  }

  /** The page decoder, made with the first engine (the GPU's texture formats it reads are the same for the next) */
  private pageDecoderFor(engine: Engine): PageDecoder {
    this.pageDecoder ??= startPageDecoder(this.options, engine);

    return this.pageDecoder;
  }

  /** The properties of element `element` of the IFC model of layer `layer` (a picked element: its attributes and its
   * property and quantity sets by name), read from its file by the worker keeping it; `{}` for another layer */
  async ifcProperties(layer: number, element: number): Promise<Record<string, unknown>> {
    const request = this.modelRequests.get(layer);
    const decoding = this.loader ?? this.pageDecoder;

    if (request === undefined || !decoding) return {};

    return JSON.parse(await decoding.ifcProperties(request, element)) as Record<string, unknown>;
  }

  /** A feature layer's file read off the page by a decoding worker, the page's compiled features module sent with it;
   * in the page without workers (or once they all failed) */
  async readFeatures(file: FeatureFileSource, kind: GeometryKind): Promise<FeatureFileRead> {
    const module = compiledFeaturesModule();
    // A URL relative to the page, not to the worker
    const base = globalThis.location?.href;
    const absolute =
      file.url !== undefined && base !== undefined ? { ...file, url: new URL(file.url, base).href } : file;
    const read = await this.loader?.readFeatures(absolute, kind, module);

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
    this.loader?.destroy();
  }
}

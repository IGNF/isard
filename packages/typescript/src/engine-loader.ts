/**
 * The engine (WebGPU), downloaded, compiled and instantiated once per page; the decoding workers of 3D Tiles; the
 * engine of a destroyed map.
 */

import { TaskPool } from './decoding/task-pool.ts';
import { qualitySettings } from './generated/map/module.ts';
import type { MapModel } from './generated/wasm/isard_map.js';
import type { Camera, Engine } from './generated/wasm/isard_webgpu.js';
import type { LonLat } from './geodesy/lon-lat.ts';
import type { GeoMapOptions } from './types.ts';
import { absoluteUrl } from './util/absolute-url.ts';
import { compileModule } from './util/compile.ts';
import { touchScreen } from './util/device.ts';

/** The class of the engine: made asynchronously, its device asked for (it has no constructor); its statics */
export type EngineClass = Pick<typeof Engine, 'customMatrix' | 'geoidHeight'> & {
  create: (canvas: HTMLCanvasElement, redraw: () => void, antialias?: boolean) => Promise<Engine>;
};

/** The engine loaded: its compiled module, its class, and the module's calls that need no engine (a map's device may be
 * lost meanwhile) */
export type Bindings = Omit<typeof import('./generated/wasm/isard_webgpu.js'), 'Engine'> & {
  module: WebAssembly.Module;
  Engine: EngineClass;
};

/**
 * isard draws through WebGPU only: rejects, before the engine is downloaded, where the browser gives no adapter (no
 * `navigator.gpu`, a device or a browser without WebGPU, or WebGPU turned off)
 */
export const requireWebGpu = async (): Promise<void> => {
  const gpu: unknown = typeof navigator === 'undefined' ? undefined : Reflect.get(navigator, 'gpu');
  const requestAdapter: unknown = gpu && typeof gpu === 'object' ? Reflect.get(gpu, 'requestAdapter') : undefined;
  // The browser's refusal, when it rejects instead of giving null: the cause of the error below
  let refusal: unknown;
  const adapter: unknown =
    typeof requestAdapter === 'function'
      ? await Promise.resolve(Reflect.apply(requestAdapter, gpu, [])).catch((error: unknown) => {
          refusal = error;

          return null;
        })
      : undefined;

  if (!adapter) {
    throw new Error(
      requestAdapter
        ? 'isard: WebGPU is not available: this browser gave no GPU adapter (WebGPU turned off, or the device has none)'
        : 'isard: WebGPU is not available: this browser has none (navigator.gpu), and isard draws through WebGPU only',
      refusal === undefined ? undefined : { cause: refusal },
    );
  }
};

/** The engine, compiled once per page */
let engine: Promise<Bindings> | undefined;
/** The engine's module once instantiated, for the calls that cannot wait (`loadedEngine`) */
let loaded: Bindings | undefined;
/** Its module compiled */
let compiled: Promise<WebAssembly.Module> | undefined;

/** @internal Forgets the engine loaded (tests) */
export const forgetEngines = (): void => {
  engine = undefined;
  compiled = undefined;
};

/** The files a map loads at run time, next to the module unless given elsewhere */
export type AssetFile =
  | 'isard_webgpu_bg.wasm'
  | 'isard_points_bg.wasm'
  | 'isard_potree_bg.wasm'
  | 'isard_tiles3d_bg.wasm'
  | 'isard_sog_bg.wasm'
  | 'isard_draco_bg.wasm'
  | 'isard_ktx2_bg.wasm'
  | 'isard_collada_bg.wasm'
  | 'isard_ifc_bg.wasm'
  | 'isard_vector_tiles_bg.wasm'
  | 'isard_archives_bg.wasm'
  | 'isard_nitf_bg.wasm'
  | 'isard_regrid_bg.wasm'
  | 'isard_grid_bg.wasm'
  | 'isard_coordinate_grids_bg.wasm'
  | 'isard_report_bg.wasm'
  | 'isard_services_bg.wasm'
  | 'decoder.worker.js'
  | 'decoder.page.js';

/** The folder the assets are served from for the whole page, as `isard/vite` sets it; undefined: next to the module */
const pageAssets = (): string | undefined => {
  const url: unknown = Reflect.get(globalThis, 'isardAssetsUrl');

  return typeof url === 'string' ? url : undefined;
};

/** A file `assetUrl` does not name: TypeScript refuses the call as soon as `AssetFile` has one more */
const unknownFile = (file: never): never => {
  throw new Error(`isard: ${String(file)} is not a file of isard`);
};

/**
 * Where a file of isard is loaded from: its own option, else in the folder `assetsUrl` (the option, or the page's
 * as `isard/vite` sets it), else next to the module (`import.meta.url`)
 */
export const assetUrl = (
  file: AssetFile,
  explicit: string | URL | undefined,
  assetsUrl?: string | URL,
): string | URL => {
  if (explicit) return explicit;

  const folder = assetsUrl ?? pageAssets();

  if (folder) {
    const base = typeof document === 'undefined' ? undefined : document.baseURI;
    const dir = String(folder).endsWith('/') ? String(folder) : `${String(folder)}/`;

    return new URL(file, base ? new URL(dir, base) : dir);
  }
  // Each URL written out: a bundler finds the files to serve by reading `new URL('…', import.meta.url)` in the source,
  // which a name made at run time would hide from it
  switch (file) {
    case 'isard_webgpu_bg.wasm':
      return new URL('./isard_webgpu_bg.wasm', import.meta.url);
    case 'isard_points_bg.wasm':
      return new URL('./isard_points_bg.wasm', import.meta.url);
    case 'isard_potree_bg.wasm':
      return new URL('./isard_potree_bg.wasm', import.meta.url);
    case 'isard_tiles3d_bg.wasm':
      return new URL('./isard_tiles3d_bg.wasm', import.meta.url);
    case 'isard_sog_bg.wasm':
      return new URL('./isard_sog_bg.wasm', import.meta.url);
    case 'isard_draco_bg.wasm':
      return new URL('./isard_draco_bg.wasm', import.meta.url);
    case 'isard_ktx2_bg.wasm':
      return new URL('./isard_ktx2_bg.wasm', import.meta.url);
    case 'isard_collada_bg.wasm':
      return new URL('./isard_collada_bg.wasm', import.meta.url);
    case 'isard_ifc_bg.wasm':
      return new URL('./isard_ifc_bg.wasm', import.meta.url);
    case 'isard_vector_tiles_bg.wasm':
      return new URL('./isard_vector_tiles_bg.wasm', import.meta.url);
    case 'isard_archives_bg.wasm':
      return new URL('./isard_archives_bg.wasm', import.meta.url);
    case 'isard_nitf_bg.wasm':
      return new URL('./isard_nitf_bg.wasm', import.meta.url);
    case 'isard_regrid_bg.wasm':
      return new URL('./isard_regrid_bg.wasm', import.meta.url);
    case 'isard_grid_bg.wasm':
      return new URL('./isard_grid_bg.wasm', import.meta.url);
    case 'isard_coordinate_grids_bg.wasm':
      return new URL('./isard_coordinate_grids_bg.wasm', import.meta.url);
    case 'isard_report_bg.wasm':
      return new URL('./isard_report_bg.wasm', import.meta.url);
    case 'isard_services_bg.wasm':
      return new URL('./isard_services_bg.wasm', import.meta.url);
    case 'decoder.worker.js':
      return new URL('./decoder.worker.js', import.meta.url);
    case 'decoder.page.js':
      return new URL('./decoder.page.js', import.meta.url);
    default:
      return unknownFile(file);
  }
};

/** Where the engine is loaded from: the option, the assets' folder, or next to the module */
export const engineUrl = (options: Pick<GeoMapOptions, 'webgpuWasmUrl' | 'assetsUrl'>): string | URL =>
  assetUrl('isard_webgpu_bg.wasm', options.webgpuWasmUrl, options.assetsUrl);

/** Downloads and compiles the engine (once per page, unless it failed: a later call tries again) */
const compileEngine = (url: string | URL): Promise<WebAssembly.Module> => {
  if (compiled) return compiled;

  const compiling = compileModule(url, 'the engine').catch((error: unknown) => {
    // A later call tries again (a network error, a wrong URL fixed)
    compiled = undefined;
    throw error;
  });

  compiled = compiling;

  return compiling;
};

/** The engine's module once loaded by the first map (`GeoMap.create` loads it before making its map) */
export const engineBindings = (): Promise<Bindings> =>
  engine ?? Promise.reject(new Error('isard: no map has loaded the engine yet'));

/** The engine's module, for a call that cannot wait: throws if no map has loaded it yet */
export const loadedEngine = (): Bindings => {
  if (!loaded) throw new Error('isard: no map has loaded the engine yet');

  return loaded;
};

/** The engine compiled and instantiated with its bindings (once per page, unless it failed) */
export const loadEngine = (url: string | URL): Promise<Bindings> => {
  if (engine) return engine;

  const loading = (async () => {
    // The bindings by dynamic import: an application bundles them with the engine's first map
    const [module, bindings] = await Promise.all([compileEngine(url), import('./generated/wasm/isard_webgpu.js')]);

    await bindings.default({ module_or_path: module });

    loaded = { ...bindings, module, Engine: bindings.Engine as unknown as EngineClass };

    return loaded;
  })().catch((error: unknown) => {
    engine = undefined;
    throw error;
  });

  engine = loading;

  return loading;
};

/** Where the workers load the point cloud module from (`isard_points_bg.wasm`, the LAZ decoder): the option, or next
 * to the module; absolute, the workers being elsewhere */
export const pointsUrl = (options: Pick<GeoMapOptions, 'pointsWasmUrl' | 'assetsUrl'>): string => {
  const url = assetUrl('isard_points_bg.wasm', options.pointsWasmUrl, options.assetsUrl);

  return absoluteUrl(url);
};

/** Where the decoding workers load the Potree module from (`isard_potree_bg.wasm`: the point cloud module with Brotli,
 * for Potree 2.0's BROTLI nodes): beside the point cloud module's, or in `assetsUrl` */
export const potreeUrl = (options: Pick<GeoMapOptions, 'pointsWasmUrl' | 'assetsUrl'>): string => {
  const beside = options.pointsWasmUrl ? pointsUrl(options) : undefined;
  const url =
    beside && URL.canParse('isard_potree_bg.wasm', beside)
      ? new URL('isard_potree_bg.wasm', beside)
      : assetUrl('isard_potree_bg.wasm', undefined, options.assetsUrl);

  return absoluteUrl(url);
};

/** Where the decoding workers load the 3D Tiles module from (`isard_tiles3d_bg.wasm`: a tile's content decoded for
 * the GPU): the option, or next to the module; absolute, the workers being elsewhere */
export const tiles3dUrl = (options: Pick<GeoMapOptions, 'tiles3dWasmUrl' | 'assetsUrl'>): string => {
  const url = assetUrl('isard_tiles3d_bg.wasm', options.tiles3dWasmUrl, options.assetsUrl);

  return absoluteUrl(url);
};

/** Where the decoding workers load a module beside the 3D Tiles module from: the SOG module (`isard_sog_bg.wasm`: SOG
 * splats' WebP images decoded, for `addSplats`), the Draco module (`isard_draco_bg.wasm`: Draco geometry decoded), the
 * KTX2 module (`isard_ktx2_bg.wasm`: KTX2 images transcoded), the COLLADA module (`isard_collada_bg.wasm`: COLLADA
 * models read), the IFC module (`isard_ifc_bg.wasm`: IFC models read); beside the 3D Tiles module's, or in `assetsUrl`
 * (absolute, the workers being elsewhere) */
export const decoderModuleUrl = (
  file:
    | 'isard_sog_bg.wasm'
    | 'isard_draco_bg.wasm'
    | 'isard_ktx2_bg.wasm'
    | 'isard_collada_bg.wasm'
    | 'isard_ifc_bg.wasm',
  options: Pick<GeoMapOptions, 'tiles3dWasmUrl' | 'assetsUrl'>,
): string => {
  const beside = options.tiles3dWasmUrl ? tiles3dUrl(options) : undefined;
  const url =
    beside && URL.canParse(file, beside) ? new URL(file, beside) : assetUrl(file, undefined, options.assetsUrl);

  return absoluteUrl(url);
};

/** Where the workers load the vector tiles module from (`isard_vector_tiles_bg.wasm`: the vector tiles read, and those
 * of `vectors()` made ready for the GPU off the main thread): the option, or next to the module; absolute, the workers
 * being elsewhere */
export const vectorTilesUrl = (options: Pick<GeoMapOptions, 'vectorTilesWasmUrl' | 'assetsUrl'>): string => {
  const url = assetUrl('isard_vector_tiles_bg.wasm', options.vectorTilesWasmUrl, options.assetsUrl);

  return absoluteUrl(url);
};

/** Where the workers load the grid module from (`isard_grid_bg.wasm`: GRIB2 and NetCDF files read into grids): the
 * option, or next to the module (absolute: the workers resolve it against their own URL otherwise) */
export const gridUrl = (options: Pick<GeoMapOptions, 'gridWasmUrl' | 'assetsUrl'>): string => {
  const url = assetUrl('isard_grid_bg.wasm', options.gridWasmUrl, options.assetsUrl);

  return absoluteUrl(url);
};

/** Where the page loads the coordinate grids module from (`isard_coordinate_grids_bg.wasm`: the MGRS grid's and a
 * CRS grid's lines and labels), with the first grid: in `assetsUrl`, or next to the module */
export const coordinateGridsUrl = (options: Pick<GeoMapOptions, 'assetsUrl'>): string | URL =>
  assetUrl('isard_coordinate_grids_bg.wasm', undefined, options.assetsUrl);

/** Where the page loads the report module from (`isard_report_bg.wasm`: the reading of what `GeoMap.report` recorded),
 * with the first report: in `assetsUrl`, or next to the module */
export const reportUrl = (options: Pick<GeoMapOptions, 'assetsUrl'>): string | URL =>
  assetUrl('isard_report_bg.wasm', undefined, options.assetsUrl);

/** Where the page loads the services module from (`isard_services_bg.wasm`: the requests of geocoding, routes,
 * altitudes and catalogs written, their answers read), with the first service asked: in `assetsUrl`, or next to the
 * module */
export const servicesUrl = (options: Pick<GeoMapOptions, 'assetsUrl'>): string | URL =>
  assetUrl('isard_services_bg.wasm', undefined, options.assetsUrl);

/** Default size of a pool of workers: cores - 1, 1 to `most` (4 by default, fewer at a lower quality) */
export const defaultWorkerCount = (most = 4): number => {
  return Math.min(most, Math.max(1, (typeof navigator !== 'undefined' ? navigator.hardwareConcurrency || 2 : 2) - 1));
};

/** How many decoding workers the map runs: none when turned off (`workers: false` or 0) or when this environment has
 * no workers; without a count, as many as the map's starting quality allows */
const decodingWorkers = (options: Pick<GeoMapOptions, 'workers' | 'quality'>): number => {
  const count =
    options.workers ?? defaultWorkerCount(qualitySettings(options.quality ?? 'high', touchScreen()).workers);

  return count === false || count <= 0 || typeof Worker === 'undefined' ? 0 : count;
};

/** @internal For a map without decoding workers, the page's decoding jobs and their module loaded and compiled while the engine
 * loads, so that its first model does not wait for them (as when the engine's own module decoded them) */
export const preparePageDecoder = (
  options: Pick<GeoMapOptions, 'workers' | 'quality' | 'tiles3dWasmUrl' | 'assetsUrl'>,
): void => {
  if (decodingWorkers(options) > 0) return;
  // A failure is said by the first task, which loads them again
  import(/* @vite-ignore */ String(assetUrl('decoder.page.js', undefined, options.assetsUrl))).then(
    ({ prepare }) => prepare(tiles3dUrl(options)),
    () => undefined,
  );
};

/** The pool a map's tasks run on: its workers, unless turned off (`workers: false` or 0, or no workers in this
 * environment: the tasks then run in the page); without a count, as many as the map's starting quality allows.
 * `tiles`: the pool of the tasks of the map's tiles instead (`MapEngines.tileTasks`), of that many workers keeping
 * that many megabytes of source tiles together */
export const startTaskPool = (
  options: Pick<
    GeoMapOptions,
    | 'workers'
    | 'workerUrl'
    | 'pointsWasmUrl'
    | 'tiles3dWasmUrl'
    | 'gridWasmUrl'
    | 'vectorTilesWasmUrl'
    | 'assetsUrl'
    | 'quality'
  >,
  engine: Pick<Engine, 'textureFormats'> | undefined,
  tiles?: { workers: number; keptMegabytes: number },
): TaskPool =>
  new TaskPool(
    assetUrl('decoder.worker.js', options.workerUrl, options.assetsUrl),
    tiles?.workers ?? decodingWorkers(options),
    String(assetUrl('decoder.page.js', undefined, options.assetsUrl)),
    {
      tiles3d: tiles3dUrl(options),
      draco: decoderModuleUrl('isard_draco_bg.wasm', options),
      ktx2: decoderModuleUrl('isard_ktx2_bg.wasm', options),
      collada: decoderModuleUrl('isard_collada_bg.wasm', options),
      ifc: decoderModuleUrl('isard_ifc_bg.wasm', options),
      points: pointsUrl(options),
      sog: decoderModuleUrl('isard_sog_bg.wasm', options),
      potree: potreeUrl(options),
      grid: gridUrl(options),
      vectorTiles: vectorTilesUrl(options),
    },
    // The tiles' tasks prepare no texture: their pool starts without an engine
    engine?.textureFormats() ?? { astc: false, bptc: false, etc: false, s3tc: false },
    tiles?.keptMegabytes,
  );

/** An object of a module in the place of one that is gone: every method a no-op returning undefined, but `answers` */
const standIn = <T extends object>(answers: Partial<T>): T =>
  new Proxy(
    {},
    {
      // `then`: not a promise, an `async` function may return it
      get: (_, name) => (name === 'then' ? undefined : (Reflect.get(answers, name) ?? (() => undefined))),
    },
  ) as T;

/** A center as the engine reads it: a pair, or MapLibre's `{ lng, lat }` and `{ lon, lat }` */
const pairOf = (center: LonLat | { lng?: number; lon?: number; lat: number }): LonLat =>
  Array.isArray(center) ? center : [center.lng ?? center.lon ?? Number.NaN, center.lat];

/** The engine of a map that has none, destroyed or while its device is lost: every method a no-op returning
 * undefined, but the camera (the last one set: the next engine takes it) and the answers their callers read at once,
 * empty: a method whose result is indexed or walked without a test needs its own here */
export const destroyedEngine = (camera: Camera): Engine => {
  const state = { camera };

  return standIn<Engine>({
    camera: () => state.camera,
    // What it leaves out (or gives undefined) kept, as the engine's `setCamera`
    setCamera: ({ center, ...angles }: Partial<Camera>) => {
      const given = Object.entries(angles).filter(([, value]) => value !== undefined);

      state.camera = { ...state.camera, ...Object.fromEntries(given), ...(center && { center: pairOf(center) }) };
    },
    bounds: () => [-180, -85, 180, 85],
    memory: () => new Float64Array(),
    gpuTimings: () => new Float64Array(),
    stats: () => [],
    // What stands behind the camera: a `Panel` hides
    localMatrix: () => new Float32Array(16),
  });
};

/** The map kept across the engines (`MapModel`) once its map is destroyed: its time, its clock and its quality as they
 * were, every change without effect */
export const destroyedModel = (model: MapModel): MapModel => {
  const [time, clock, quality] = [model.timeMs(), model.clock(), model.quality()];

  return standIn<MapModel>({
    time: () => new Date(time),
    timeMs: () => time,
    clock: () => clock,
    playing: () => false,
    quality: () => quality,
    ids: () => new Uint32Array(),
    sunLight: () => new Float64Array(),
  });
};

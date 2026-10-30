/**
 * The two builds of the engine, downloaded, compiled and instantiated once per page; the decoding workers of 3D Tiles;
 * the engine of a destroyed map.
 */

import { defaultWorkerCount } from './basemap/workerpool.ts';
import { DEFAULT_DECODERS } from './decoding/decoders.ts';
import { TileLoader } from './decoding/loader.ts';
import type { Engine } from './engine-type.ts';
import { QUALITY, startLevel } from './map/quality.ts';
import type { GeoMapOptions } from './types.ts';
import type { Camera, Engine as WebGl2Engine } from './wasm/isard.js';

/** The class of an engine build: its constructor and its static `customMatrix` (custom layers) */
export type EngineClass = (new (
  canvas: HTMLCanvasElement,
  redraw: () => void,
  antialias?: boolean,
) => Engine) &
  Pick<typeof WebGl2Engine, 'customMatrix' | 'geoidHeight'> & {
    /** The engine on wgpu (#146): made asynchronously, its device asked for (it has no constructor) */
    create?: (canvas: HTMLCanvasElement, redraw: () => void, antialias?: boolean) => Promise<Engine>;
  };

/** An engine loaded: its compiled module and its class */
export interface Bindings {
  module: WebAssembly.Module;
  Engine: EngineClass;
}

/** `core`: the engine without 3D Tiles; `full`: with them; `gpu`: the engine on wgpu through WebGPU, `gpu-gl` through
 * wgpu's WebGL2 fallback (#146) */
export type EngineKind = 'core' | 'full' | 'webgpu' | 'webgl2';

/** The engine on wgpu a map runs (#146): WebGPU where the browser gives an adapter, else wgpu's WebGL2 fallback;
 * `renderer` forces one */
export const rendererKind = async (renderer: 'auto' | 'webgpu' | 'webgl2' = 'auto'): Promise<'webgpu' | 'webgl2'> => {
  if (renderer !== 'auto') return renderer;

  const gpu: unknown = typeof navigator === 'undefined' ? undefined : Reflect.get(navigator, 'gpu');
  const request: unknown = gpu && typeof gpu === 'object' ? Reflect.get(gpu, 'requestAdapter') : undefined;

  if (typeof request !== 'function') return 'webgl2';
  try {
    return (await Reflect.apply(request, gpu, [])) ? 'webgpu' : 'webgl2';
  } catch {
    return 'webgl2';
  }
};

/** The two builds of the engine, each compiled once per page: `core` without 3D Tiles (a third smaller), loaded by
 * every map; `full` with them, loaded for the first 3D Tiles layer, its module shared with the decoding workers. The
 * core engine has the same API but the 3D Tiles methods: its class is typed as the full one. */
const engines: Partial<Record<EngineKind, Promise<Bindings>>> = {};
/** The modules compiled (downloaded and compiled off the main thread, not instantiated): `tiles3d: 'preload'`
 * compiles the full engine ahead, its first 3D Tiles layer then only instantiates it */
const modules: Partial<Record<EngineKind, Promise<WebAssembly.Module>>> = {};

/** @internal Forgets the engines loaded (tests) */
export const forgetEngines = (): void => {
  (['core', 'full', 'webgpu', 'webgl2'] as const).forEach((kind) => {
    delete engines[kind];
    delete modules[kind];
  });
};

/** The files a map loads at run time, next to the module unless given elsewhere */
export type AssetFile =
  | 'isard_bg.wasm'
  | 'isard_core_bg.wasm'
  | 'isard_webgpu_bg.wasm'
  | 'isard_webgl2_bg.wasm'
  | 'isard_points_bg.wasm'
  | 'isard_tiles3d_bg.wasm'
  | 'isard_tess_bg.wasm'
  | 'isard_grid_bg.wasm'
  | 'decoder.worker.js'
  | 'basemap.worker.js';

/** The folder the assets are served from for the whole page, as `isard/vite` sets it; undefined: next to the module */
const pageAssets = (): string | undefined => {
  const url: unknown = Reflect.get(globalThis, 'isardAssetsUrl');

  return typeof url === 'string' ? url : undefined;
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
  switch (file) {
    case 'isard_bg.wasm':
      return new URL('./isard_bg.wasm', import.meta.url);
    case 'isard_core_bg.wasm':
      return new URL('./isard_core_bg.wasm', import.meta.url);
    case 'isard_webgpu_bg.wasm':
      return new URL('./isard_webgpu_bg.wasm', import.meta.url);
    case 'isard_webgl2_bg.wasm':
      return new URL('./isard_webgl2_bg.wasm', import.meta.url);
    case 'isard_points_bg.wasm':
      return new URL('./isard_points_bg.wasm', import.meta.url);
    case 'isard_tiles3d_bg.wasm':
      return new URL('./isard_tiles3d_bg.wasm', import.meta.url);
    case 'isard_tess_bg.wasm':
      return new URL('./isard_tess_bg.wasm', import.meta.url);
    case 'isard_grid_bg.wasm':
      return new URL('./isard_grid_bg.wasm', import.meta.url);
    case 'decoder.worker.js':
      return new URL('./decoder.worker.js', import.meta.url);
    default:
      return new URL('./basemap.worker.js', import.meta.url);
  }
};

/** Where a build of the engine is loaded from: the option, the assets' folder, or next to the module */
export const engineUrl = (
  kind: EngineKind,
  options: Pick<GeoMapOptions, 'wasmUrl' | 'coreWasmUrl' | 'webgpuWasmUrl' | 'webgl2WasmUrl' | 'assetsUrl'>,
): string | URL => {
  switch (kind) {
    case 'full':
      return assetUrl('isard_bg.wasm', options.wasmUrl, options.assetsUrl);
    case 'webgpu':
      return assetUrl('isard_webgpu_bg.wasm', options.webgpuWasmUrl, options.assetsUrl);
    case 'webgl2':
      return assetUrl('isard_webgl2_bg.wasm', options.webgl2WasmUrl, options.assetsUrl);
    default:
      return assetUrl('isard_core_bg.wasm', options.coreWasmUrl, options.assetsUrl);
  }
};

/** Downloads and compiles a build (once per page, unless it failed: a later call tries again) */
const compileEngine = (kind: EngineKind, url: string | URL): Promise<WebAssembly.Module> => {
  const compiled = modules[kind];

  if (compiled) return compiled;

  const compiling = compile(url).catch((error: unknown) => {
    // A later call tries again (a network error, a wrong URL fixed)
    delete modules[kind];
    throw error;
  });

  modules[kind] = compiling;

  return compiling;
};

/** The bindings of a build, by dynamic import: an application bundles the ones it loads only */
const bindingsOf = (kind: EngineKind) => {
  switch (kind) {
    case 'core':
      return import('./wasm/isard_core.js');
    case 'webgpu':
      return import('./wasm/isard_webgpu.js');
    case 'webgl2':
      return import('./wasm/isard_webgl2.js');
    default:
      return import('./wasm/isard.js');
  }
};

/** A build compiled and instantiated with its bindings (once per page, unless it failed) */
export const loadEngine = (kind: EngineKind, url: string | URL): Promise<Bindings> => {
  const loaded = engines[kind];

  if (loaded) return loaded;

  const loading = (async () => {
    // The bindings by dynamic import: an application bundles the ones it loads only
    const [module, bindings] = await Promise.all([compileEngine(kind, url), bindingsOf(kind)]);

    await bindings.default({ module_or_path: module });

    return { module, Engine: bindings.Engine as unknown as EngineClass };
  })().catch((error: unknown) => {
    delete engines[kind];
    throw error;
  });

  engines[kind] = loading;

  return loading;
};

/** The full engine for a map on the core one, resolved in a task of its own, not in the one that instantiated it:
 * the map rebuilt on it there, two shorter tasks */
export const loadFullEngineLater = (url: string | URL): Promise<Bindings> => {
  return loadEngine('full', url).then(
    (bindings) => new Promise<Bindings>((resolve) => setTimeout(() => resolve(bindings), 0)),
  );
};

/** Downloads and compiles the full engine when the page is idle, without running it; a failure is left to the first
 * 3D Tiles layer, which tries again */
export const preloadFullEngine = (url: string | URL, wanted: () => boolean): void => {
  const start = () => {
    if (wanted()) compileEngine('full', url).catch(() => undefined);
  };

  if (typeof requestIdleCallback === 'function') requestIdleCallback(start, { timeout: 2000 });
  else setTimeout(start, 0);
};

const compile = async (url: string | URL): Promise<WebAssembly.Module> => {
  const response = await fetch(url);

  // The engine named: a page fails here first
  if (!response.ok) throw new Error(`isard: failed to load the engine from ${url}: ${response.status}`);
  try {
    return await WebAssembly.compileStreaming(response.clone());
  } catch {
    // Servers that do not send application/wasm
    return WebAssembly.compile(await response.arrayBuffer());
  }
};

/** Where the workers load the point cloud module from (`isard_points_bg.wasm`, the LAZ decoder): the option, or next
 * to the module; absolute, the workers being elsewhere */
export const pointsUrl = (options: Pick<GeoMapOptions, 'pointsWasmUrl' | 'assetsUrl'>): string => {
  const url = assetUrl('isard_points_bg.wasm', options.pointsWasmUrl, options.assetsUrl);
  const base = typeof document === 'undefined' ? undefined : document.baseURI;

  return base ? new URL(url, base).href : String(url);
};

/** Where the decoding workers load the 3D Tiles module from (`isard_tiles3d_bg.wasm`: a tile's content decoded for
 * the GPU): the option, or next to the module; absolute, the workers being elsewhere */
export const tiles3dUrl = (options: Pick<GeoMapOptions, 'tiles3dWasmUrl' | 'assetsUrl'>): string => {
  const url = assetUrl('isard_tiles3d_bg.wasm', options.tiles3dWasmUrl, options.assetsUrl);
  const base = typeof document === 'undefined' ? undefined : document.baseURI;

  return base ? new URL(url, base).href : String(url);
};

/** Where the basemap workers load the tessellation module from (`isard_tess_bg.wasm`: the vector tiles of `vectors()`
 * made ready for the GPU off the main thread): the option, or next to the module; absolute, the workers being
 * elsewhere */
export const tessUrl = (options: Pick<GeoMapOptions, 'tessWasmUrl' | 'assetsUrl'>): string => {
  const url = assetUrl('isard_tess_bg.wasm', options.tessWasmUrl, options.assetsUrl);
  const base = typeof document === 'undefined' ? undefined : document.baseURI;

  return base ? new URL(url, base).href : String(url);
};

/** Where the workers load the grid module from (`isard_grid_bg.wasm`: GRIB2 and NetCDF files read into grids): the
 * option, or next to the module (absolute: the workers resolve it against their own URL otherwise) */
export const gridUrl = (options: Pick<GeoMapOptions, 'gridWasmUrl' | 'assetsUrl'>): string => {
  const url = assetUrl('isard_grid_bg.wasm', options.gridWasmUrl, options.assetsUrl);
  const base = typeof document === 'undefined' ? undefined : document.baseURI;

  return base ? new URL(url, base).href : String(url);
};

/** The decoding workers of 3D Tiles and point clouds, unless turned off (`workers: false` or 0, or no workers in this
 * environment); without a count, as many as the map's starting quality allows */
export const startTileLoader = (
  options: Pick<
    GeoMapOptions,
    'workers' | 'workerUrl' | 'decoders' | 'pointsWasmUrl' | 'tiles3dWasmUrl' | 'assetsUrl' | 'quality'
  >,
  engine: Engine,
): TileLoader | undefined => {
  const { workers: count, workerUrl, decoders } = options;
  const workers = count ?? defaultWorkerCount(QUALITY[startLevel(options.quality)].workers);

  if (workers === false || workers <= 0 || typeof Worker === 'undefined') return undefined;

  return new TileLoader(
    tiles3dUrl(options),
    assetUrl('decoder.worker.js', workerUrl, options.assetsUrl),
    workers,
    { ...DEFAULT_DECODERS, ...decoders },
    engine.textureFormats(),
    pointsUrl(options),
  );
};

/** The engine of a map that has none, destroyed or while its context is lost: every method a no-op returning
 * undefined, but the camera (the last one set: the next engine takes it) and the bounds, which late callers read */
export const destroyedEngine = (camera: Camera): Engine => {
  const state = { camera };

  return new Proxy(
    {},
    {
      get: (_, name) => {
        if (name === 'camera') return () => state.camera;
        if (name === 'setCamera') {
          return (lon: number, lat: number, zoom: number, pitch: number, bearing: number) => {
            state.camera = { ...state.camera, center: [lon, lat], zoom, pitch, bearing };
          };
        }
        if (name === 'bounds') return () => Float64Array.of(-180, -85, 180, 85);

        return () => undefined;
      },
    },
  ) as Engine;
};

/**
 * The two builds of the engine (WebGPU, its WebGL2 fallback), downloaded, compiled and instantiated once per page; the
 * decoding workers of 3D Tiles; the engine of a destroyed map.
 */

import { TileLoader } from './decoding/loader.ts';
import { qualitySettings, startLevel } from './map/quality.ts';
import { defaultWorkerCount } from './map/workerpool.ts';
import type { GeoMapOptions } from './types.ts';
import { request } from './util/fetch.ts';
import type { Camera, Engine, Engine as WebGl2Engine } from './wasm/isard_webgpu.js';

/** The class of the engine: made asynchronously, its device asked for (it has no constructor); its statics */
export type EngineClass = Pick<typeof WebGl2Engine, 'customMatrix' | 'geoidHeight'> & {
  create: (canvas: HTMLCanvasElement, redraw: () => void, antialias?: boolean) => Promise<Engine>;
};

/** An engine loaded: its compiled module and its class */
export interface Bindings {
  module: WebAssembly.Module;
  Engine: EngineClass;
}

/** The engine on wgpu through WebGPU, or through wgpu's WebGL2 fallback */
export type EngineKind = 'webgpu' | 'webgl2';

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

/** The two builds of the engine, each compiled once per page: through WebGPU, or through its WebGL2 fallback (a module
 * of its own, loaded where a browser has no WebGPU) */
const engines: Partial<Record<EngineKind, Promise<Bindings>>> = {};
/** Their modules compiled */
const modules: Partial<Record<EngineKind, Promise<WebAssembly.Module>>> = {};

/** @internal Forgets the engines loaded (tests) */
export const forgetEngines = (): void => {
  (['webgpu', 'webgl2'] as const).forEach((kind) => {
    delete engines[kind];
    delete modules[kind];
  });
};

/** The files a map loads at run time, next to the module unless given elsewhere */
export type AssetFile =
  | 'isard_webgpu_bg.wasm'
  | 'isard_webgl2_bg.wasm'
  | 'isard_points_bg.wasm'
  | 'isard_potree_bg.wasm'
  | 'isard_tiles3d_bg.wasm'
  | 'isard_sog_bg.wasm'
  | 'isard_draco_bg.wasm'
  | 'isard_basis_bg.wasm'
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
    case 'isard_webgpu_bg.wasm':
      return new URL('./isard_webgpu_bg.wasm', import.meta.url);
    case 'isard_webgl2_bg.wasm':
      return new URL('./isard_webgl2_bg.wasm', import.meta.url);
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
    case 'isard_basis_bg.wasm':
      return new URL('./isard_basis_bg.wasm', import.meta.url);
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
  options: Pick<GeoMapOptions, 'webgpuWasmUrl' | 'webgl2WasmUrl' | 'assetsUrl'>,
): string | URL =>
  kind === 'webgpu'
    ? assetUrl('isard_webgpu_bg.wasm', options.webgpuWasmUrl, options.assetsUrl)
    : assetUrl('isard_webgl2_bg.wasm', options.webgl2WasmUrl, options.assetsUrl);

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
const bindingsOf = (kind: EngineKind) =>
  kind === 'webgpu' ? import('./wasm/isard_webgpu.js') : import('./wasm/isard_webgl2.js');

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

const compile = async (url: string | URL): Promise<WebAssembly.Module> => {
  const response = await request(url);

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

/** Where the decoding workers load the Potree module from (`isard_potree_bg.wasm`: the point cloud module with Brotli,
 * for Potree 2.0's BROTLI nodes): beside the point cloud module's, or in `assetsUrl` */
export const potreeUrl = (options: Pick<GeoMapOptions, 'pointsWasmUrl' | 'assetsUrl'>): string => {
  const beside = options.pointsWasmUrl ? pointsUrl(options) : undefined;
  const url =
    beside && URL.canParse('isard_potree_bg.wasm', beside)
      ? new URL('isard_potree_bg.wasm', beside)
      : assetUrl('isard_potree_bg.wasm', undefined, options.assetsUrl);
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

/** Where the decoding workers load a variant of the 3D Tiles module from: the SOG module (`isard_sog_bg.wasm`: SOG
 * splats' WebP images decoded, for `addSplats`), the Draco module (`isard_draco_bg.wasm`: Draco geometry decoded), the
 * KTX2 module (`isard_basis_bg.wasm`: KTX2 images transcoded); beside the 3D Tiles module's, or in `assetsUrl`
 * (absolute, the workers being elsewhere) */
export const tiles3dModuleUrl = (
  file: 'isard_sog_bg.wasm' | 'isard_draco_bg.wasm' | 'isard_basis_bg.wasm',
  options: Pick<GeoMapOptions, 'tiles3dWasmUrl' | 'assetsUrl'>,
): string => {
  const beside = options.tiles3dWasmUrl ? tiles3dUrl(options) : undefined;
  const url =
    beside && URL.canParse(file, beside) ? new URL(file, beside) : assetUrl(file, undefined, options.assetsUrl);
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
  options: Pick<GeoMapOptions, 'workers' | 'workerUrl' | 'pointsWasmUrl' | 'tiles3dWasmUrl' | 'assetsUrl' | 'quality'>,
  engine: Engine,
): TileLoader | undefined => {
  const { workers: count, workerUrl } = options;
  const workers = count ?? defaultWorkerCount(qualitySettings(startLevel(options.quality)).workers);

  if (workers === false || workers <= 0 || typeof Worker === 'undefined') return undefined;

  return new TileLoader(
    tiles3dUrl(options),
    assetUrl('decoder.worker.js', workerUrl, options.assetsUrl),
    workers,
    {
      draco: tiles3dModuleUrl('isard_draco_bg.wasm', options),
      basis: tiles3dModuleUrl('isard_basis_bg.wasm', options),
    },
    engine.textureFormats(),
    pointsUrl(options),
    tiles3dModuleUrl('isard_sog_bg.wasm', options),
    potreeUrl(options),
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

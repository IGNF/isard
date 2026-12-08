/**
 * The geodesy module (`bindings/geodesy` on `crates/domain/geodesy`): the projections of the built-in CRSs, the same
 * code the engine places its flat views with and the command line prepares data with. Its bytes are embedded in the
 * package (`wasm/isard_geodesy_wasm.js`, some 45 KB gzipped) and compiled the first time a CRS needs them
 * (`geodesy()`), so that `getCrs`, `reproject` and the rest (`geodesy/geodesy.api.ts`, generated) stay synchronous,
 * without a URL to resolve, and a map without a CRS never pays for them. A worker gets the page's compiled module in a
 * message (`loadGeodesy`) instead, once the page has compiled it (`onGeodesy`): the workers' bundles leave the bytes
 * out.
 *
 * MGRS, the `.prj` reading and the proj4 definitions' (`registerCrs`) are a second module (`bindings/geodesy-texts`,
 * `wasm/isard_geodesy_texts_wasm.js`), embedded the same way and compiled at their first call (`geodesyTexts()`), so
 * that a CRS's first conversion compiles the projections alone. The page alone uses it: it hands the workers a proj4
 * definition's parameters, never its text.
 */

import { bytesOfBase64 as decode } from '../util/base64.ts';
import {
  crsDefinitionCount,
  crsDefinitionNames,
  crsDefinitionParameters,
  initSync,
  out,
} from '../wasm/isard_geodesy.js';
import { fromMgrs, initSync as initTexts, readWkt, toMgrs } from '../wasm/isard_geodesy_texts.js';
import embeddedTexts from '../wasm/isard_geodesy_texts_wasm.js';
import embedded from '../wasm/isard_geodesy_wasm.js';

/** The module compiled, and its memory */
const state: { module?: WebAssembly.Module; memory?: WebAssembly.Memory; view?: Float64Array } = {};
/** What waits for the module compiled (the workers it is sent to) */
const waiting: ((module: WebAssembly.Module) => void)[] = [];

/** Instantiates a compiled module (once), then hands it to what waited for it */
export const loadGeodesy = (module: WebAssembly.Module): void => {
  if (state.module) return;
  state.module = module;
  state.memory = initSync({ module }).memory;
  waiting.splice(0).forEach((f) => {
    f(module);
  });
};

/** The module ready: compiled from the package's bytes the first time (a few milliseconds), on the page; in a worker,
 * the page's (`loadGeodesy`) */
export const geodesy = (): void => {
  if (state.module) return;
  if (embedded === undefined)
    throw new Error('isard: the geodesy module is not loaded (a worker gets it from the page)');
  loadGeodesy(new WebAssembly.Module(decode(embedded)));
  prepareTexts();
};

/** Whether the texts module is instantiated, or being compiled off the page's work */
const texts: { ready: boolean; compiling?: Promise<void> } = { ready: false };

/** Instantiates the texts module once compiled, unless a call already compiled it */
const startTexts = (module: WebAssembly.Module): void => {
  if (texts.ready) return;
  initTexts({ module });
  texts.ready = true;
};

/** A page that uses a CRS may well read MGRS or a `.prj` next: the texts module compiled when the page is idle
 * (`requestIdleCallback`, else a task: Safari has none), off the work of a frame, so that their first call finds it
 * ready. A page without a CRS never compiles it */
const prepareTexts = (): void => {
  const bytes = embeddedTexts;

  if (bytes === undefined || texts.ready || texts.compiling) return;

  const idle = (globalThis as { requestIdleCallback?: (f: () => void) => void }).requestIdleCallback;
  const later = idle ?? ((f: () => void) => setTimeout(f, 0));
  // Each function of a module is compiled by the engine at its first call (V8's lazy compilation): one call of each,
  // there too, so that the page's first reading pays none of it
  const warm = () => {
    toMgrs(2.29, 48.86, 5);
    fromMgrs('31U DQ 48 11');
    readWkt('PROJCS["",GEOGCS["",DATUM["",SPHEROID["",6378137,298.257222101]]],PROJECTION["Transverse_Mercator"]]');
  };
  const compile = () => {
    texts.compiling = WebAssembly.compile(decode(bytes)).then((module) => {
      startTexts(module);
      later(warm);
    });
  };

  later(compile);
};

/** The texts module ready (MGRS, the `.prj` reading): compiled from the package's bytes at the first call when the
 * page has not already compiled it at idle, on the page */
export const geodesyTexts = (): void => {
  if (texts.ready) return;
  if (embeddedTexts === undefined) throw new Error("isard: MGRS and the .prj reading are the page's, not a worker's");
  startTexts(new WebAssembly.Module(decode(embeddedTexts)));
};

/** The geodesy module being compiled ahead of its first call (`prepareGeodesy`) */
const ahead: { geodesy?: Promise<void> } = {};

/**
 * Both modules compiled off the page's work, ahead of a reading that will need them: a file with its `.prj` (a
 * Shapefile, a GeoPackage) starts this as its download starts, so that its parse finds them ready. A call that comes
 * first compiles synchronously, as without it; a compilation that fails here is left to that call to report
 */
export const prepareGeodesy = (): Promise<void> => {
  const bytes = embedded;
  const textBytes = embeddedTexts;

  if (bytes !== undefined && !state.module) {
    ahead.geodesy ??= WebAssembly.compile(decode(bytes)).then(loadGeodesy, () => undefined);
  }
  if (textBytes !== undefined && !texts.ready) {
    texts.compiling ??= WebAssembly.compile(decode(textBytes)).then(startTexts, () => undefined);
  }

  return Promise.all([ahead.geodesy, texts.compiling]).then(() => undefined);
};

/** Calls `f` with the compiled module, now if it is, else once a CRS has compiled it: what a worker is sent */
export const onGeodesy = (f: (module: WebAssembly.Module) => void): void => {
  if (state.module) f(state.module);
  else waiting.push(f);
};

/** The CRSs the page registered by a proj4 definition past the first `sent`, their names and parameters: what the
 * workers have not been sent yet (`registerCrs`, `registerCrsDefinitions`); none while the module is not compiled */
export const crsDefinitionsAfter = (sent: number): { names: string[]; parameters: Float64Array } | undefined =>
  state.module && crsDefinitionCount() > sent
    ? { names: crsDefinitionNames(sent), parameters: crsDefinitionParameters(sent) }
    : undefined;

/** The two numbers a point's conversion left (`Crs.forward`, `inverse`), as a view of the module's memory */
export const lastPoint = (): Float64Array => {
  const memory = state.memory;

  if (!memory) throw new Error('isard: the geodesy module is not loaded (a worker gets it from the page first)');

  // A view over the old buffer once the memory grew: detached, of length 0
  if (state.view?.length !== 2) state.view = new Float64Array(memory.buffer, out(), 2);

  return state.view;
};

/** The numbers the geodesy module converts in one call (32 768 points, 512 KB): an array is copied into its memory
 * and back, a part at a time, so that its memory, which never shrinks, stays this small whatever the data */
const CHUNK = 65_536;

/** An array of points a part at a time, each `CHUNK` numbers at most and whole points of `stride` numbers */
export const inChunks = (points: Float64Array, stride: number, convert: (chunk: Float64Array) => void): void => {
  const size = CHUNK - (CHUNK % stride);

  for (let at = 0; at < points.length; at += size) convert(points.subarray(at, Math.min(points.length, at + size)));
};

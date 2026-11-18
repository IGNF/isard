/**
 * The geodesy module (`crates/geodesy`, feature `module`): the projections of the built-in CRSs, the same code the
 * engine places its flat views with and the command line prepares data with. Its bytes are embedded in the package
 * (`wasm/isard_geodesy_wasm.js`, some 20 KB gzipped) and compiled when the package is imported, so that `getCrs`,
 * `reproject` and the rest stay synchronous, without a URL to resolve. A worker gets the page's compiled module in a
 * message (`loadGeodesy`) instead: the workers' bundles leave the bytes out.
 */

import { Converter, initSync, out } from './wasm/isard_geodesy.js';
import embedded from './wasm/isard_geodesy_wasm.js';

export { Converter };

/** The module compiled, and its memory */
const state: { module?: WebAssembly.Module; memory?: WebAssembly.Memory; view?: Float64Array } = {};

/** Bytes from base64 */
const decode = (base64: string): Uint8Array<ArrayBuffer> => {
  const text = atob(base64);

  return Uint8Array.from(text, (c) => c.charCodeAt(0));
};

/** Instantiates a compiled module (once) */
export const loadGeodesy = (module: WebAssembly.Module): void => {
  if (state.module) return;
  state.module = module;
  state.memory = initSync({ module }).memory;
};

/** The compiled module, for a worker (`loadGeodesy` there) */
export const geodesyModule = (): WebAssembly.Module => {
  if (!state.module) throw new Error('isard: the geodesy module is not loaded');

  return state.module;
};

/** The two numbers a point's conversion left (`Converter.forward`, `inverse`), as a view of the module's memory */
export const lastPoint = (): Float64Array => {
  const memory = state.memory;

  if (!memory) throw new Error('isard: the geodesy module is not loaded (a worker gets it from the page first)');

  // A view over the old buffer once the memory grew: detached, of length 0
  if (state.view?.length !== 2) state.view = new Float64Array(memory.buffer, out(), 2);

  return state.view;
};

// Loaded with the package, from its own bytes (none in a worker's bundle)
if (embedded !== undefined) loadGeodesy(new WebAssembly.Module(decode(embedded)));

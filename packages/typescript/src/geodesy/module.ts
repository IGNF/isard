/**
 * The geodesy module (`bindings/geodesy` on `crates/domain/geodesy`): the projections of the built-in CRSs, the same code the
 * engine places its flat views with and the command line prepares data with. Its bytes are embedded in the package
 * (`wasm/isard_geodesy_wasm.js`, some 20 KB gzipped) and compiled the first time a CRS needs them (`geodesy()`), so
 * that `getCrs`, `reproject` and the rest stay synchronous, without a URL to resolve, and a map without a CRS never
 * pays for them. A worker gets the page's compiled module in a message (`loadGeodesy`) instead, once the page has
 * compiled it (`onGeodesy`): the workers' bundles leave the bytes out.
 *
 * MGRS and the `.prj` reading are a second module (`bindings/geodesy-texts`, `wasm/isard_geodesy_texts_wasm.js`),
 * embedded the same way and compiled at their first call (`geodesyTexts()`), so that a CRS's first conversion compiles
 * the projections alone. The page alone uses it.
 */

import { Converter, initSync, out } from '../wasm/isard_geodesy.js';
import { initSync as initTexts } from '../wasm/isard_geodesy_texts.js';
import embeddedTexts from '../wasm/isard_geodesy_texts_wasm.js';
import embedded from '../wasm/isard_geodesy_wasm.js';

export { Converter };

/** The module compiled, and its memory */
const state: { module?: WebAssembly.Module; memory?: WebAssembly.Memory; view?: Float64Array } = {};
/** What waits for the module compiled (the workers it is sent to) */
const waiting: ((module: WebAssembly.Module) => void)[] = [];

/** `Uint8Array.fromBase64` (Chromium 140, Firefox 133, Safari 18.2), where there is one */
const native = (Uint8Array as { fromBase64?: (base64: string) => Uint8Array<ArrayBuffer> }).fromBase64;

/** Bytes from base64: natively, else from `atob`'s string */
const decode = (base64: string): Uint8Array<ArrayBuffer> => {
  if (native) return native(base64);

  const text = atob(base64);
  const bytes = new Uint8Array(text.length);

  for (let i = 0; i < text.length; i++) bytes[i] = text.charCodeAt(i);

  return bytes;
};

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
};

/** Whether the texts module is compiled */
const texts = { ready: false };

/** The texts module ready (MGRS, the `.prj` reading): compiled from the package's bytes at the first call, on the page */
export const geodesyTexts = (): void => {
  if (texts.ready) return;
  if (embeddedTexts === undefined) throw new Error("isard: MGRS and the .prj reading are the page's, not a worker's");
  initTexts({ module: new WebAssembly.Module(decode(embeddedTexts)) });
  texts.ready = true;
};

/** Calls `f` with the compiled module, now if it is, else once a CRS has compiled it: what a worker is sent */
export const onGeodesy = (f: (module: WebAssembly.Module) => void): void => {
  if (state.module) f(state.module);
  else waiting.push(f);
};

/** The two numbers a point's conversion left (`Converter.forward`, `inverse`), as a view of the module's memory */
export const lastPoint = (): Float64Array => {
  const memory = state.memory;

  if (!memory) throw new Error('isard: the geodesy module is not loaded (a worker gets it from the page first)');

  // A view over the old buffer once the memory grew: detached, of length 0
  if (state.view?.length !== 2) state.view = new Float64Array(memory.buffer, out(), 2);

  return state.view;
};

/**
 * The imagery module (`bindings/imagery` on `crates/domain/layers`' imagery): a drone video's KLV metadata read and its
 * cameras, the panoramas' walk (`imagery/module.api.ts`). Its bytes are embedded in the package
 * (`wasm/isard_imagery_wasm.js`) and compiled at the first call that needs it (`imageryModule()`), so that these stay
 * synchronous and the map module, compiled with the first map, carries neither the KLV reader nor its JSON.
 */

import { bytesOfBase64 } from '../util/base64.ts';
import { initSync } from '../wasm/isard_imagery.js';
import embedded from '../wasm/isard_imagery_wasm.js';

/** Whether the module is instantiated */
const state = { ready: false };

/** The module ready: compiled from the package's bytes the first time, on the page */
export const imageryModule = (): void => {
  if (state.ready) return;
  if (embedded === undefined) throw new Error("isard: the imagery module is the page's, not a worker's");
  initSync({ module: new WebAssembly.Module(bytesOfBase64(embedded)) });
  state.ready = true;
};

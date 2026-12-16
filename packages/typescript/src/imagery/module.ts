/**
 * The imagery modules, their bytes embedded in the package and each compiled at the first call that needs it, so that
 * these stay synchronous and the map module, compiled with the first map, carries none of them:
 * - the imagery module (`bindings/imagery` on `crates/domain/layers`' imagery, `imagery/module.api.ts`): a drone video's
 *   KLV metadata read and its cameras, the panoramas' walk, a photo's model (`imageryModule()`);
 * - the Panoramax module (`bindings/panoramax`, `imagery/panoramax.api.ts`): Panoramax's STAC API read through the
 *   page's `fetch` with its request rules (`panoramaxModule()`), apart so that a panorama set, a drone video or a photo
 *   compiles neither the web fetch nor its readers.
 */

import { bytesOfBase64 } from '../util/base64.ts';
import { onRequestRules, requestRules, sendRules } from '../util/requests.ts';
import { initSync as initImagery } from '../wasm/isard_imagery.js';
import imageryBytes from '../wasm/isard_imagery_wasm.js';
import { initSync as initPanoramax, setRequestHeaders, setUrlCheck } from '../wasm/isard_panoramax.js';
import panoramaxBytes from '../wasm/isard_panoramax_wasm.js';

/** Whether each module is instantiated */
const state = { imagery: false, panoramax: false };

/** The imagery module ready: compiled from the package's bytes the first time, on the page */
export const imageryModule = (): void => {
  if (state.imagery) return;
  if (imageryBytes === undefined) throw new Error("isard: the imagery module is the page's, not a worker's");
  initImagery({ module: new WebAssembly.Module(bytesOfBase64(imageryBytes)) });
  state.imagery = true;
};

/** The Panoramax module ready: compiled from the package's bytes the first time, on the page */
export const panoramaxModule = (): void => {
  if (state.panoramax) return;
  if (panoramaxBytes === undefined) throw new Error("isard: the Panoramax module is the page's, not a worker's");
  initPanoramax({ module: new WebAssembly.Module(bytesOfBase64(panoramaxBytes)) });
  state.panoramax = true;
  // Its requests under the page's rules, now and as they change
  sendRules({ setRequestHeaders, setUrlCheck }, requestRules());
  onRequestRules((rules) => sendRules({ setRequestHeaders, setUrlCheck }, rules));
};

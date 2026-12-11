/**
 * The map module (`bindings/map` on `crates/domain/map`): the map's time, its clock (`map/clock.ts`), its series of
 * steps, the sun's position and the Géoplateforme's raster templates (`map/module.api.ts`). Its bytes are embedded in
 * the package (`wasm/isard_map_wasm.js`) and compiled the first time a map is made or the sun's position asked
 * (`mapModule()`), so that the clock, `sunPosition` and `geoplateformeWmts` stay synchronous, without a URL to resolve. The page's alone: the workers never read the map's time.
 */

import { bytesOfBase64 } from '../util/base64.ts';
import { initSync } from '../wasm/isard_map.js';
import embedded from '../wasm/isard_map_wasm.js';

/** Whether the module is instantiated */
const state = { ready: false };

/** The module ready: compiled from the package's bytes the first time, on the page */
export const mapModule = (): void => {
  if (state.ready) return;
  if (embedded === undefined) throw new Error("isard: the map module is the page's, not a worker's");
  initSync({ module: new WebAssembly.Module(bytesOfBase64(embedded)) });
  state.ready = true;
};

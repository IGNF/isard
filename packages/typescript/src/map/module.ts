/**
 * The map module (`bindings/map` on `crates/domain/map`): the map's time, its clock (`map/clock.ts`), its series of
 * steps, the sun's position and the Géoplateforme's raster templates (`generated/map/module.ts`). Its bytes are
 * embedded in the package (`generated/wasm/isard_map_wasm.js`) and compiled the first time a map is made or the sun's
 * position asked (`mapModule()`), so that the clock, `sunPosition` and `geoplateformeWmts` stay synchronous, without a
 * URL to resolve. The page's alone: the workers never read the map's time.
 */

import { initSync } from '../generated/wasm/isard_map.js';
import embedded from '../generated/wasm/isard_map_wasm.js';
import { embeddedModule } from '../util/embedded-module.ts';

/** The map module ready */
export const mapModule = /* @__PURE__ */ embeddedModule('map', embedded, initSync);

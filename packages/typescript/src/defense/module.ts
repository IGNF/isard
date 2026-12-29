/**
 * The defense module (`bindings/defense` on `crates/domain/layers`' defense, `defense/module.api.ts`): a military
 * plan's tactical graphics. Its bytes embedded in the package and compiled at the first call that needs it, so that
 * these stay synchronous and a page without a plan compiles none of it.
 */

import { embeddedModule } from '../util/embedded-module.ts';
import { initSync } from '../wasm/isard_defense.js';
import embedded from '../wasm/isard_defense_wasm.js';

/** The defense module ready */
export const defenseModule = /* @__PURE__ */ embeddedModule('defense', embedded, initSync);

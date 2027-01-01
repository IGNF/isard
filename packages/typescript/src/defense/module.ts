/**
 * The defense module (`bindings/defense` on `crates/domain/layers`' defense, `generated/defense/module.ts`): a military
 * plan's tactical graphics. Its bytes embedded in the package and compiled at the first call that needs it, so that
 * these stay synchronous and a page without a plan compiles none of it.
 */

import { initSync } from '../generated/wasm/isard_defense.js';
import embedded from '../generated/wasm/isard_defense_wasm.js';
import { embeddedModule } from '../util/embedded-module.ts';

/** The defense module ready */
export const defenseModule = /* @__PURE__ */ embeddedModule('defense', embedded, initSync);

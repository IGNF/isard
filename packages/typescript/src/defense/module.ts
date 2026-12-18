/**
 * The defense module (`bindings/defense` on `crates/domain/layers`' defense, `defense/module.api.ts`): a military
 * plan's tactical graphics. Its bytes embedded in the package and compiled at the first call that needs it, so that
 * these stay synchronous and a page without a plan compiles none of it.
 */

import { bytesOfBase64 } from '../util/base64.ts';
import { initSync } from '../wasm/isard_defense.js';
import defenseBytes from '../wasm/isard_defense_wasm.js';

let ready = false;

/** The defense module ready: compiled from the package's bytes the first time, on the page */
export const defenseModule = (): void => {
  if (ready) return;
  if (defenseBytes === undefined) throw new Error("isard: the defense module is the page's, not a worker's");
  initSync({ module: new WebAssembly.Module(bytesOfBase64(defenseBytes)) });
  ready = true;
};

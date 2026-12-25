/** The vector tiles module of a task worker (`isard_vector_tiles_bg.wasm`, `bindings/vector-tiles`): its loading, once,
 * with the page's request rules and the worker's share of source tiles, and its instance made again after a trap. It
 * downloads the vector tiles, keeps them for the tasks of the same tile, and runs the vector layers' tasks
 * (`cartography/worker/vectors.ts`) and the placed things' (`city/worker/placed.ts`) */

import { requestRules, sendRules } from '../util/requests.ts';
import initVectorTiles, {
  __wbg_reset_state,
  setKeptBytes,
  setRequestHeaders,
  setUrlCheck,
} from '../wasm/isard_vector_tiles.js';
import { keptBytes, moduleReady } from './task-modules.ts';
import type { Priority } from './tasks.ts';

/** Reads a tile the module does not download itself: of a file, or of a source in another grid (undefined: none there) */
export type ReadTile = (url: string, priority: Priority, signal: AbortSignal) => Promise<Uint8Array | undefined>;

/** Whether a trap was reported already, and the module's instance (counted up at each trap: what an object of the
 * module was made by, gone after the trap) */
export const vectorTilesModule: { trapped: boolean; instance: number } = { trapped: false, instance: 0 };

/** A promise rejected at the module's next trap, for the calls that race it, and its rejection. Not reported itself:
 * each call that races it fails with it, and its task reports that */
const watchTrap = () => {
  let reject: (error: Error) => void = () => undefined;
  const promise = new Promise<never>((_, rejected) => {
    reject = rejected;
  });

  promise.catch(() => undefined);

  return { promise, reject };
};

/** Rejected at the module's next trap: its former instance never ends the calls it was running */
let nextTrap = watchTrap();

/** Where the module takes the page's request rules, for its downloads */
const rulesTaker = { setRequestHeaders, setUrlCheck };

/** The module loaded, told its share of source tiles; a failure is reported once here and fails each task */
let ready: Promise<void> | undefined;
let failureSaid = false;

/** The module loaded, once (a failure is tried again by the next task) */
export const loadVectorTilesModule = (): Promise<void> => {
  ready ??= moduleReady('vectorTiles', initVectorTiles, rulesTaker).then(
    () => setKeptBytes(keptBytes()),
    (error: unknown) => {
      ready = undefined;
      if (!failureSaid)
        console.warn('isard: the vector tiles module failed to load, no vector tile can be read', error);
      failureSaid = true;

      throw error;
    },
  );

  return ready;
};

/**
 * After an error of the module: a trap (`WebAssembly.RuntimeError`, a bug of the module, not of the tile) leaves its
 * memory in no known state, so its instance is made again with a fresh memory (the first trap reported, once; the
 * tiles it kept gone with it), and the calls it was running fail; true if it was one. Any other error (a malformed
 * tile) is the caller's.
 *
 * `__wbg_reset_state` comes from wasm-bindgen's `--experimental-reset-state-function` (`scripts/build/build.ts`), its
 * own way to start a module again after a trap, the one Cloudflare's Rust Workers use in production:
 * https://blog.cloudflare.com/making-rust-workers-reliable and
 * https://developers.cloudflare.com/changelog/post/2025-09-19-workers-rs-panic-recovery/. Added by
 * https://github.com/wasm-bindgen/wasm-bindgen/pull/4644, allowed for `--target web` by
 * https://github.com/wasm-bindgen/wasm-bindgen/pull/4909. "Experimental" means it may change between versions, hence
 * wasm-bindgen pinned (Cargo.toml): read its documentation again when raising it
 */
export const recoverFromTrap = (error: unknown): boolean => {
  if (!(error instanceof WebAssembly.RuntimeError)) return false;
  if (!vectorTilesModule.trapped) {
    console.warn('isard: the vector tiles module trapped, its instance made again (further traps not reported)', error);
  }
  vectorTilesModule.trapped = true;
  vectorTilesModule.instance += 1;
  __wbg_reset_state();
  sendRules(rulesTaker, requestRules());
  setKeptBytes(keptBytes());
  nextTrap.reject(new Error('isard: the vector tiles module trapped meanwhile'));
  nextTrap = watchTrap();

  return true;
};

/** wasm-bindgen's refusal to call back the instance a trap replaced */
const FORMER_INSTANCE = 'Cannot invoke closure from previous WASM instance';

// The promises the module awaited when it trapped (its downloads' answers, its pauses) settle later and call back its
// former instance, which wasm-bindgen refuses: dropped here, their calls already failed (`withModule`). A trap inside
// such a callback (in a download's continuation, after the call returned) is recovered from here
if (typeof addEventListener === 'function') {
  addEventListener('unhandledrejection', (event) => {
    const reason: unknown = Reflect.get(event, 'reason');

    if (recoverFromTrap(reason) || (reason instanceof Error && reason.message === FORMER_INSTANCE)) {
      event.preventDefault();
    }
  });
}

/** A call of the module (`call`, doing `what`: "on a vector tile"), loaded first; failed if the module traps in it or
 * meanwhile (its instance made again, its former one never ending what it was running) */
export const withModule = async <T>(what: string, call: () => T | Promise<T>): Promise<T> => {
  await loadVectorTilesModule();
  try {
    return await Promise.race([call(), nextTrap.promise]);
  } catch (error) {
    if (recoverFromTrap(error)) throw new Error(`isard: the vector tiles module trapped ${what}`, { cause: error });

    throw error;
  }
};

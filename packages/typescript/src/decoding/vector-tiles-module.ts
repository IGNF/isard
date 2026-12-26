/** The vector tiles module of a task worker (`isard_vector_tiles_bg.wasm`, `bindings/vector-tiles`): its loading, once,
 * with the page's request rules and the worker's share of source tiles, and its instance made again after a trap. It
 * downloads the vector tiles, keeps them for the tasks of the same tile, and runs the vector layers' tasks
 * (`cartography/worker/vectors.ts`) and the placed things' (`city/worker/placed.ts`), whose compiled styles
 * `compiled-by-layer.ts` keeps */

import { requestRules, sendRules } from '../util/requests.ts';
import initVectorTiles, {
  __wbg_reset_state,
  setKeptBytes,
  setRequestHeaders,
  setUrlCheck,
} from '../wasm/isard_vector_tiles.js';
import { keptBytes, moduleReady } from './task-modules.ts';
import type { Priority, SharedModule } from './tasks.ts';

/** Reads a tile the module does not download itself: of a file, or of a source in another grid (undefined: none there) */
export type ReadTile = (url: string, priority: Priority, signal: AbortSignal) => Promise<Uint8Array | undefined>;

/** Whether a trap was reported already, and the module's instance (counted up at each trap: what an object of the
 * module was made by, gone after the trap) */
export const vectorTilesModule: { trapped: boolean; instance: number } = { trapped: false, instance: 0 };

/** How to fail each call of the module in flight (`withModule`): at a trap its former instance never ends them */
const callsInFlight = new Set<(error: Error) => void>();

/** Where the module takes the page's request rules, for its downloads */
const rulesTaker = { setRequestHeaders, setUrlCheck };

/** The module loaded, told its share of source tiles; a failure is reported once here and fails each task */
let ready: Promise<void> | undefined;
let failureSaid = false;

/** The module the page compiles for its workers, from when it said it is coming; undefined in it: this worker loads
 * its own */
let fromPage: Promise<WebAssembly.Module | undefined> | undefined;
let giveFromPage: (module: WebAssembly.Module | undefined) => void = () => undefined;

/** What the page says of the module it compiles (the `vectorTilesModule` message): started as soon as it is there, ahead
 * of the first task */
export const takeVectorTilesModule = (module: SharedModule): void => {
  fromPage ??= new Promise((resolve) => {
    giveFromPage = resolve;
  });
  if (module !== 'coming') giveFromPage(module === 'failed' ? undefined : module);
  // A failure is said by the module's loading itself, once, and fails the tasks that need it
  loadVectorTilesModule().catch(() => undefined);
};

/** The module loaded, once (a failure is tried again by the next task) */
export const loadVectorTilesModule = (): Promise<void> => {
  ready ??= moduleReady('vectorTiles', initVectorTiles, rulesTaker, fromPage).then(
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

  const failed = [...callsInFlight];

  callsInFlight.clear();
  failed.forEach((fail) => {
    fail(new Error('isard: the vector tiles module trapped meanwhile'));
  });

  return true;
};

/** wasm-bindgen's refusal to call back the instance a trap replaced */
const FORMER_INSTANCE = 'Cannot invoke closure from previous WASM instance';

// The promises the module awaited when it trapped (its downloads' answers, its pauses) settle later and call back its
// former instance, which wasm-bindgen refuses: dropped here, their calls already failed (`withModule`). A trap after
// the call returned (in a download's continuation: cutting the tile) is not recovered from here: an exception nobody
// catches (wasm-bindgen resumes a Rust future in a microtask of its own), the page stops this worker (`TaskPool`)
if (typeof addEventListener === 'function') {
  addEventListener('unhandledrejection', (event) => {
    const reason: unknown = Reflect.get(event, 'reason');

    if (reason instanceof Error && reason.message === FORMER_INSTANCE) event.preventDefault();
  });
}

/** A call of the module (`call`, doing `what`: "on a vector tile"), loaded first; failed if the module traps in it or
 * meanwhile (its instance made again, its former one never ending what it was running) */
export const withModule = async <T>(what: string, call: () => T | Promise<T>): Promise<T> => {
  await loadVectorTilesModule();

  let fail: (error: Error) => void = () => undefined;

  try {
    return await new Promise<T>((resolve, reject) => {
      fail = reject;
      callsInFlight.add(fail);
      // A call that throws at once rejects the promise too (a promise's executor)
      Promise.resolve(call()).then(resolve, reject);
    });
  } catch (error) {
    if (recoverFromTrap(error)) throw new Error(`isard: the vector tiles module trapped ${what}`, { cause: error });

    throw error;
  } finally {
    callsInFlight.delete(fail);
  }
};

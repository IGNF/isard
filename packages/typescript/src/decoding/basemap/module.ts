/** The vector tiles module of the basemap workers (`isard_vector_tiles_bg.wasm`, `bindings/vector-tiles`): where it is,
 * as the page says (`vectorTilesModule`), its loading, once, with the page's request rules, and its instance made again
 * after a trap. It downloads the vector tiles (`tiles.ts`), reads them (`data/mvt.ts`) and prepares those of `vectors()`
 * for the engine: styled, cut and made ready for the GPU (`geometry.ts`) */

import { request } from '../../util/fetch.ts';
import { requestRules, sendRules } from '../../util/requests.ts';
import initVectorTiles, { __wbg_reset_state, setRequestHeaders, setUrlCheck } from '../../wasm/isard_vector_tiles.js';

/** Where the module is, once loaded whether it works, whether a trap was reported already, and its instance (counted
 * up at each trap: what an object of the module was made by, gone after the trap) */
export const vectorTilesModule: { url?: string; ready?: Promise<boolean>; trapped?: boolean; instance: number } = {
  instance: 0,
};

/** A promise rejected at the module's next trap, for the downloads that race it, and its rejection. Not reported
 * itself: each download that races it fails with it, and its job reports that */
const watchTrap = () => {
  let reject: (error: Error) => void = () => undefined;
  const promise = new Promise<never>((_, rejected) => {
    reject = rejected;
  });

  promise.catch(() => undefined);

  return { promise, reject };
};

/** Rejected at the module's next trap: its former instance never ends the downloads it was running */
let nextTrap = watchTrap();
/** The aborts of the downloads in progress: all aborted at a trap */
const downloads = new Set<AbortController>();

/** Where the module takes the page's request rules, for its downloads */
const rulesTaker = { setRequestHeaders, setUrlCheck };

/** The page's request rules given to the module when they change, once it is loaded (it takes them as it loads, and
 * again after a trap: its instance made again without them) */
export const sendRulesToModule = (): void => {
  void vectorTilesModule.ready?.then((loaded) => {
    if (loaded) sendRules(rulesTaker, requestRules());
  });
};

/** The module loaded, once; false without one or if it failed (reported here, once) */
export const loadVectorTilesModule = (): Promise<boolean> => {
  if (!vectorTilesModule.url) return Promise.resolve(false);

  const ready =
    vectorTilesModule.ready ??
    initVectorTiles({ module_or_path: request(vectorTilesModule.url) }).then(
      () => {
        sendRules(rulesTaker, requestRules());

        return true;
      },
      (error: unknown) => {
        console.warn('isard: the vector tiles module failed to load, no vector tile can be read', error);

        return false;
      },
    );

  vectorTilesModule.ready = ready;

  return ready;
};

/**
 * After an error of the module: a trap (`WebAssembly.RuntimeError`, a bug of the module, not of the tile) leaves its
 * memory in no known state, so its instance is made again with a fresh memory (the first trap reported, once), and the
 * downloads it was running are aborted and fail; true if it was one. Any other error (a malformed tile) is the
 * caller's.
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
  downloads.forEach((controller) => {
    controller.abort();
  });
  nextTrap.reject(new Error('isard: the vector tiles module trapped during the download'));
  nextTrap = watchTrap();

  return true;
};

/** wasm-bindgen's refusal to call back the instance a trap replaced */
const FORMER_INSTANCE = 'Cannot invoke closure from previous WASM instance';

// The promises the module awaited when it trapped (its downloads' answers, its pauses) settle later and call back its
// former instance, which wasm-bindgen refuses: dropped here, their downloads already failed (`moduleDownload`). A
// trap inside such a callback (in a download's continuation, after the call returned) is recovered from here
if (typeof addEventListener === 'function') {
  addEventListener('unhandledrejection', (event) => {
    const reason: unknown = Reflect.get(event, 'reason');

    if (recoverFromTrap(reason) || (reason instanceof Error && reason.message === FORMER_INSTANCE)) {
      event.preventDefault();
    }
  });
}

/** A download of the module (`call`, of `url`, aborted by `controller`'s signal): its body, undefined for none there;
 * failed if the module traps meanwhile (its downloads aborted, its former instance never ending them) */
export const moduleDownload = async <T>(
  url: string,
  controller: AbortController,
  call: (signal: AbortSignal) => Promise<T | undefined>,
): Promise<T | undefined> => {
  if (!(await loadVectorTilesModule())) throw new Error(`isard: ${url}: no vector tiles module to download it`);

  downloads.add(controller);
  try {
    return await Promise.race([call(controller.signal), nextTrap.promise]);
  } catch (error) {
    if (recoverFromTrap(error))
      throw new Error(`isard: the vector tiles module trapped downloading ${url}`, { cause: error });

    throw error;
  } finally {
    downloads.delete(controller);
  }
};

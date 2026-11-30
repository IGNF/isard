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

/** A promise rejected at the module's next trap, for the downloads that race it (not itself unhandled), and its
 * rejection */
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
 * memory in no known state, so its instance is made again with a fresh memory (the first trap reported, once); true if
 * it was one. Any other error (a malformed tile) is the caller's.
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
  nextTrap.reject(new Error('isard: the vector tiles module trapped during the download'));
  nextTrap = watchTrap();

  return true;
};

/** A download of the module (`call`, of `url`): its bytes, undefined for none there; failed if the module traps
 * meanwhile (its former instance would never end it) */
export const moduleDownload = async (
  url: string,
  call: () => Promise<Uint8Array<ArrayBuffer> | undefined>,
): Promise<Uint8Array<ArrayBuffer> | undefined> => {
  if (!(await loadVectorTilesModule())) throw new Error(`isard: ${url}: no vector tiles module to download it`);

  return Promise.race([call(), nextTrap.promise]);
};

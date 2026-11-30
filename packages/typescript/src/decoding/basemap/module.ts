/** The vector tiles module of the basemap workers (`isard_vector_tiles_bg.wasm`, `bindings/vector-tiles`): where it is,
 * as the page says (`vectorTilesModule`), its loading, once, and its instance made again after a trap. It reads the
 * vector tiles (`data/mvt.ts`) and prepares those of `vectors()` for the engine: styled, cut and made ready for the GPU
 * (`geometry.ts`) */

import { request } from '../../util/fetch.ts';
import initVectorTiles, { __wbg_reset_state } from '../../wasm/isard_vector_tiles.js';

/** Where the module is, once loaded whether it works, whether a trap was reported already, and its instance (counted
 * up at each trap: what an object of the module was made by, gone after the trap) */
export const vectorTilesModule: { url?: string; ready?: Promise<boolean>; trapped?: boolean; instance: number } = {
  instance: 0,
};

/** The module loaded, once; false without one or if it failed (reported here, once) */
export const loadVectorTilesModule = (): Promise<boolean> => {
  if (!vectorTilesModule.url) return Promise.resolve(false);

  const ready =
    vectorTilesModule.ready ??
    initVectorTiles({ module_or_path: request(vectorTilesModule.url) }).then(
      () => true,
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

  return true;
};

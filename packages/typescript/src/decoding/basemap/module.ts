/** The vector tiles module of the basemap workers (`isard_tess_bg.wasm`): where it is, as the page says (`tess`), and
 * its loading, once. It reads the vector tiles (`data/mvt.ts`) and makes their geometry ready for the GPU
 * (`geometry.ts`) */

import { request } from '../../util/fetch.ts';
import initTess from '../../wasm/isard_tess.js';

/** Where the module is, and once loaded whether it works */
export const vectorTilesModule: { url?: string; ready?: Promise<boolean> } = {};

/** The module loaded, once; false without one or if it failed (reported here, once) */
export const loadVectorTilesModule = (): Promise<boolean> => {
  if (!vectorTilesModule.url) return Promise.resolve(false);

  const ready =
    vectorTilesModule.ready ??
    initTess({ module_or_path: request(vectorTilesModule.url) }).then(
      () => true,
      (error: unknown) => {
        console.warn('isard: the vector tiles module failed to load, no vector tile can be read', error);

        return false;
      },
    );

  vectorTilesModule.ready = ready;

  return ready;
};

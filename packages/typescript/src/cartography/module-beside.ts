/**
 * A WebAssembly module loaded beside the vector tiles module with the first file it reads, in the page or in a worker
 * alike: the archives module (`archives.ts`) and the NITF module (`nitf.ts`), each of which makes requests of its own
 * under the page's request rules.
 */

import { vectorTilesModule } from '../decoding/basemap/module.ts';
import { request } from '../util/fetch.ts';
import { type RulesTaker, requestRules, sendRules } from '../util/requests.ts';

/** What wasm-bindgen wrote for such a module: its loading from a response, its instance made again with a fresh
 * memory (`--experimental-reset-state-function`), and where it takes the page's request rules */
interface Bindings extends RulesTaker {
  /** The file's name (`isard_archives_bg.wasm`) */
  file: string;
  init: (options: { module_or_path: Promise<Response> }) => Promise<unknown>;
  reset: () => void;
}

/** @internal The module of `bindings`, loaded once from beside the vector tiles module: the URL the map gave the page
 * (`vectorTilesModule.url`), which a worker has from its pool as it starts (`modules`), whether the map has vector
 * tiles or not */
export const moduleBeside = (bindings: Bindings) => {
  let loaded: Promise<void> | undefined;

  const load = (url: string): Promise<void> => {
    const beside = vectorTilesModule.url;

    if (!beside) return Promise.reject(new Error(`isard: ${url}: no ${bindings.file} to read it`));

    loaded ??= bindings
      .init({ module_or_path: request(new URL(bindings.file, beside).href) })
      .then(() => sendRules(bindings, requestRules()));
    loaded.catch(() => {
      loaded = undefined;
    });

    return loaded;
  };

  return {
    /** The page's request rules given to the module when they change, once it is loaded */
    sendRules: (): void => {
      void loaded?.then(
        () => sendRules(bindings, requestRules()),
        () => undefined,
      );
    },
    /** A call of the module, loaded first for the file at `url`; after a trap (a bug of the module, not of the file:
     * its memory in no known state) its instance is made again with a fresh memory, as the vector tiles module's
     * (`recoverFromTrap`) */
    call: async <T>(url: string, call: () => Promise<T>): Promise<T> => {
      await load(url);
      try {
        return await call();
      } catch (error) {
        if (error instanceof WebAssembly.RuntimeError) {
          bindings.reset();
          sendRules(bindings, requestRules());
        }
        throw error;
      }
    },
  };
};

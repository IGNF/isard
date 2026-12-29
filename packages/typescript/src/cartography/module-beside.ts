/**
 * A WebAssembly module loaded beside the vector tiles module with the first file or tile it reads, in the page or in a
 * worker alike: the archives module (`archives.ts`) and the NITF module (`nitf.ts`), each of which makes requests of
 * its own under the page's request rules, and the regrid module (`regrid.ts`), which makes none and takes no rules.
 */

import { moduleUrl } from '../decoding/task-modules.ts';
import { request } from '../util/fetch.ts';
import { type RulesTaker, requestRules, sendRules } from '../util/requests.ts';

/** What wasm-bindgen wrote for such a module: its loading from a response, its instance made again with a fresh
 * memory (`--experimental-reset-state-function`) */
interface Bindings {
  /** The file's name (`isard_archives_bg.wasm`) */
  file: string;
  init: (options: { module_or_path: Promise<Response> }) => Promise<unknown>;
  reset: () => void;
}

/** The page's request rules given to a module that takes them: one that makes requests of its own */
const giveRules = (bindings: Bindings | (Bindings & RulesTaker)): void => {
  if ('setRequestHeaders' in bindings) sendRules(bindings, requestRules());
};

/** @internal The module of `bindings`, loaded once from beside the vector tiles module: the URL the map gave the page
 * (`setModules`), which a worker has from its pool as it starts (`modules`), whether the map has vector
 * tiles or not */
export const moduleBeside = (bindings: Bindings | (Bindings & RulesTaker)) => {
  let loaded: Promise<void> | undefined;
  /** How to fail each call in flight: at a trap the former instance never ends them */
  const callsInFlight = new Set<(error: Error) => void>();

  const load = (url: string, beside: string | undefined): Promise<void> => {
    if (!beside) return Promise.reject(new Error(`isard: ${url}: no ${bindings.file} to read it`));

    loaded ??= bindings
      .init({ module_or_path: request(new URL(bindings.file, beside).href) })
      .then(() => giveRules(bindings));
    loaded.catch(() => {
      loaded = undefined;
    });

    return loaded;
  };

  return {
    /** The page's request rules given to the module when they change, once it is loaded */
    sendRules: (): void => {
      void loaded?.then(
        () => giveRules(bindings),
        () => undefined,
      );
    },
    /** A call of the module, loaded first for the file at `url`, from beside the vector tiles module (or the file at
     * `beside`, for a call that needs no map); after a trap (a bug of the module, not of the file:
     * its memory in no known state) its instance is made again with a fresh memory and its other calls fail, as the
     * vector tiles module's (`recoverFromTrap`) */
    call: async <T>(url: string, call: () => Promise<T>, beside = moduleUrl('vectorTiles')): Promise<T> => {
      await load(url, beside);

      let fail: (error: Error) => void = () => undefined;

      try {
        return await new Promise<T>((resolve, reject) => {
          fail = reject;
          callsInFlight.add(fail);
          call().then(resolve, reject);
        });
      } catch (error) {
        if (error instanceof WebAssembly.RuntimeError) {
          bindings.reset();
          giveRules(bindings);

          const failed = [...callsInFlight].filter((other) => other !== fail);

          callsInFlight.clear();
          failed.forEach((other) => {
            other(new Error(`isard: ${bindings.file} trapped meanwhile`));
          });
        }
        throw error;
      } finally {
        callsInFlight.delete(fail);
      }
    },
  };
};

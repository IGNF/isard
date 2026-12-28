/** The compilation of isard's WebAssembly modules in the page */

import { request } from './fetch.ts';

/** Downloads and compiles a WebAssembly module of isard (`what` names it in the error: the engine, a page fails there
 * first) */
export const compileModule = async (url: string | URL, what: string): Promise<WebAssembly.Module> => {
  const response = await request(url);

  if (!response.ok) throw new Error(`isard: failed to load ${what} from ${url}: ${response.status}`);
  try {
    return await WebAssembly.compileStreaming(response.clone());
  } catch {
    // Servers that do not send application/wasm
    return WebAssembly.compile(await response.arrayBuffer());
  }
};

/** What makes the module `what` ready, once: downloaded and compiled from the URL given the first time, then `start`ed;
 * a failed download is tried again by the next call */
export const loadedOnce = (
  what: string,
  start: (module: WebAssembly.Module) => unknown,
): ((url: string | URL) => Promise<void>) => {
  let loading: Promise<void> | undefined;

  return (url) => {
    loading ??= compileModule(url, what).then(
      (module) => {
        start(module);
      },
      (error: unknown) => {
        loading = undefined;
        throw error;
      },
    );

    return loading;
  };
};

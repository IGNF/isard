/** A wasm module embedded in the package, compiled at the first call that needs it (`imagery/module.ts`,
 * `defense/module.ts`, `map/module.ts`) */

import { bytesOfBase64 } from './base64.ts';

/**
 * What makes the embedded module `name` ready, once: compiled from the package's bytes (`embedded`) at the first call
 * that needs it, so that these stay synchronous, on the page (a worker's bundle holds no bytes); `started` then runs.
 * Marked `@__PURE__` where it is called: a bundler otherwise keeps the call, and the module's bytes with it, in an
 * application that never needs the module (`scripts/build/unused-modules.ts` checks it)
 */
export const embeddedModule = (
  name: string,
  embedded: string | undefined,
  start: (from: { module: WebAssembly.Module }) => unknown,
  started: () => void = () => undefined,
): (() => void) => {
  let ready = false;

  return () => {
    if (ready) return;
    if (embedded === undefined) throw new Error(`isard: the ${name} module is the page's, not a worker's`);
    start({ module: new WebAssembly.Module(bytesOfBase64(embedded)) });
    ready = true;
    started();
  };
};

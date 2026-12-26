/**
 * The engine's module loaded, as a page has it once its first map is made, for the tests of a file that makes no map:
 * its class a stand-in, what it computes without a GPU the real one (`fakes.ts`). Imported for its effect; a file whose
 * code waits for the engine (`engineBindings`) calls `loadFakeEngine` before its tests: another file may have
 * forgotten it (`forgetEngines`).
 */
import { type Bindings, loadEngine } from '../../src/engine-loader.ts';
import { EMPTY_WASM } from './fakes.ts';

export const loadFakeEngine = (): Promise<Bindings> =>
  loadEngine(URL.createObjectURL(new Blob([EMPTY_WASM], { type: 'application/wasm' })));

await loadFakeEngine();

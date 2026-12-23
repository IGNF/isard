/**
 * The 3D Tiles contents' task as a task worker runs it (`decoding/task-runner.ts`): one call of the 3D Tiles module,
 * which downloads the content, decodes it and prepares its images for the GPU; a content with Draco geometry, KTX2
 * images or a SOG file is handed to the module built with their decoder (loaded with the first such content), which
 * runs the same task on the same bytes. A model's glTF binary goes the same way (`city/worker/models.ts`).
 */

import { type Answer, moduleReady, type Running, setModules, textureFormats } from '../../decoding/task-modules.ts';
import initDraco, * as dracoModule from '../../wasm/isard_draco.js';
import initKtx2, * as ktx2Module from '../../wasm/isard_ktx2.js';
import initSog, * as sogModule from '../../wasm/isard_sog.js';
import type { TaskOutput } from '../../wasm/isard_tiles3d.js';
import initTiles3d, * as tiles3dModule from '../../wasm/isard_tiles3d.js';

/** The 3D Tiles and glTF module, loaded once, given the page's request rules for its downloads */
const tiles3dReady = (): Promise<unknown> => moduleReady('tiles3d', initTiles3d, tiles3dModule);

/** The 3D Tiles module at `url` compiled ahead of the first task (`prepare`) */
export const prepareTiles3d = (url: string | URL): void => {
  setModules({ tiles3d: String(url) });
  tiles3dReady().catch(() => undefined);
};

/** The 3D Tiles module built with a decoder, by the name a hand-over gives (`TaskHandOver.module`); none downloads */
const WITH_DECODER = {
  draco: [initDraco, dracoModule],
  ktx2: [initKtx2, ktx2Module],
  sog: [initSog, sogModule],
} as const;

/** Task `run` of the 3D Tiles module, run again by the module with the decoder its file needs when handed over */
export const runTiles3dModule = async (
  run: 'runTiles3dTask' | 'runModelTask',
  input: Uint8Array,
  signal: AbortSignal,
): Promise<TaskOutput> => {
  await tiles3dReady();

  const output = await tiles3dModule[run](input, signal, textureFormats());

  if (!('module' in output)) return output;

  const [init, module] = WITH_DECODER[output.module];

  await moduleReady(output.module, init);

  return (await module[run](input, signal, textureFormats(), output.content)) as TaskOutput;
};

/** A 3D Tiles content's task (`Tiles3dTask`): its words and its tile's images, transferred */
export const runTiles3d = async (input: Uint8Array<ArrayBuffer>, { signal }: Running): Promise<Answer> => {
  const { words, images, transfer } = await runTiles3dModule('runTiles3dTask', input, signal);

  return [{ task: 'tiles3d', words, attached: images }, transfer];
};

/**
 * The 3D Tiles contents' task as a task worker runs it (`decoding/task-runner.ts`): one call of the 3D Tiles module,
 * which downloads the content, decodes it and prepares its images for the GPU; a content with KTX2 images or a SOG file
 * is handed to the module built with their decoder (loaded with the first such content), which runs the same task on
 * the same bytes; one with Draco geometry comes back with its Draco requests, decoded by the Draco module (the decoder
 * alone, loaded beside the KTX2 build when a file has both), and the module runs the task again with their geometry.
 * A model's glTF binary goes the same way (`city/worker/models.ts`).
 */

import { type Answer, moduleReady, type Running, setModules, textureFormats } from '../../decoding/task-modules.ts';
import initDraco, { type DracoGeometry, decodeDraco } from '../../generated/wasm/isard_draco.js';
import initKtx2, * as ktx2Module from '../../generated/wasm/isard_ktx2.js';
import initSog, * as sogModule from '../../generated/wasm/isard_sog.js';
import type { TaskHandOver, TaskOutput } from '../../generated/wasm/isard_tiles3d.js';
import initTiles3d, * as tiles3dModule from '../../generated/wasm/isard_tiles3d.js';

/** The 3D Tiles and glTF module, loaded once, given the page's request rules for its downloads */
export const tiles3dReady = (): Promise<unknown> => moduleReady('tiles3d', initTiles3d, tiles3dModule);

/** The 3D Tiles module at `url` compiled ahead of the first task (`prepare`) */
export const prepareTiles3d = (url: string | URL): void => {
  setModules({ tiles3d: String(url) });
  tiles3dReady().catch(() => undefined);
};

/** The 3D Tiles module built with a decoder, by the name a hand-over gives (`TaskHandOver.module`); none downloads */
const WITH_DECODER = {
  ktx2: [initKtx2, ktx2Module],
  sog: [initSog, sogModule],
} as const;

/** One run of a task in a build of the 3D Tiles module: `content` handed over, `draco` its Draco geometry */
type Run = (
  module: typeof tiles3dModule,
  content?: Uint8Array,
  draco?: DracoGeometry[],
) => Promise<TaskOutput | TaskHandOver>;

/**
 * Task `run` in the 3D Tiles module, then as its hand-overs ask: in the module with the decoder its file needs, or
 * again in the same module, with the geometry of its Draco requests decoded by the Draco module (a KTX2 file's come
 * with its hand-over: both modules load side by side)
 */
const runInModules = async (run: Run): Promise<TaskOutput> => {
  await tiles3dReady();

  let module = tiles3dModule;
  let output = await run(module);

  while ('module' in output) {
    const { content, requests } = output;
    const decoder = output.module === 'draco' ? undefined : WITH_DECODER[output.module];

    await Promise.all([
      decoder && moduleReady(output.module, decoder[0]),
      requests?.length && moduleReady('draco', initDraco),
    ]);
    module = decoder?.[1] ?? module;
    output = await run(module, content, requests?.map(decodeDraco));
  }

  return output;
};

/** A model's glTF binary (`input`: its URL, `content`: the file) in the 3D Tiles module */
export const runModelInModules = (input: Uint8Array, content: Uint8Array): Promise<TaskOutput> =>
  runInModules((module, _, draco) => module.runModelTask(input, textureFormats(), content, draco));

/** A 3D Tiles content's task (`Tiles3dTask`): its words and its tile's images, transferred */
export const runTiles3d = async (input: Uint8Array<ArrayBuffer>, { signal }: Running): Promise<Answer> => {
  const { words, images, transfer } = await runInModules((module, content, draco) =>
    module.runTiles3dTask(input, signal, textureFormats(), content, draco),
  );

  return [{ task: 'tiles3d', words, attached: images }, transfer];
};

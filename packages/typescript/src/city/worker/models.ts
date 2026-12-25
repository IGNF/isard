/**
 * A model layer's file as a task worker runs it (`decoding/task-runner.ts`), by the task's name, its format: a glTF
 * binary in one call of the 3D Tiles module (`city/worker/tiles3d.ts`), a COLLADA document in one call of the COLLADA
 * module, an IFC file by web-ifc and the IFC module (`city/worker/ifc.ts`); each a mesh in words (`Mesh::to_words`), as
 * the threads hand a model over natively. The task's input is the file's URL. The file is downloaded while its module
 * loads (a map's first model is its module's first task: downloaded after it, the model would wait for both, one after
 * the other).
 */

import { type Answer, moduleReady, type Running } from '../../decoding/task-modules.ts';
import { type ModelGiven, modelUrl } from '../../decoding/tasks.ts';
import { fetchOk } from '../../util/fetch.ts';
import initCollada, * as colladaModule from '../../wasm/isard_collada.js';
import { runModelInModules, tiles3dReady } from './tiles3d.ts';

/** A model's request: at rest, urgent (Fetch Priority: not yet in TypeScript's lib) */
const urgent = (signal: AbortSignal): RequestInit & { priority: 'high' } => ({ signal, priority: 'high' });

/** A model's file at the URL `input` names, downloaded while module `ready` loads */
const downloaded = async (input: Uint8Array, signal: AbortSignal, ready: () => Promise<unknown>) => {
  const [response] = await Promise.all([fetchOk(modelUrl(input), urgent(signal)), ready()]);

  return new Uint8Array(await response.arrayBuffer());
};

/** A model layer's glTF binary by the 3D Tiles module: its words and images transferred */
export const runGlb = async (input: Uint8Array, { signal }: Running): Promise<Answer> => {
  const content = await downloaded(input, signal, tiles3dReady);
  const { words, images, transfer } = await runModelInModules(input, content);

  return [{ task: 'glb', words, attached: images }, transfer];
};

/**
 * A COLLADA document (`addModels({ format: 'collada' })`) by the COLLADA module, which downloads its textures (those
 * the page gave, `images`, else next to it; one that fails left empty, its material taking its color), decodes it and
 * its images: its words and images transferred. An abort while its textures download fails the task
 */
export const runCollada = async (input: Uint8Array, given: ModelGiven, { signal }: Running): Promise<Answer> => {
  const content = await downloaded(input, signal, () => moduleReady('collada', initCollada, colladaModule));
  const { words, images, transfer } = await colladaModule.runColladaTask(
    modelUrl(input),
    content,
    given.images ?? {},
    signal,
  );

  return [{ task: 'collada', words, attached: images }, transfer];
};

/**
 * A model layer's file as a task worker runs it (`decoding/task-runner.ts`): a glTF binary downloaded, read and its
 * images prepared in one call of the 3D Tiles module (`city/worker/tiles3d.ts`), a COLLADA document by the COLLADA module, an IFC file by web-ifc and the IFC module (`city/worker/ifc.ts`);
 * each a mesh in words (`Mesh::to_words`), as the threads hand a model over natively.
 */

import { type Answer, moduleReady, type Running } from '../../decoding/task-modules.ts';
import { type ModelGiven, readModelInput, WEB_IFC } from '../../decoding/tasks.ts';
import { fetchOk, request } from '../../util/fetch.ts';
import initCollada, { colladaImages, decodeCollada } from '../../wasm/isard_collada.js';
import { runIfc } from './ifc.ts';
import { runModelInModules, tiles3dReady } from './tiles3d.ts';

/** A model's request: at rest, urgent (Fetch Priority: not yet in TypeScript's lib) */
const urgent = (signal: AbortSignal): RequestInit & { priority: 'high' } => ({ signal, priority: 'high' });

/** A COLLADA document's place: none, its layer places it */
const IDENTITY = Float64Array.of(1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1);

/**
 * A model layer's glTF binary (`input`: its format and URL) by the 3D Tiles module, downloaded while the module loads
 * (a map's first model is the module's first task: downloaded after it, the model would wait for both, one after the
 * other): its words and images transferred
 */
const runGlb = async (input: Uint8Array, url: string, { signal }: Running): Promise<Answer> => {
  const [response] = await Promise.all([fetchOk(url, urgent(signal)), tiles3dReady()]);
  const content = new Uint8Array(await response.arrayBuffer());
  const { words, images, transfer } = await runModelInModules(input, content);

  return [{ task: 'model', words, attached: images }, transfer];
};

/**
 * A COLLADA document (`addModels({ format: 'collada' })`) decoded by the COLLADA module (loaded with the first one,
 * compiled while the document downloads) into a mesh in words. Its textures are those the page gave (`images`), else
 * fetched next to it; one that fails is left empty (its material takes its color). An abort while they download fails
 * the task
 */
const runCollada = async (url: string, images: Record<string, string>, { signal }: Running): Promise<Answer> => {
  const colladaReady = () => moduleReady('collada', initCollada);

  colladaReady().catch(() => undefined);

  const init = urgent(signal);
  const document = new Uint8Array(await (await fetchOk(url, init)).arrayBuffer());

  await colladaReady();

  const paths = colladaImages(document);
  const textures = await Promise.all(
    paths.map(async (path) => {
      // A path that does not resolve (against a `blob:` document's URL) fails as a request that fails
      const response = await Promise.resolve()
        .then(() => request(images[path] ?? new URL(path, url), init))
        .catch(() => undefined);

      return response?.ok ? new Uint8Array(await response.arrayBuffer()) : new Uint8Array();
    }),
  );

  signal.throwIfAborted();

  const words = decodeCollada(document, paths, textures, IDENTITY);

  return [{ task: 'model', words }, [words.buffer]];
};

/** A model task, by its file's format; `given`: what the page gives with that file */
export const runModel = (input: Uint8Array, given: ModelGiven, running: Running): Promise<Answer> => {
  const { format, url } = readModelInput(input);

  if (format === 'collada') return runCollada(url, given.images ?? {}, running);
  if (format === 'ifc') return runIfc(url, given.webIfc ?? WEB_IFC, running);

  return runGlb(input, url, running);
};

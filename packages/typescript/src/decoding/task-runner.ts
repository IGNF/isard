/**
 * What a task worker does with the messages of the one protocol (`decoding/tasks.ts`): a task started by its name is
 * run by the function of that name, which loads the wasm module it needs with its first task; its result is answered
 * with its buffers transferred, a failure or a cancellation as an error. The same file runs in the page for a map
 * without workers (`workers: false`), its replies taken instead of posted.
 */

import { cogTile, sendRulesToArchives } from '../cartography/archives.ts';
import { nitfTilePicture, sendRulesToNitf } from '../cartography/nitf.ts';
import { decodeImage, decodePixels } from '../cartography/worker/images.ts';
import { otherTile, runVectors, setVectorStyle } from '../cartography/worker/vectors.ts';
import { forgetIfc, ifcProperties, runIfc } from '../city/worker/ifc.ts';
import { runCollada, runGlb } from '../city/worker/models.ts';
import { runPlace, setPlacingStyle } from '../city/worker/placed.ts';
import { prepareTiles3d, runTiles3d } from '../city/worker/tiles3d.ts';
import { featuresBytes, readFeatureFile, transfersOf } from '../data/files.ts';
import { runPointCloud } from '../lidar/worker/points.ts';
import { askAgainOf } from '../util/fetch.ts';
import { runFieldTask } from '../weather/worker/fields.ts';
import { type Answer, modulesBytes, type Running, rulesChanged, setModules } from './task-modules.ts';
import {
  IDLE_MODULES_BYTES,
  type TaskAsked,
  type TaskReply,
  type TaskRequest,
  type TaskStart,
  WEB_IFC,
} from './tasks.ts';
import { takeVectorTilesModule } from './vector-tiles-module.ts';

/** Where a task's reply goes, with the buffers it transfers: a worker's `postMessage`, or the page's own pool */
export type Reply = (message: TaskReply, transfer?: Transferable[]) => void;

/** The tasks running, each aborted by its `cancel` */
const controllers = new Map<number, AbortController>();

/** The task asked for, run by the function of its name */
const run = async (asked: TaskAsked, running: Running): Promise<Answer> => {
  switch (asked.task) {
    case 'tiles3d':
      return runTiles3d(asked.input, running);
    case 'glb':
      return runGlb(asked.input, running);
    case 'collada':
      return runCollada(asked.input, asked.given ?? {}, running);
    case 'ifc':
      return runIfc(asked.input, asked.given?.webIfc ?? WEB_IFC, running);
    case 'pointCloud':
      return runPointCloud(asked.input, running);
    case 'grids':
    case 'streetWind':
      return runFieldTask(asked.task, asked.input, running);
    case 'vectors':
      return runVectors(asked, running);
    case 'place':
      return runPlace(asked, running, otherTile);
    case 'cog': {
      const attached = await cogTile(asked.url, asked.priority, running.signal, asked.read);
      const handed = attached instanceof ImageBitmap ? attached : attached?.values.buffer;

      return [{ task: 'cog', attached }, handed ? [handed] : []];
    }
    case 'nitfTile': {
      const attached = await nitfTilePicture(asked.url, asked.priority);

      return [{ task: 'nitfTile', attached }, attached ? [attached.buffer] : []];
    }
    case 'image':
      return decodeImage(asked.blob, asked.size, running);
    case 'pixels':
      return decodePixels(asked.blob, asked.size, running);
    case 'features': {
      const attached = await readFeatureFile(asked.file, asked.kind, asked.module, running.signal);

      return [{ task: 'features', attached }, transfersOf(attached)];
    }
    case 'ifcProperties':
      return [{ task: 'ifcProperties', attached: ifcProperties(asked.model, asked.element) }, []];
  }
};

/** What a task's last reply says of the memory it leaves (`TaskReply`) */
const memoryLeft = (): { outgrown?: true } =>
  modulesBytes() + featuresBytes() > IDLE_MODULES_BYTES ? { outgrown: true } : {};

/** A task from its start to its last reply: its result, or an error saying whether it was cancelled */
const start = async (message: TaskStart, reply: Reply): Promise<void> => {
  const { id } = message;
  const controller = new AbortController();

  controllers.set(id, controller);
  try {
    const [result, transfer] = await run(message, {
      id,
      signal: controller.signal,
      more: (part, buffers) => reply({ type: 'result', id, more: true, ...part }, buffers),
    });

    reply({ type: 'result', id, ...result, ...memoryLeft() }, transfer);
  } catch (error) {
    const askAgain = askAgainOf(error);

    reply({
      type: 'error',
      id,
      // The page makes an `Error` of it again, which writes its own `Error:` before
      error: error instanceof Error ? error.message : String(error),
      aborted: controller.signal.aborted,
      ...(askAgain && { askAgain }),
      ...memoryLeft(),
    });
  } finally {
    controllers.delete(id);
  }
};

/** Does what a message asks; a task's replies go to `reply`, given with each message. A worker passes its
 * `postMessage`; the page, when it has no workers (`workers: false`), runs the same tasks itself */
export const handleMessage = (message: TaskRequest, reply: Reply): void => {
  switch (message.type) {
    case 'modules':
      setModules(message.modules, message.formats, message.keptBytes);
      break;
    case 'requests':
      rulesChanged(message.rules);
      // The modules loaded from beside the vector tiles module take them too
      sendRulesToArchives();
      sendRulesToNitf();
      break;
    case 'broadcast':
      if (message.task === 'vectors') setVectorStyle(message.key, message.version, message.state);
      if (message.task === 'place') setPlacingStyle(message.key, message.state);
      break;
    case 'vectorTilesModule':
      takeVectorTilesModule(message.module);
      break;
    case 'start':
      void start(message, reply);
      break;
    case 'cancel':
      controllers.get(message.id)?.abort();
      break;
    case 'forget':
      forgetIfc(message.id);
      break;
  }
};

/** @internal Compiles the 3D Tiles module at `url` ahead of the first task: the page running its tasks itself
 * (`workers: false`) does it while the engine loads, so its first model does not wait for it; a failure is said by
 * the first task */
export const prepare = (url: string | URL): void => prepareTiles3d(url);

/**
 * A point cloud's task (`PointCloudTask`) as a task worker runs it (`decoding/task-runner.ts`): run by the point cloud
 * module (its `Fetch` port, the page's request rules, aborted with the task), a Potree `BROTLI` node's by the Potree
 * module, loaded with the first one; its words transferred.
 */

import { type Answer, moduleReady, type Running } from '../../decoding/task-modules.ts';
import initPoints, * as pointsModule from '../../generated/wasm/isard_points.js';
import initPotree, * as potreeModule from '../../generated/wasm/isard_potree.js';

export const runPointCloud = async (input: Uint8Array<ArrayBuffer>, { signal }: Running): Promise<Answer> => {
  await moduleReady('points', initPoints, pointsModule);

  const brotli = pointsModule.pointCloudTaskNeedsBrotli(input);

  if (brotli) await moduleReady('potree', initPotree, potreeModule);

  const run = brotli ? potreeModule.runPointCloudTask : pointsModule.runPointCloudTask;
  const words = await run(input, signal);

  return [{ task: 'pointCloud', words }, [words.buffer]];
};

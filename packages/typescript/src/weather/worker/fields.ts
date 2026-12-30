/**
 * The grid module's tasks as a task worker runs them (`decoding/task-runner.ts`): a file of grids (`GridsTask`) or a
 * street wind layer's square (`StreetWindTask`), run by the grid module (its `Fetch` port, the page's request rules,
 * aborted with the task); its words transferred.
 */

import { type Answer, moduleReady, type Running } from '../../decoding/task-modules.ts';
import initGrid, * as gridModule from '../../generated/wasm/isard_grid.js';

export const runFieldTask = async (
  task: 'grids' | 'streetWind',
  input: Uint8Array<ArrayBuffer>,
  { signal }: Running,
): Promise<Answer> => {
  await moduleReady('grid', initGrid, gridModule);

  const run = task === 'grids' ? gridModule.runGridsTask : gridModule.runStreetWindTask;
  const words = await run(input, signal);

  return [{ task, words }, [words.buffer]];
};

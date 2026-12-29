/**
 * The task worker: says it started, then runs the tasks the page starts (`decoding/task-runner.ts`) and posts their
 * replies back, their buffers transferred.
 */
import { handleMessage } from '../decoding/task-runner.ts';
import type { TaskRequest, WorkerMessage } from '../decoding/tasks.ts';
import { postRequestTimings } from '../util/request-timing.ts';

addEventListener('message', (event: MessageEvent<TaskRequest>) => {
  // Its requests, while its page's report records
  if (event.data.type === 'modules') postRequestTimings(event.data.requestChannel);
  handleMessage(event.data, (message, transfer = []) => postMessage(message, transfer));
});
postMessage({ type: 'started' } satisfies WorkerMessage);

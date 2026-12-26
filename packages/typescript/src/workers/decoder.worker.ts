/**
 * The task worker: says it started, then runs the tasks the page starts (`decoding/task-runner.ts`) and posts their
 * replies back, their buffers transferred.
 */
import { handleMessage } from '../decoding/task-runner.ts';
import type { TaskRequest, WorkerMessage } from '../decoding/tasks.ts';
import { postRequestTimings } from '../util/request-timing.ts';

// Its requests, while a page's report records
postRequestTimings();

addEventListener('message', (event: MessageEvent<TaskRequest>) => {
  handleMessage(event.data, (message, transfer = []) => postMessage(message, transfer));
});
postMessage({ type: 'started' } satisfies WorkerMessage);

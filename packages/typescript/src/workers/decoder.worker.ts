/**
 * Decoding worker: runs the decoding jobs (`decoding/decoder.ts`) the page sends it, and posts their replies back.
 */
import { handleMessage } from '../decoding/decoder.ts';
import type { WorkerRequest } from '../decoding/protocol.ts';
import { postRequestTimings } from '../util/request-timing.ts';

// Its requests, while a page's report records
postRequestTimings();

addEventListener('message', (event: MessageEvent<WorkerRequest>) => {
  handleMessage(event.data, (message, transfer = []) => postMessage(message, transfer));
});

/**
 * The tasks (`decoding/task-runner.ts`) as a file of their own, for a page without workers (`workers: false`):
 * `decoding/task-pool.ts` loads it by URL when the first task is started, as a worker is loaded, so that no bundle of
 * the page carries the tasks.
 */
// biome-ignore lint/performance/noBarrelFile: the entry point of a bundle, which is the point of the file
export { handleMessage, prepare } from '../decoding/task-runner.ts';

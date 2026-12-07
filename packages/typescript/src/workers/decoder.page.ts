/**
 * The decoding jobs (`decoding/decoder.ts`) as a file of their own, for a page without decoding workers
 * (`workers: false`): `decoding/page-decoder.ts` loads it by URL when the first job is asked for, as a worker is loaded,
 * so that no bundle of the page carries the jobs.
 */
// biome-ignore lint/performance/noBarrelFile: the entry point of a bundle, which is the point of the file
export { handleMessage, prepare } from '../decoding/decoder.ts';

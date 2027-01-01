/**
 * What a task's function uses of the worker that runs it (`decoding/task-runner.ts`): the wasm modules, each loaded by
 * its name with the first task that needs it and given the page's request rules for its downloads; the compressed
 * texture formats the GPU reads; the task's number, its abort signal and its way to answer before its end.
 */

import type { TextureFormats } from '../generated/wasm/isard_tiles3d.js';
import { fetchOk } from '../util/fetch.ts';
import { type RequestRules, type RulesTaker, requestRules, sendRules, setRequestRules } from '../util/requests.ts';
import { LEAST_KEPT_BYTES, type TaskModules, type TaskResult } from './tasks.ts';

/** A task running: its number, the signal its cancellation aborts, and `more` to answer before its end (an IFC
 * file's storeys before its last) */
export interface Running {
  id: number;
  signal: AbortSignal;
  more: (result: TaskResult, transfer: Transferable[]) => void;
}

/** What a task's function gives: its result (`kept`: the worker keeps something for it until `forget`) and the
 * buffers and bitmaps to transfer, not copy */
export type Answer = [result: TaskResult & { kept?: true }, transfer: Transferable[]];

/** A wasm-bindgen module's `init` */
type Init = (input: { module_or_path: Promise<Response | WebAssembly.Module> }) => Promise<unknown>;

const urls: Partial<TaskModules> = {};
let gpuFormats: TextureFormats = { astc: false, bptc: false, etc: false, s3tc: false };
/** The bytes of source tiles this worker keeps for its vector tiles' tasks; the least a worker keeps until told */
let kept = LEAST_KEPT_BYTES;
/** The modules loaded or loading, and those among them whose downloads follow the page's request rules */
const loading = new Map<keyof TaskModules, Promise<unknown>>();
const takers = new Map<keyof TaskModules, RulesTaker>();
/** The memory of each module loaded, which never shrinks */
const memories = new Map<keyof TaskModules, WebAssembly.Memory>();

/** Where the modules are and what the GPU reads (the `modules` message) */
export const setModules = (modules: Partial<TaskModules>, formats?: TextureFormats, keptBytes?: number): void => {
  Object.assign(urls, modules);
  gpuFormats = formats ?? gpuFormats;
  kept = keptBytes ?? kept;
};

/** The bytes of source tiles this worker keeps */
export const keptBytes = (): number => kept;

/** The compressed texture formats the GPU reads */
export const textureFormats = (): TextureFormats => gpuFormats;

/** The URL module `name` is loaded from; empty before the `modules` message */
export const moduleUrl = (name: keyof TaskModules): string => urls[name] ?? '';

/** Module `name` loaded by `init`, once (a failure is tried again by the next task); `rules`: its exports that take
 * the page's request rules, given now and each time they change; `fromPage`: the module compiled by the page, waited
 * for, loaded here if it gives none */
export const moduleReady = (
  name: keyof TaskModules,
  init: Init,
  rules?: RulesTaker,
  fromPage?: Promise<WebAssembly.Module | undefined>,
): Promise<unknown> => {
  const known = loading.get(name);

  if (known) return known;

  const module = async () => (await fromPage) ?? fetchOk(moduleUrl(name));
  const loaded = init({ module_or_path: module() }).then((exports) => {
    const memory = (exports as { memory?: WebAssembly.Memory } | undefined)?.memory;

    if (memory) memories.set(name, memory);
    if (rules) sendRules(rules, requestRules());
  });

  loading.set(name, loaded);
  if (rules) takers.set(name, rules);
  loaded.catch(() => loading.delete(name));

  return loaded;
};

/** The bytes the modules loaded take, but the vector tiles', which keeps tiles within a budget of its own */
export const modulesBytes = (): number =>
  [...memories].reduce((sum, [name, memory]) => (name === 'vectorTiles' ? sum : sum + memory.buffer.byteLength), 0);

/** The page's request rules changed (the `requests` message): this worker's own requests and its loaded modules'
 * downloads follow them */
export const rulesChanged = (rules: RequestRules): void => {
  setRequestRules(rules);
  takers.forEach((taker, name) => {
    loading.get(name)?.then(
      () => sendRules(taker, rules),
      () => undefined,
    );
  });
};

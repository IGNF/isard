/**
 * The decoding jobs run in the page, for a map without decoding workers (`workers: false`): the same jobs as the
 * workers' (`decoding/decoder.ts`, loaded when the first one is asked for), their replies taken here instead of
 * posted. What the page decodes this way holds the page's thread while it runs. The jobs' bundle keeps its own copy of
 * the page's request rules (headers, allowed origins), given to it as to a worker before a job when they changed.
 */

import { type RequestRules, requestRules } from '../util/requests.ts';
import {
  type DecodedModel,
  type IfcStoreyPart,
  type ModelFormat,
  type ModelGiven,
  modelLoad,
  type TaskWords,
  type WorkerReply,
  type WorkerRequest,
} from './protocol.ts';

/** The decoding jobs' module, as `decoder.page.js` bundles it */
type Jobs = typeof import('./decoder.ts');

/** The modules' URLs and the GPU's texture formats the jobs need (a worker's `init` message) */
export type DecoderInit = Omit<Extract<WorkerRequest, { type: 'init' }>, 'type'>;

interface Pending {
  resolve: (decoded: DecodedModel) => void;
  reject: (error: Error) => void;
  /** An IFC file's storeys before its last, as each arrives */
  storey?: ((part: IfcStoreyPart) => void) | undefined;
}

/** The jobs' module is shared by the page's maps, their requests' numbers not: each job is renumbered for the page */
let nextJob = 0;

export class PageDecoder {
  /** A request's job, by the request's number */
  private readonly jobOf = new Map<number, number>();
  /** The job whose IFC file is kept open, by its model's request (for its elements' properties) */
  private readonly ifcFiles = new Map<number, number>();
  private jobs: Promise<Jobs> | undefined;
  /** The request rules the jobs' bundle was last given */
  private rules: RequestRules | undefined;

  /** `module`: the URL of the jobs' bundle (`decoder.page.js`, next to the workers) */
  constructor(
    private readonly module: string,
    private readonly init: DecoderInit,
  ) {}

  /** @internal Runs a 3D Tiles content's task (`TileLoader.loadTiles3d`'s arguments) */
  loadTiles3d(id: number, input: Uint8Array<ArrayBuffer>): Promise<Required<TaskWords>> {
    return this.job<Required<TaskWords>>(id, (job) => ({ type: 'tiles3d', id: job, input }));
  }

  /** @internal Runs a point cloud's task (`TileLoader.loadPointCloud`'s arguments) */
  loadPointCloud(id: number, input: Uint8Array<ArrayBuffer>): Promise<TaskWords> {
    return this.job<TaskWords>(id, (job) => ({ type: 'pointCloud', id: job, input }));
  }

  /** @internal Runs a file of grids' task (`TileLoader.loadGrids`'s arguments) */
  loadGrids(id: number, input: Uint8Array<ArrayBuffer>): Promise<TaskWords> {
    return this.job<TaskWords>(id, (job) => ({ type: 'grids', id: job, input }));
  }

  /** @internal Solves a street wind layer's square (`TileLoader.loadStreetWind`'s arguments) */
  loadStreetWind(id: number, input: Uint8Array<ArrayBuffer>): Promise<TaskWords> {
    return this.job<TaskWords>(id, (job) => ({ type: 'streetWind', id: job, input }));
  }

  /** @internal Fetches and decodes a model layer's file at `url` (`TileLoader.loadModel`'s arguments) */
  async loadModel(
    id: number,
    url: string,
    format: ModelFormat,
    given: ModelGiven | undefined,
    storey?: (part: IfcStoreyPart) => void,
  ): Promise<DecodedModel> {
    const decoding = this.job<DecodedModel>(id, (job) => modelLoad(job, url, format, given), storey);
    // Numbered as it starts
    const job = this.jobOf.get(id);
    const decoded = await decoding;

    if (format === 'ifc' && job !== undefined) this.ifcFiles.set(id, job);

    return decoded;
  }

  /** @internal The model of request `id` is let go (`TileLoader.forget`): the IFC file kept for it closed */
  forget(id: number): void {
    const job = this.ifcFiles.get(id);

    if (job === undefined) return;
    this.ifcFiles.delete(id);
    void this.jobs?.then(({ handleMessage }) => handleMessage({ type: 'forget', id: job }, () => undefined));
  }

  /** @internal The properties of element `element` of the IFC model of request `model` (`TileLoader.ifcProperties`) */
  async ifcProperties(model: number, element: number): Promise<string> {
    const job = this.ifcFiles.get(model);

    if (job === undefined || !this.jobs) return '{}';

    const { handleMessage } = await this.jobs;

    return new Promise((resolve) => {
      handleMessage({ type: 'ifcProperties', id: nextJob++, model: job, element }, (reply) => {
        if (reply.type === 'ifcProperties') resolve(reply.properties);
      });
    });
  }

  /** A load run as the page's job, numbered for the page (`message` of that number), its reply settling the promise
   * (an IFC file's storeys before its last to `storey`) */
  private job<T extends DecodedModel>(
    id: number,
    message: (
      job: number,
    ) => Extract<WorkerRequest, { type: 'load' | 'tiles3d' | 'pointCloud' | 'grids' | 'streetWind' }>,
    storey?: (part: IfcStoreyPart) => void,
  ): Promise<T> {
    const job = nextJob++;

    this.jobOf.set(id, job);

    return new Promise<T>((resolve, reject) => {
      const pending = { resolve: resolve as Pending['resolve'], reject, storey };

      this.run().then(
        ({ handleMessage }) => {
          this.giveRules(handleMessage);
          handleMessage(message(job), (reply) => settle(pending, reply));
        },
        (error: unknown) => reject(error instanceof Error ? error : new Error(String(error))),
      );
    }).finally(() => {
      if (this.jobOf.get(id) === job) this.jobOf.delete(id);
    });
  }

  /** The page's request rules given to the jobs' bundle when they changed since it was last given them */
  private giveRules(handleMessage: Jobs['handleMessage']): void {
    const rules = requestRules();

    if (rules === this.rules) return;
    this.rules = rules;
    handleMessage({ type: 'requests', rules }, () => undefined);
  }

  /** Stops a request's job; its reply, an abort, rejects the request */
  abort(id: number): void {
    const job = this.jobOf.get(id);

    if (job === undefined) return;
    // The abort has no reply of its own
    void this.jobs?.then(({ handleMessage }) => handleMessage({ type: 'abort', id: job }, () => undefined));
  }

  /** The jobs' module, loaded and given its modules' URLs once; an import that failed is tried again by the next job */
  private run(): Promise<Jobs> {
    this.jobs ??= import(/* @vite-ignore */ this.module).then(
      (jobs) => {
        jobs.handleMessage({ type: 'init', ...this.init }, () => undefined);

        return jobs;
      },
      (error: unknown) => {
        this.jobs = undefined;
        throw error;
      },
    );

    return this.jobs;
  }
}

/** A load's reply, settling its promise */
const settle = (pending: Pending, reply: WorkerReply): void => {
  if (
    reply.type === 'tiles3d' ||
    reply.type === 'model' ||
    reply.type === 'pointCloud' ||
    reply.type === 'grids' ||
    reply.type === 'streetWind'
  )
    pending.resolve(reply);
  else if (reply.type === 'ifcStorey' && !reply.last) pending.storey?.(reply);
  else if (reply.type === 'ifcStorey') pending.resolve(reply);
  else if (reply.type === 'error') {
    pending.reject(reply.aborted ? new DOMException(`tile ${reply.id} aborted`, 'AbortError') : new Error(reply.error));
  } else pending.reject(new Error(`isard: unexpected reply "${reply.type}" to a load`));
};

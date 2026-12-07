/**
 * The decoding jobs run in the page, for a map without decoding workers (`workers: false`): the same jobs as the
 * workers' (`decoding/decoder.ts`, loaded when the first one is asked for), their replies taken here instead of
 * posted. What the page decodes this way holds the page's thread while it runs.
 */

import type { DecodedTile } from '../wasm/isard_tiles3d.js';
import type { WorkerReply, WorkerRequest } from './protocol.ts';

/** The decoding jobs' module, as `decoder.page.js` bundles it */
type Jobs = typeof import('./decoder.ts');

/** The modules' URLs and the GPU's texture formats the jobs need (a worker's `init` message) */
export type DecoderInit = Omit<Extract<WorkerRequest, { type: 'init' }>, 'type'>;

interface Pending {
  resolve: (tile: DecodedTile) => void;
  reject: (error: Error) => void;
}

/** The jobs' module is shared by the page's maps, their requests' numbers not: each job is renumbered for the page */
let nextJob = 0;

export class PageDecoder {
  /** A request's job, by the request's number */
  private readonly jobOf = new Map<number, number>();
  private jobs: Promise<Jobs> | undefined;

  /** `module`: the URL of the jobs' bundle (`decoder.page.js`, next to the workers) */
  constructor(
    private readonly module: string,
    private readonly init: DecoderInit,
  ) {}

  /** Fetches and decodes a 3D Tiles content or a glTF at `url` (`TileLoader.load`'s arguments) */
  load(
    id: number,
    url: string,
    transform: Float64Array,
    yUp: boolean,
    reload: boolean,
    priority?: 'high' | 'low',
    quantized = false,
    compressed = false,
    collada = false,
  ): Promise<DecodedTile> {
    const job = nextJob++;

    this.jobOf.set(id, job);

    return new Promise<DecodedTile>((resolve, reject) => {
      const pending = { resolve, reject };

      this.run().then(
        ({ handleMessage }) =>
          handleMessage(
            {
              type: 'load',
              id: job,
              url,
              transform,
              yUp,
              reload,
              quantized,
              compressed,
              ...(priority ? { priority } : {}),
              ...(collada ? { collada } : {}),
            },
            (reply) => settle(pending, reply),
          ),
        (error: unknown) => reject(error instanceof Error ? error : new Error(String(error))),
      );
    }).finally(() => {
      if (this.jobOf.get(id) === job) this.jobOf.delete(id);
    });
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
  if (reply.type === 'tile') pending.resolve(reply.tile);
  else if (reply.type === 'error') {
    pending.reject(reply.aborted ? new DOMException(`tile ${reply.id} aborted`, 'AbortError') : new Error(reply.error));
  } else pending.reject(new Error(`isard: unexpected reply "${reply.type}" to a load`));
};

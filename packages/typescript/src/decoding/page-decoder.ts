/**
 * The decoding jobs run in the page, for a map without decoding workers (`workers: false`): the same jobs as the
 * workers' (`decoding/decoder.ts`, loaded when the first one is asked for), their replies taken here instead of
 * posted. What the page decodes this way holds the page's thread while it runs.
 */

import type { DecodedTile } from '../wasm/isard_tiles3d.js';
import type { WorkerReply, WorkerRequest } from './protocol.ts';

/** The modules' URLs and the GPU's texture formats the jobs need (a worker's `init` message) */
export type DecoderInit = Omit<Extract<WorkerRequest, { type: 'init' }>, 'type'>;

interface Pending {
  resolve: (tile: DecodedTile) => void;
  reject: (error: Error) => void;
}

export class PageDecoder {
  private readonly pending = new Map<number, Pending>();
  private jobs: Promise<typeof import('./decoder.ts')> | undefined;

  constructor(private readonly init: DecoderInit) {}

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
  ): Promise<DecodedTile> {
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      this.run().then(
        ({ handleMessage }) =>
          handleMessage(
            { type: 'load', id, url, transform, yUp, reload, quantized, compressed, ...(priority ? { priority } : {}) },
            (reply) => this.receive(reply),
          ),
        (error: unknown) => this.receive({ type: 'error', id, error: String(error), aborted: false }),
      );
    });
  }

  /** Stops a request's job; its reply, an abort, rejects the request */
  abort(id: number): void {
    void this.jobs?.then(({ handleMessage }) => handleMessage({ type: 'abort', id }, (reply) => this.receive(reply)));
  }

  /** The jobs' module, loaded and given its modules' URLs once */
  private run(): Promise<typeof import('./decoder.ts')> {
    this.jobs ??= import('./decoder.ts').then((jobs) => {
      jobs.handleMessage({ type: 'init', ...this.init }, () => undefined);

      return jobs;
    });

    return this.jobs;
  }

  private receive(reply: WorkerReply): void {
    const pending = this.pending.get(reply.id);

    if (!pending) return;
    this.pending.delete(reply.id);
    if (reply.type === 'tile') pending.resolve(reply.tile);
    else if (reply.type === 'error') {
      pending.reject(
        reply.aborted ? new DOMException(`tile ${reply.id} aborted`, 'AbortError') : new Error(reply.error),
      );
    } else pending.reject(new Error(`isard: unexpected reply "${reply.type}" to a load`));
  }
}

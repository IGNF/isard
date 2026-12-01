/**
 * The requests of a layer whose tiles follow the view (`VectorTiles`' extrusions, streets' wind, trees;
 * the vectors' are the engine's streaming): the
 * tiles held or asked for, by key, each with the controller that aborts its request.
 */

/** Pause before the tiles that failed are asked for again when no move brings an update (ms), doubled at each failure
 * in a row up to `RETRY_MAX_MS` */
const RETRY_FIRST_MS = 1000;
const RETRY_MAX_MS = 30_000;

export class TileRequests {
  private readonly held = new Map<string, AbortController>();
  /** The requests not answered yet, by key */
  private readonly pending = new Map<string, Promise<void>>();
  /** What asks again for the tiles that failed (the layer's update), and when it is due */
  private readonly retry: {
    update?: () => void;
    timer: ReturnType<typeof setTimeout> | undefined;
    wait: number;
  } = { timer: undefined, wait: RETRY_FIRST_MS };

  /** Asks again for the tiles that failed with `update` (the layer's), after a pause: a still map brings no update of
   * its own, a tile failed would wait for the next move */
  retryWith(update: () => void): void {
    this.retry.update = update;
  }

  /** Whether the tile is held or asked for */
  has(key: string): boolean {
    return this.held.has(key);
  }

  /** The keys of the tiles held or asked for (a copy: the tiles can be dropped while it is gone through) */
  keys(): string[] {
    return [...this.held.keys()];
  }

  /** Holds a new request under `key` (the one it held before is forgotten, not aborted); returns its signal */
  start(key: string): AbortSignal {
    return this.open(key).signal;
  }

  /**
   * Asks for a tile (`request`) and does with its answer what `use` does, unless the request was aborted meanwhile. On
   * a failure of either, the tile is forgotten (the next update asks for it again); an error of `use` (the engine
   * refusing the tile) is reported, never left unhandled
   */
  ask<T>(key: string, request: (signal: AbortSignal) => Promise<T>, use: (answer: T) => unknown): Promise<void> {
    const controller = this.open(key);
    // A later request under the same key is not forgotten by this one's failure (nor one dropped: it is not wanted)
    const forget = () => {
      if (this.held.get(key) !== controller) return;
      this.held.delete(key);
      this.failed();
    };

    const answered = request(controller.signal)
      .then(async (answer) => {
        if (controller.signal.aborted) return;

        try {
          await use(answer);
          this.retry.wait = RETRY_FIRST_MS;
        } catch (error) {
          console.warn('isard: a vector tile not drawn', error);
          forget();
        }
      }, forget)
      .finally(() => {
        if (this.pending.get(key) === answered) this.pending.delete(key);
      });

    this.pending.set(key, answered);

    return answered;
  }

  /** Resolves once the tiles of `keys` asked for, by this update or an earlier one, are answered (or dropped) */
  answered(keys: Iterable<string>): Promise<void> {
    return Promise.all([...keys].map((k) => this.pending.get(k))).then(() => undefined);
  }

  /** Aborts the tile's request and forgets it */
  drop(key: string): void {
    this.held.get(key)?.abort();
    this.held.delete(key);
  }

  /** Aborts every request and forgets every tile, a retry due with them */
  abortAll(): void {
    this.held.forEach((controller) => {
      controller.abort();
    });
    this.held.clear();
    clearTimeout(this.retry.timer);
    this.retry.timer = undefined;
    this.retry.wait = RETRY_FIRST_MS;
  }

  /** A tile failed: the update asked for after the pause, once for every tile failed meanwhile */
  private failed(): void {
    const { update, timer, wait } = this.retry;

    if (!update || timer !== undefined) return;
    this.retry.timer = setTimeout(() => {
      this.retry.timer = undefined;
      update();
    }, wait);
    this.retry.wait = Math.min(wait * 2, RETRY_MAX_MS);
  }

  private open(key: string): AbortController {
    const controller = new AbortController();

    this.held.set(key, controller);

    return controller;
  }
}

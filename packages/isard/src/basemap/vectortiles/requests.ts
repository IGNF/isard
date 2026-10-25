/**
 * The requests of a layer whose tiles follow the view (`VectorTiles`' extrusions, streets' wind, trees, vectors): the
 * tiles held or asked for, by key, each with the controller that aborts its request.
 */

export class TileRequests {
  private readonly held = new Map<string, AbortController>();
  /** The requests not answered yet, by key */
  private readonly pending = new Map<string, Promise<void>>();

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
    // A later request under the same key is not forgotten by this one's failure
    const forget = () => {
      if (this.held.get(key) === controller) this.held.delete(key);
    };

    const answered = request(controller.signal)
      .then(async (answer) => {
        if (controller.signal.aborted) return;

        try {
          await use(answer);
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

  /** Aborts every request and forgets every tile */
  abortAll(): void {
    this.held.forEach((controller) => {
      controller.abort();
    });
    this.held.clear();
  }

  private open(key: string): AbortController {
    const controller = new AbortController();

    this.held.set(key, controller);

    return controller;
  }
}

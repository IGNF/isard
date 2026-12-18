/**
 * A map's workers: the pool drawing vector tiles, shared by the map's `VectorTiles`, which also reads the tiles of
 * COGs and of NITF images off the page.
 */

import { cogTile } from '../cartography/archives.ts';
import { nitfTilePicture } from '../cartography/nitf.ts';
import type { Priority } from '../decoding/basemap/protocol.ts';
import type { ReadsCogTile } from '../settings.ts';
import type { GeoMapOptions } from '../types.ts';
import { BasemapWorkers, defaultWorkerCount } from './workerpool.ts';

/** The workers of a map, created on first use */
export class MapWorkers {
  /** URL of the workers' script */
  readonly url: string | URL;
  private readonly workers: GeoMapOptions['workers'];
  /** The map is destroyed: nothing more is sent to the workers */
  private readonly gone: () => boolean;
  /** Whose requests the workers' answer (cancelled together) */
  private readonly owner: object;
  /** The shared pool, created on first use */
  private shared: BasemapWorkers | undefined;
  /** The most workers of the shared pool, at the map's quality when it starts */
  private readonly most: () => number;

  /** `workers`: the map's option (false or 0, no worker); `owner`: the map; `most`: the most workers of its quality */
  constructor(
    url: string | URL,
    workers: GeoMapOptions['workers'],
    gone: () => boolean,
    owner: object,
    most: () => number = () => 4,
  ) {
    this.url = url;
    this.workers = workers;
    this.gone = gone;
    this.owner = owner;
    this.most = most;
  }

  /**
   * The workers for a `VectorTiles`: the shared pool, or a pool of its own (`own`, to stop with it) when it asks for
   * another count or URL
   */
  pool(count?: number, url?: string | URL): { pool: BasemapWorkers; own: boolean } {
    // Workers started after the map went would never be stopped
    if (this.gone()) throw new Error('isard: the map was destroyed');

    const shared = defaultWorkerCount(this.most());
    const workers = Math.max(1, count ?? shared);
    const workerUrl = url ?? this.url;

    if (workers === shared && String(workerUrl) === String(this.url)) {
      this.shared ??= new BasemapWorkers(shared, this.url);

      return { pool: this.shared, own: false };
    }

    return { pool: new BasemapWorkers(workers, workerUrl), own: true };
  }

  /** Stops the shared pool */
  terminate(): void {
    this.shared?.terminate();
    this.shared = undefined;
  }

  /** A COG's tile read and decoded by a worker (in the page without them): an image for a raster, values for the
   * relief */
  readonly cogTile: ReadsCogTile = (url, priority, signal, read) =>
    this.decodingPool()?.cogTile(url, read, signal, this.owner) ?? cogTile(url, priority, signal, read);

  /** The picture of a NITF image's tile (`nitf://<file>/<image>/{z}/{x}/{y}`), made by a worker (in the page without
   * them); undefined past the image */
  readonly nitfTile = (
    url: string,
    priority: Priority,
    signal: AbortSignal,
  ): Promise<Uint8Array<ArrayBuffer> | undefined> =>
    this.decodingPool()?.nitfTile(url, priority, signal, this.owner) ?? nitfTilePicture(url, priority, signal);

  /**
   * The workers reading the tiles of files: the shared pool, unless the map has no workers
   * (`workers: false` or 0, or none in this browser): that is done in the page then
   */
  private decodingPool(): BasemapWorkers | undefined {
    const workers = this.workers;

    if (this.gone() || workers === false || (workers !== undefined && workers <= 0)) return undefined;
    if (typeof Worker === 'undefined' || typeof OffscreenCanvas === 'undefined') return undefined;

    return this.pool().pool;
  }
}

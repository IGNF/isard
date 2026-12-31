/**
 * A WFS followed as the camera moves (`GeoMap.followWfs`), the page's half. The engine chooses the tiles
 * (`isard_layers::feature_layers::follow`: the view's tiles at one level, the nearest first, kept, cancelled, let go);
 * the page downloads them with its request rules; the features module reads each answer and gathers the tiles shown
 * into the layer's columns (`FollowedTiles`, one feature once by its id).
 */

import { FeatureColumns, type GeometryKind } from '../data/columns.ts';
import { type Properties, readColumns } from '../data/features.ts';
import { featuresModule, KIND_NUMBERS, takenOut } from '../data/files.ts';
import { ExtrusionLayer } from '../generated/city/extrusions.ts';
import type { CircleLayer, FillLayer, LineLayer } from '../generated/data/features.ts';
import type { FollowWfsOptions } from '../generated/types.ts';
import { FollowedTiles } from '../generated/wasm/isard_features.js';
import type { Engine } from '../generated/wasm/isard_webgpu.js';
import { prepareGeodesy } from '../geodesy/module.ts';
import { httpError, request } from '../util/fetch.ts';
import { report } from '../util/report.ts';
import type { FailedSource, SayFailure } from './failures.ts';
import type { InScene } from './in-scene.ts';

/** A WFS followed. Its features are the layer's (`layer.features()`, an extrusion layer's `properties()`); `stop` lets
 * the layer be (its features stay) */
export interface FollowedWfs {
  /** Tiles requested and not answered yet */
  readonly pending: number;
  stop(): void;
}

/** The layers a WFS followed fills */
export type FollowedLayer<P = Properties> = FillLayer<P> | LineLayer<P> | CircleLayer<P> | ExtrusionLayer<P>;

/** What following needs of the map */
export interface FollowHost {
  /** Calls `listener` when the view may show other tiles: a move ended, a new size, the map idle */
  onViewChange(listener: () => void): () => void;
  /** Forgets a follow stopped */
  forget(item: InScene): void;
  /** Tells that something could not be loaded (`GeoMap.failed`) */
  failed(error: unknown, what?: FailedSource, say?: SayFailure): void;
}

/** Milliseconds the arrivals are gathered before the layer's features are set again */
const SET_DATA_MS = 150;

/** A WFS followed into a layer, given again to a new engine (`InScene`) */
export class WfsFollow<P = Properties> implements InScene, FollowedWfs {
  readonly #options: FollowWfsOptions;
  readonly #kind: GeometryKind;
  /** The engine followed in and the follow's id there; undefined before an engine, after it is lost or stopped */
  #engine: Engine | undefined;
  #id: number | undefined;
  /** Each tile's features, by its node in the engine's follow */
  #tiles: FollowedTiles;
  readonly #requests = new Map<number, AbortController>();
  /** Each tile's properties, read once (an extrusion layer's, which keeps them per building) */
  readonly #properties = new Map<number, P[]>();
  #publishing: ReturnType<typeof setTimeout> | undefined;
  #waking: ReturnType<typeof setTimeout> | undefined;
  #stopped = false;
  /** A tile's failure was said: the engine asks for it again after a pause, the next ones are not */
  #failureSaid = false;
  readonly #off: () => void;

  constructor(
    private readonly host: FollowHost,
    private readonly layer: FollowedLayer<P>,
    options: FollowWfsOptions,
  ) {
    this.#options = options;
    this.#kind = layer instanceof ExtrusionLayer ? 'polygons' : layer.geometryKind;
    featuresModule();
    this.#tiles = new FollowedTiles(KIND_NUMBERS[this.#kind], options.srsName);
    this.#off = host.onViewChange(() => this.update());
  }

  get pending(): number {
    return this.#requests.size;
  }

  /** @internal Follows in `engine` (the map's first, or a new one after the GPU was lost), from no tile */
  attach(engine: Engine): void {
    if (this.#stopped) return;
    this.reset();

    // The defaults (the Géoplateforme, level 15, 5000 features a tile, 64 tiles kept) are the engine's follow's
    const { url, typeName, srsName, count, params = {}, zoom, kept } = this.#options;
    // A parameter left undefined is not sent
    const given = Object.entries(params).filter(([, value]) => value !== undefined);

    this.#engine = engine;
    this.#id = engine.addFollow(url, typeName, srsName, count, given.flat().map(String), zoom, kept);
    this.update();
  }

  /** @internal Its engine lost: its requests cancelled, its tiles let go, until attached again */
  drop(): void {
    this.reset();
  }

  remove(): void {
    this.stop();
  }

  stop(): void {
    if (this.#stopped) return;
    this.#off();
    if (this.#engine && this.#id !== undefined) this.#engine.removeFollow(this.#id);
    this.reset();
    clearTimeout(this.#publishing);
    this.#tiles.free();
    this.#stopped = true;
    this.host.forget(this);
  }

  /** No engine, no request, no tile */
  private reset(): void {
    this.#requests.forEach((controller) => {
      controller.abort();
    });
    this.#requests.clear();
    clearTimeout(this.#waking);
    this.#waking = undefined;
    if (this.#engine) {
      this.#tiles.free();
      this.#tiles = new FollowedTiles(KIND_NUMBERS[this.#kind], this.#options.srsName);
    }
    this.#properties.clear();
    this.#engine = undefined;
    this.#id = undefined;
  }

  /** The follow brought to the view: the tiles it asks for downloaded, those it leaves cancelled or let go */
  private update(): void {
    const engine = this.#engine;
    const id = this.#id;
    const asks = engine && id !== undefined ? engine.updateFollow(id) : undefined;

    if (!engine || id === undefined || !asks) return;

    const { load, urls, cancel, unload, wake } = asks;

    asks.free();
    cancel.forEach((node) => {
      this.#requests.get(node)?.abort();
      this.#requests.delete(node);
    });
    unload.forEach((node) => {
      this.forgetTile(node);
    });
    load.forEach((node, i) => {
      void this.download(engine, id, node, urls[i] ?? '');
    });
    clearTimeout(this.#waking);
    this.#waking = wake === undefined ? undefined : setTimeout(() => this.update(), wake - performance.now());
    this.publishSoon();
  }

  /** Tile `node` downloaded and read. When it fails, the engine is told the server's answer: it says whether to ask
   * again */
  private async download(engine: Engine, id: number, node: number, url: string): Promise<void> {
    const controller = new AbortController();

    this.#requests.set(node, controller);

    const failure = await this.read(node, url, controller);

    // Cancelled, or the engine lost meanwhile
    if (this.#requests.get(node) !== controller) return;
    this.#requests.delete(node);
    if (failure) {
      this.sayFailure(failure.error);
      engine.followFailed(id, node, failure.status);
    } else {
      this.#properties.delete(node);
      if (!engine.followArrived(id, node)) this.forgetTile(node);
    }
    // A request done: the next waiting its turn asked for
    this.update();
  }

  /** Tile `node`'s answer among the tiles, unless its request was cancelled meanwhile. Its failure otherwise, with the
   * status of a whole answer: an error's, or a success's when it is not features (a server's error page) */
  private async read(
    node: number,
    url: string,
    controller: AbortController,
  ): Promise<{ error: unknown; status: number | undefined } | undefined> {
    let status: number | undefined;

    try {
      const response = await request(url, { signal: controller.signal });

      if (!response.ok) {
        status = response.status;
        throw httpError(url, status);
      }

      const answer = new Uint8Array(await response.arrayBuffer());

      status = response.status;
      if (this.#requests.get(node) === controller) this.#tiles.add(node, answer);

      return undefined;
    } catch (error) {
      return { error, status };
    }
  }

  private sayFailure(error: unknown): void {
    if (this.#failureSaid) return;
    this.#failureSaid = true;
    this.host.failed(error, { layer: this.layer, url: this.#options.url }, (e) =>
      console.warn(`isard: ${this.#options.typeName}: a tile could not be read (its next failures not reported)`, e),
    );
  }

  private forgetTile(node: number): void {
    this.#tiles.remove(node);
    this.#properties.delete(node);
  }

  private publishSoon(): void {
    this.#publishing ??= setTimeout(() => {
      // Features asked in another CRS: placed by the geodesy module
      void prepareGeodesy().then(() => this.publish(), report);
    }, SET_DATA_MS);
  }

  /** The features of the tiles shown handed to the layer, when other tiles are shown or one changed (the engine's
   * follow says) */
  private publish(): void {
    this.#publishing = undefined;

    const engine = this.#engine;
    const id = this.#id;

    if (!engine || id === undefined) return;

    const shown = engine.followShown(id);

    if (!shown) return;

    const columns = readColumns<P>(takenOut(this.#tiles.gather(shown), undefined), this.#kind);

    if (this.layer instanceof ExtrusionLayer) this.layer.setColumns(columns.geometry, this.propertiesOf(shown));
    else this.layer.setColumns(columns);
  }

  /** The properties of the features `gather(shown)` keeps (a tile's node and the feature's index in it, two numbers
   * each), each tile's read once */
  private propertiesOf(shown: Uint32Array): P[] {
    const kept = this.#tiles.kept(shown);

    return Array.from({ length: kept.length / 2 }).flatMap((_, i) => {
      const properties = this.tileProperties(kept[2 * i] ?? 0)[kept[2 * i + 1] ?? 0];

      return properties === undefined ? [] : [properties];
    });
  }

  private tileProperties(node: number): P[] {
    const known = this.#properties.get(node);
    const tile = known ? undefined : this.#tiles.tile(node);

    if (known || !tile) return known ?? [];

    const { positions, heights, offsets, attributes } = takenOut(tile, undefined);
    const columns = new FeatureColumns<P>({ kind: this.#kind, positions, heights, offsets }, new Map(attributes));
    const properties = Array.from({ length: columns.length }, (_, i) => columns.properties(i));

    this.#properties.set(node, properties);

    return properties;
  }
}

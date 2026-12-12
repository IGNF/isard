/**
 * A WFS followed as the camera moves (`GeoMap.followWfs`), the page's half. The engine chooses the tiles
 * (`isard_layers::feature_layers::follow`: the view's tiles at one level, the nearest first, kept, cancelled, let go);
 * the page downloads them with its request rules; the features module reads each answer and gathers the tiles shown
 * into the layer's columns (`FollowedTiles`, one feature once by its id).
 */

import { ExtrusionLayer } from '../city/extrusions.ts';
import { FeatureColumns, type GeometryKind } from '../data/columns.ts';
import type { CircleLayer, FillLayer, LineLayer } from '../data/features.api.ts';
import { type Properties, readColumns } from '../data/features.ts';
import { featuresModule, KIND_NUMBERS, takenOut } from '../data/files.ts';
import { prepareGeodesy } from '../geodesy/module.ts';
import { fetchOk } from '../util/fetch.ts';
import { FollowedTiles } from '../wasm/isard_features.js';
import type { Engine } from '../wasm/isard_webgpu.js';
import { report } from './checks.ts';
import type { InScene } from './in-scene.ts';

/** A WFS followed (`GeoMap.followWfs`) */
export interface FollowWfsOptions {
  /** The feature type (`BDTOPO_V3:batiment`) */
  typeName: string;
  /** The service (WFS 2.0, GeoJSON output); default the Géoplateforme's */
  url?: string;
  /** The level of the tiles asked for, each a box (default 15: some 1.2 km at the latitude of Paris). The tiles of the
   * view at that level within three times the distance from the camera to the view's center */
  zoom?: number;
  /** Features a tile at most (default 5000) */
  count?: number;
  /** The CRS of the features asked for (default EPSG:4326; another is reprojected by the layer) */
  srsName?: string;
  /** Other parameters of the request (`CQL_FILTER`, `PROPERTYNAME`…) */
  params?: Record<string, string>;
  /** Tiles kept loaded out of view, the least recently seen dropped first (default 64) */
  kept?: number;
}

/** A WFS followed. Its features are the layer's (`layer.features`, an extrusion layer's `properties()`); `stop` lets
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
}

const GEOPLATEFORME_WFS = 'https://data.geopf.fr/wfs/ows';
/** Milliseconds the arrivals are gathered before the layer's features are set again */
const SET_DATA_MS = 150;

/** Whether two lists of tiles are the same, in the same order */
const sameTiles = (a: Uint32Array, b: Uint32Array): boolean => a.length === b.length && a.every((n, i) => n === b[i]);

/** A WFS followed into a layer, given again to a new engine (`InScene`) */
export class WfsFollow<P = Properties> implements InScene, FollowedWfs {
  readonly #options: Required<Omit<FollowWfsOptions, 'srsName'>> & { srsName: string | undefined };
  readonly #kind: GeometryKind;
  /** The engine followed in and the follow's id there; undefined before an engine, after it is lost or stopped */
  #engine: Engine | undefined;
  #id: number | undefined;
  /** Each tile's features, by its node in the engine's follow */
  #tiles: FollowedTiles;
  readonly #requests = new Map<number, AbortController>();
  /** Each tile's properties, read once (an extrusion layer's, which keeps them per building) */
  readonly #properties = new Map<number, P[]>();
  /** The tiles last handed to the layer, and whether a tile's features changed since */
  #shown: Uint32Array = new Uint32Array();
  #changed = false;
  #publishing: ReturnType<typeof setTimeout> | undefined;
  #waking: ReturnType<typeof setTimeout> | undefined;
  #stopped = false;
  readonly #off: () => void;

  constructor(
    private readonly host: FollowHost,
    private readonly layer: FollowedLayer<P>,
    options: FollowWfsOptions,
  ) {
    const { typeName, url = GEOPLATEFORME_WFS, zoom = 15, count = 5000, srsName, params = {}, kept = 64 } = options;

    this.#options = { typeName, url, zoom, count, srsName, params, kept };
    this.#kind = layer instanceof ExtrusionLayer ? 'polygons' : layer.geometryKind;
    featuresModule();
    this.#tiles = new FollowedTiles(KIND_NUMBERS[this.#kind], srsName);
    this.#off = host.onViewChange(() => this.update());
  }

  get pending(): number {
    return this.#requests.size;
  }

  /** @internal Follows in `engine` (the map's first, or a new one after the GPU was lost), from no tile */
  attach(engine: Engine): void {
    if (this.#stopped) return;
    this.reset();

    const { url, typeName, srsName, count, params, zoom, kept } = this.#options;

    this.#engine = engine;
    this.#id = engine.addFollow(url, typeName, srsName, count, Object.entries(params).flat(), zoom, kept);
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
    this.#shown = new Uint32Array();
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

  /** Tile `node` downloaded and read; asked again after a pause when it fails */
  private async download(engine: Engine, id: number, node: number, url: string): Promise<void> {
    const controller = new AbortController();

    this.#requests.set(node, controller);
    try {
      const answer = new Uint8Array(await (await fetchOk(url, { signal: controller.signal })).arrayBuffer());

      // Cancelled, or the engine lost meanwhile
      if (this.#requests.get(node) !== controller) return;
      this.#requests.delete(node);
      this.#tiles.add(node, answer);
      this.#properties.delete(node);
      if (engine.followAnswered(id, node, true)) this.#changed = true;
      else this.forgetTile(node);
    } catch {
      if (this.#requests.get(node) !== controller) return;
      this.#requests.delete(node);
      engine.followAnswered(id, node, false);
    }
    // A request done: the next waiting its turn asked for
    this.update();
  }

  private forgetTile(node: number): void {
    this.#tiles.remove(node);
    this.#properties.delete(node);
    this.#changed = true;
  }

  private publishSoon(): void {
    this.#publishing ??= setTimeout(() => {
      // Features asked in another CRS: placed by the geodesy module
      void prepareGeodesy().then(() => this.publish(), report);
    }, SET_DATA_MS);
  }

  /** The features of the tiles shown handed to the layer, when other tiles are shown or one changed */
  private publish(): void {
    this.#publishing = undefined;

    const engine = this.#engine;
    const id = this.#id;

    if (!engine || id === undefined) return;

    const shown = engine.followShown(id);

    if (!this.#changed && sameTiles(shown, this.#shown)) return;
    this.#changed = false;
    this.#shown = shown;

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

/**
 * What the layers of a `VectorTiles` (its extrusions, streets' wind, trees, vectors and labels) use of it: built by
 * the instance for its layers only, its own fields staying private.
 */

import type { BasemapResponse, BasemapWork } from '../../decoding/basemap/protocol.ts';
import type { Layer } from '../../layers/layers.ts';
import type { BasemapWorkers } from '../../map/workerpool.ts';
import type { GeoMap } from '../../map.ts';
import type { Style, StyleLayer } from '../../style/vectorstyle.ts';
import type { LoadedSprite } from '../icons.ts';
import type { RasterLayer } from '../raster.api.ts';
import type { TileRequests } from './requests.ts';
import type { LoadedStyle } from './style.ts';

/** A renderer sent to the workers: its key, the source's deepest level, its style layers */
export interface Renderer {
  key: string;
  maxzoom: number;
  layers: StyleLayer[];
}

export interface VectorTilesContext {
  readonly map: GeoMap;
  /** The style once loaded, with its source resolved */
  readonly ready: Promise<LoadedStyle>;
  /** Its raster and label layers, removed with it: a layer made is added to them */
  readonly layers: Layer[];
  /** Called when it is destroyed: a layer adds what stops it (its listeners, its timers) */
  readonly cleanup: (() => void)[];
  /** Prefix of the names of its sprites' images among the map's icons */
  readonly iconPrefix: string;
  /** Whether it was destroyed */
  destroyed(): boolean;
  /** Its first raster layer: the ground its labels follow */
  ground(): RasterLayer | undefined;
  /** A raster layer of these style layers of its source (restyled ones too), its tiles `size` pixels, draped on the
   * ground (`raster`), not the ground its labels follow */
  drape(layers: StyleLayer[], size: number): RasterLayer;
  /** A message to every worker of its pool */
  broadcast(message: Parameters<BasemapWorkers['broadcast']>[0]): void;
  /** A work asked of the worker of the vector tile `vz/vx/vy` */
  request(vz: number, vx: number, vy: number, work: BasemapWork, signal?: AbortSignal): Promise<BasemapResponse>;
  /** A new key in its workers for a vector layer's style (`vectorStyle`), dropped with it */
  taskKey(): string;
  /** Sends a renderer of these layers to every worker (again under `again`, restyled) */
  renderer(select: (layer: StyleLayer) => boolean, extra: StyleLayer[], again?: string): Promise<Renderer>;
  /** The style's sprites, kept once all of them came */
  loadSprites(sprite: Style['sprite']): Promise<LoadedSprite[]>;
  /** The style's sprites among the map's icons (under `iconPrefix`), added once: the labels' icons, the fills'
   * patterns */
  addSprites(): Promise<void>;
  /** Makes a layer's tiles follow the view, its `requests` aborted when it is destroyed or the layer removed */
  followView(layer: Layer, update: () => Promise<unknown>, requests: TileRequests, moving: () => unknown): void;
  /** Calls `stop` when it is destroyed or the layer removed, once */
  stopWith(layer: Layer, stop: () => void): void;
}

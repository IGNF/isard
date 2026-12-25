/**
 * What the layers of a `VectorTiles` (its extrusions, streets' wind, trees, vectors and labels) use of it: built by
 * the instance for its layers only, its own fields staying private.
 */

import type { TaskAsked, TaskResult } from '../../decoding/tasks.ts';
import type { Layer } from '../../layers/layers.ts';
import type { GeoMap } from '../../map.ts';
import type { Style, StyleLayer } from '../../style/vectorstyle.ts';
import type { LoadedSprite } from '../icons.ts';
import type { TileRequests } from './requests.ts';
import type { LoadedStyle } from './style.ts';

/** The style layers a layer of placed things' tasks share with their source, broadcast to the workers under `key` */
export interface PlacingLayers {
  key: number;
  maxzoom: number;
  layers: StyleLayer[];
}

export interface VectorTilesContext {
  readonly map: GeoMap;
  /** The style once loaded, with its source resolved */
  readonly ready: Promise<LoadedStyle>;
  /** Its layers, removed with it: a layer made is added to them */
  readonly layers: Layer[];
  /** Called when it is destroyed: a layer adds what stops it (its listeners, its timers) */
  readonly cleanup: (() => void)[];
  /** Prefix of the names of its sprites' images among the map's icons */
  readonly iconPrefix: string;
  /** Whether it was destroyed */
  destroyed(): boolean;
  /** A new key for the state the tasks of one of its layers share (a vector layer's style under `'vectors'`), forgotten
   * by the workers when it is destroyed */
  shareKey(task: 'vectors' | 'place'): number;
  /** The state the tasks named `task` of the layer of key `key` share from now on, sent to every worker of its pool */
  share(task: 'vectors' | 'place', key: number, version: number, state: Uint8Array<ArrayBuffer>): void;
  /** A task run on the worker of its source tile (`affinity`: the tile's key, as the engine gives it), counted among
   * what the map is loading; rejects with an `AbortError` once `signal` cancels it */
  run(asked: TaskAsked, signal: AbortSignal, affinity: bigint | undefined): Promise<TaskResult>;
  /** Shares these style layers and their source with the tasks of a layer of placed things */
  placing(select: (layer: StyleLayer) => boolean): Promise<PlacingLayers>;
  /** The style's sprites, kept once all of them came */
  loadSprites(sprite: Style['sprite']): Promise<LoadedSprite[]>;
  /** The style's sprites given to the map's icons (under `iconPrefix`), once: the engine cuts the labels' icons and
   * the fills' patterns from them */
  addSprites(): Promise<void>;
  /** Makes a layer's tiles follow the view, its `requests` aborted when it is destroyed or the layer removed */
  followView(layer: Layer, update: () => Promise<unknown>, requests: TileRequests, moving: () => unknown): void;
  /** Calls `stop` when it is destroyed or the layer removed, once */
  stopWith(layer: Layer, stop: () => void): void;
}

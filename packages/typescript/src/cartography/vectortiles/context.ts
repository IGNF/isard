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

/** The style layers things are placed on and their source, as the workers were told them under `key` */
export interface PlacementLayers {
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
  /** A new key for the state of one of its layers (a vector layer's style under `'vectors'`), which the workers
   * forget when it is destroyed */
  newLayerKey(task: 'vectors' | 'place'): number;
  /** The state the tasks named `task` of the layer of key `key` read from now on, sent to every worker of its pool */
  broadcastLayerState(task: 'vectors' | 'place', key: number, version: number, state: Uint8Array<ArrayBuffer>): void;
  /** A task run on the worker of its source tile (`affinity`: the tile's key, as the engine gives it), counted among
   * what the map is loading; rejects with an `AbortError` once `signal` cancels it */
  runTileTask(asked: TaskAsked, signal: AbortSignal, affinity: bigint | undefined): Promise<TaskResult>;
  /** Tells the workers the style layers `select` keeps and their source, for the tasks placing things on them */
  broadcastPlacementLayers(select: (layer: StyleLayer) => boolean): Promise<PlacementLayers>;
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

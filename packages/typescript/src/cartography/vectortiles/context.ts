/**
 * What the layers of a `VectorTiles` (its extrusions, streets' wind, trees, vectors and labels) use of it: built by
 * the instance for its layers only, its own fields staying private.
 */

import type { TaskAsked, TaskResult } from '../../decoding/tasks.ts';
import type { Layer } from '../../layers/layers.ts';
import type { GeoMap } from '../../map.ts';
import type { StyleLayer } from '../../style/style.ts';
import type { BasemapLabels } from './labels.ts';
import type { EngineStyle } from './style.ts';

/** The style layers things are placed on and their source, as the workers were told them under `key` */
export interface PlacementLayers {
  key: number;
  maxzoom: number;
  layers: StyleLayer[];
}

export interface VectorTilesContext {
  readonly map: GeoMap;
  /** The style once loaded, with its source resolved. Its `engineStyle` is freed once `destroyed`: checked before each
   * use */
  readonly ready: Promise<EngineStyle>;
  /** Its layers, removed with it: a layer made is added to them */
  readonly layers: Set<Layer>;
  /** Its labels: told (`refresh`) when one of its vector layers raises buildings, no longer does, or is removed */
  readonly labels: Set<BasemapLabels>;
  /** Prefix of the names of its sprites' images among the map's icons */
  readonly iconPrefix: string;
  /** Whether it was destroyed */
  destroyed(): boolean;
  /** A new key for the state of one of its layers (a vector layer's style under `'vectors'`), which the workers
   * forget with `forgetLayerKey` or when it is destroyed */
  newLayerKey(task: 'vectors' | 'place'): number;
  /** The layer of this key is gone: the workers let go of its state */
  forgetLayerKey(key: number): void;
  /** The state the tasks named `task` of the layer of key `key` read from now on, sent to every worker of its pool */
  broadcastLayerState(task: 'vectors' | 'place', key: number, version: number, state: Uint8Array<ArrayBuffer>): void;
  /** A task run on the worker of its source tile (`affinity`: the tile's key, as the engine gives it); rejects with an
   * `AbortError` once `signal` cancels it. Its caller counts it among what the map is loading (`GeoMap.track`) from the
   * moment the engine starts it: what it waits for first is loading too */
  runTileTask(asked: TaskAsked, signal: AbortSignal, affinity: bigint | undefined): Promise<TaskResult>;
  /** Tells the workers the style layers `select` keeps and their source, for the tasks placing things on them */
  broadcastPlacementLayers(select: (layer: StyleLayer) => boolean): Promise<PlacementLayers>;
  /** The style's sprites loaded and given to the map's icons (under `iconPrefix`), once: the engine cuts the labels'
   * icons and the fills' patterns from them */
  addSprites(): Promise<void>;
  /** `work` counted among what the map is loading (`GeoMap.track`), until it is done or this is destroyed */
  trackUntilRemoved<T>(work: Promise<T>): Promise<T>;
  /** Calls `stop` when it is destroyed or the layer removed, once */
  stopWith(layer: Layer, stop: () => void): void;
}

/** Public types of the `isard` package: those declared in Rust (`generated/types.ts`), and the two only TypeScript can
 * say, a type over another's fields (`Filled`) and what the page's layers ask of their map (`LayerHost`) */

import type { GeometryKind } from './data/columns.ts';
import type { FeatureFileRead, FeatureFileSource } from './data/files.ts';
import type { QualitySettings } from './generated/map/module.ts';
import type { Engine } from './generated/wasm/isard_webgpu.js';
import type { Layer } from './layers/layers.ts';
import type { Clock } from './map/clock.ts';
import type { FailedSource, SayFailure } from './map/failures.ts';

export type * from './generated/types.ts';
export type { LonLat } from './geodesy/lon-lat.ts';

/** An object of options with every one of them given (a getter's answer, the defaults filled in) */
export type Filled<T> = { [K in keyof T]-?: Exclude<T[K], undefined> };

/** Some of an object's fields, those left out undefined or not given */
export type Optional<T> = { [K in keyof T]?: T[K] | undefined };

/** What a layer handle needs from its map */
export interface LayerHost {
  readonly engine: Engine;
  /** The GPU is lost, or the map destroyed: `engine` does nothing (until the next one is there) */
  readonly lost: boolean;
  requestRender(): void;
  /** Forgets a removed layer */
  detach(layer: Layer): void;
  /** Moves layers, in their present order, under `before` and its companions, or on top */
  moveLayers(layers: readonly Layer[], before: Layer | undefined): void;
  /** A layer created again in the engine (new id): put at the place of its old id, which is removed */
  replaceLayer(layer: Layer, old: number): void;
  /** Resolves once the map is idle (everything in view loaded and drawn) */
  whenIdle(): Promise<void>;
  /** The map's clock: the time the layers that follow it show */
  readonly clock: Clock;
  /** Whether the map draws in the page's frame `now` (`targetFrameRate`): the layers' own animations step in those only */
  frameDue(now: number): boolean;
  /** Runs `run` as the next frame is about to be drawn, once however often it is given until then; at once during an
   * immersive session, whose frames are not the page's */
  beforeNextFrame(run: () => void): void;
  /** Tells that something could not be loaded (`GeoMap.failed`) */
  failed(error: unknown, what?: FailedSource, say?: SayFailure): void;
  /** Work the map waits on before it is idle (`GeoMap.track`) */
  track<T>(work: Promise<T>): Promise<T>;
  /** What its quality draws (`GeoMap.setQuality`) */
  readonly quality: QualitySettings;
  /** A feature layer's file read off the page (`data/files.ts`) */
  readFeatures(file: FeatureFileSource, kind: GeometryKind): Promise<FeatureFileRead>;
}

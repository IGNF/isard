/** What the videos and the photos in the scene share (`map/video.ts`, `map/projected-image.ts`): what the map gives
 * them and asks of them, and the engine's calls for a thing thrown from a camera (a projector) or laid on a quad. */

import type { LonLat } from '../types.ts';
import type { Engine } from '../wasm/isard_webgpu.js';

/** A video or a photo in the scene, given again to a new engine */
export interface InScene {
  /** @internal */
  attach(engine: Engine): void;
  /** @internal Its engine lost (freed by the map): let go of without calling it, attached again to the next */
  drop(): void;
  remove(): void;
}

/** What a video or a photo needs of its map */
export interface SceneHost {
  requestRender(): void;
  /** The relief's altitude at a position (where its tiles are loaded): what a drone's camera looks at */
  elevationAt(lonLat: LonLat): number | undefined;
  /** Forgets a removed video or photo */
  forget(item: InScene): void;
}

/** @internal The engine's calls for a projector or a quad, picked once: its numbers (`add`, `set`), its image, its
 * removal */
export interface SceneTarget {
  readonly engine: Engine;
  readonly quad: boolean;
  add(numbers: Float64Array, opacity: number): number;
  set(id: number, numbers: Float64Array, opacity: number): void;
  image(id: number, image: HTMLVideoElement | ImageBitmap): void;
  remove(id: number): void;
}

/** @internal The engine's calls for a projector (`addProjector`) or, `quad`, a quad (`addQuad`) */
export const sceneTarget = (engine: Engine, quad: boolean): SceneTarget =>
  quad
    ? {
        engine,
        quad,
        add: (numbers, opacity) => engine.addQuad(numbers, opacity),
        set: (id, numbers, opacity) => engine.setQuad(id, numbers, opacity),
        image: (id, image) => engine.setQuadImage(id, image),
        remove: (id) => engine.removeQuad(id),
      }
    : {
        engine,
        quad,
        add: (numbers, opacity) => engine.addProjector(numbers, opacity),
        set: (id, numbers, opacity) => engine.setProjector(id, numbers, opacity),
        image: (id, image) => engine.setProjectorImage(id, image),
        remove: (id) => engine.removeProjector(id),
      };

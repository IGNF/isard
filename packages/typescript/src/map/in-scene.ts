/** What the effects and the followed WFS share (`generated/map/effect.ts`, `map/follow.ts`): what the map gives them
 * and asks of them, given again to a new engine. */

import type { Engine } from '../generated/wasm/isard_webgpu.js';

/** An effect or a followed WFS, given again to a new engine */
export interface InScene {
  /** @internal */
  attach(engine: Engine): void;
  /** @internal Its engine lost (freed by the map): let go of without calling it, attached again to the next */
  drop(): void;
  remove(): void;
}

/** What an effect or a followed WFS needs of its map */
export interface SceneHost {
  requestRender(): void;
  /** Forgets a removed effect or followed WFS */
  forget(item: InScene): void;
}

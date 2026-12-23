/** An effect over the frame (`GeoMap.addEffect`): the page's WGSL drawn over the whole frame once it is drawn, in
 * the order of the effects, given again to a new engine. */

import type { Engine } from '../wasm/isard_webgpu.js';
import type { InScene, SceneHost } from './in-scene.ts';

/** Numbers an effect's WGSL reads (`fx.values`: 12 vec4) */
const VALUES = 48;

/**
 * An effect over the frame, in WGSL. It defines `fn effect(p: vec2<f32>, uv: vec2<f32>) -> vec4<f32>`: the color of
 * device pixel `p` (`uv` from 0 to 1 over the canvas, rows down), with these before it:
 *
 * - `color_at(p: vec2<i32>)`, `color(uv: vec2<f32>)` (filtered): the frame so far, the map's or the effect before's;
 * - `depth_at(p)`: the scene's depth, 0 near to 1 far (1 where nothing solid stands, or without `depth`);
 * - `position_at(p)`: where the scene stands, metres from the view's center (x east, y south, z up), and
 *   `distance_at(p)`: metres from the eye;
 * - `layer_at(p)`, `feature_at(p)`: the layer drawn there (its `id`, 0 for none) and its feature's index (a hit's
 *   `index`, `0xffffffff` for none), with `ids`;
 * - `fx.values`: the page's numbers (`array<vec4<f32>, 12>`), `fx.size`: the canvas in device pixels, the time in
 *   seconds, the pixel ratio; `view`: the frame's view (`view.wgsl`).
 */
export interface EffectOptions {
  wgsl: string;
  /** Its numbers (`fx.values`), 48 at most */
  values?: ArrayLike<number>;
  /** Reads the scene's depth (`depth_at`, `position_at`): the relief and the solid layers (default false) */
  depth?: boolean;
  /** Reads the features' ids (`layer_at`, `feature_at`): the pickable layers drawn once more each frame, as the
   * picking draws them, a fill layer's fills on flat ground among them; not the fills and lines drawn into the
   * ground's pages (a vector layer's, a fill or line layer's over the relief), nor the map's basemap (default false) */
  ids?: boolean;
  /** Its place among the effects, the lower first (default 0; the same, in the order added) */
  order?: number;
}

/** An effect over the frame (`GeoMap.addEffect`) */
export class Effect implements InScene {
  #engine: Engine | undefined;
  #id = -1;
  #values: Float32Array;
  #enabled = true;

  /** @internal */
  constructor(
    private readonly host: SceneHost,
    private readonly options: EffectOptions,
  ) {
    this.#values = Float32Array.from(Array.from(options.values ?? []).slice(0, VALUES));
  }

  /** @internal */
  attach(engine: Engine): void {
    const { wgsl, order = 0, depth = false, ids = false } = this.options;

    this.#engine = engine;
    this.#id = engine.addEffect(wgsl, order, depth, ids);
    engine.setEffectValues(this.#id, this.#values);
    if (!this.#enabled) engine.setEffectEnabled(this.#id, false);
  }

  /** @internal */
  drop(): void {
    this.#engine = undefined;
  }

  /** Whether it is drawn */
  get enabled(): boolean {
    return this.#enabled;
  }

  /** The numbers its WGSL reads (`fx.values`), 48 at most */
  setValues(values: ArrayLike<number>): void {
    this.#values = Float32Array.from(Array.from(values).slice(0, VALUES));
    this.#engine?.setEffectValues(this.#id, this.#values);
    this.host.requestRender();
  }

  /** Shows or hides it */
  setEnabled(enabled: boolean): void {
    this.#enabled = enabled;
    this.#engine?.setEffectEnabled(this.#id, enabled);
    this.host.requestRender();
  }

  remove(): void {
    this.#engine?.removeEffect(this.#id);
    this.#engine = undefined;
    this.host.forget(this);
    this.host.requestRender();
  }
}

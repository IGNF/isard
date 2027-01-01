/** The numbers of an effect over the frame (`generated/map/effect.ts`), as the engine takes them */

import type { Engine } from '../generated/wasm/isard_webgpu.js';

/** Numbers an effect's WGSL reads (`fx.values`: 12 vec4); those after are left out */
const VALUES = 48;

export const sendEffectValues = (engine: Engine, id: number, values: ArrayLike<number>): void => {
  engine.setEffectValues(id, Float32Array.from(values).subarray(0, VALUES));
};

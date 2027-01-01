/** The page's values of a ground layer (`generated/relief/ground.ts`) as the engine takes them: its uniforms and
 * textures (`layers/wgsl-values.ts`, a shader layer's too), its box and its anchor in Mercator */

import type { GroundOptions } from '../generated/relief/ground.ts';
import type { GroundTexture, GroundUniform } from '../generated/types.ts';
import type { Engine } from '../generated/wasm/isard_webgpu.js';
import {
  bytesOf,
  numbersOf,
  regionValues,
  type TextureRegion,
  textureValues,
  uniformTypes,
} from '../layers/wgsl-values.ts';
import { toMercator } from '../util/geo.ts';

/** What a ground layer is made with and keeps: its code, its uniforms' types, its anchor */
export const groundCreation = ({ code, uniforms, anchor }: GroundOptions) => {
  const [anchorX, anchorY] = toMercator(anchor);

  return { code, ...uniformTypes(uniforms, 'ground'), anchorX, anchorY };
};

/** A box in longitudes and latitudes to Mercator min x, min y, max x, max y (y towards the south) */
export const mercatorBox = ([west, south, east, north]: [number, number, number, number]): [
  minX: number,
  minY: number,
  maxX: number,
  maxY: number,
] => [...toMercator([west, north]), ...toMercator([east, south])];

export const sendGroundUniform = (engine: Engine, id: number, name: string, uniform: GroundUniform): void => {
  engine.setGroundUniform(id, name, numbersOf(uniform));
};

export const sendGroundTexture = (engine: Engine, id: number, name: string, t: GroundTexture): void => {
  engine.setGroundTexture(id, name, ...textureValues(t));
};

export const updateGroundTexture = (
  engine: Engine,
  id: number,
  name: string,
  data: ArrayBufferView,
  region: TextureRegion,
): void => {
  engine.updateGroundTexture(id, name, ...regionValues(region), bytesOf(data));
};

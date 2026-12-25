/** The page's values of a ground layer (`relief/ground.api.ts`) as the engine takes them: its uniforms and textures (a
 * shader layer's too), its box and its anchor in Mercator */

import type { GroundTexture, GroundUniform } from '../types.api.ts';
import { toMercator } from '../util/geo.ts';
import type { Engine } from '../wasm/isard_webgpu.js';
import type { GroundOptions } from './ground.api.ts';

/** The WGSL type of a uniform given by its numbers, by how many they are */
const TYPES: Record<number, string> = { 1: 'f32', 2: 'vec2f', 3: 'vec3f', 4: 'vec4f', 9: 'mat3x3f', 16: 'mat4x4f' };

/** A uniform's numbers */
export const numbersOf = (uniform: GroundUniform): Float64Array =>
  Float64Array.from([typeof uniform === 'object' && 'value' in uniform ? uniform.value : uniform].flat());

/** A uniform's WGSL type: the one given with its value, else read from how many numbers it holds */
export const typeOf = (uniform: GroundUniform): string => {
  if (typeof uniform === 'object' && 'type' in uniform) return uniform.type;

  const { length } = numbersOf(uniform);
  const type = TYPES[length];

  if (!type) throw new Error(`isard: a ground uniform of ${length} numbers needs its type`);

  return type;
};

/** The names of the uniforms declared and their types */
export const uniformTypes = (uniforms: Record<string, GroundUniform> = {}): { names: string[]; types: string[] } => ({
  names: Object.keys(uniforms),
  types: Object.values(uniforms).map(typeOf),
});

/** The bytes of a typed array */
export const bytesOf = (data: ArrayBufferView): Uint8Array =>
  new Uint8Array(data.buffer, data.byteOffset, data.byteLength);

/** What a ground layer is made with and keeps: its code, its uniforms' types, its anchor */
export const groundCreation = ({ code, uniforms, anchor }: GroundOptions) => {
  const [anchorX, anchorY] = toMercator(anchor);

  return { code, ...uniformTypes(uniforms), anchorX, anchorY };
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
  engine.setGroundTexture(id, name, t.format, t.width, t.height, t.depth ?? 0, t.data && bytesOf(t.data));
};

export const updateGroundTexture = (
  engine: Engine,
  id: number,
  name: string,
  data: ArrayBufferView,
  { x = 0, y = 0, layer = 0, width, height }: { x?: number; y?: number; layer?: number; width: number; height: number },
): void => {
  engine.updateGroundTexture(id, name, x, y, layer, width, height, bytesOf(data));
};

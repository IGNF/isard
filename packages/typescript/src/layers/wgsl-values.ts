/** The values a page gives the WGSL code of a layer it writes (a ground layer's, `relief/ground.ts`; a shader layer's,
 * `layers/shader.ts`) as the engine takes them: its uniforms' numbers and types, its textures and their regions */

import type { GroundTexture, GroundUniform } from '../generated/types.ts';

/** Which layer a value is given to, as an error names it */
export type WgslLayer = 'ground' | 'shader';

/** The WGSL type of a uniform given by its numbers, by how many they are */
const TYPES: Record<number, string> = { 1: 'f32', 2: 'vec2f', 3: 'vec3f', 4: 'vec4f', 9: 'mat3x3f', 16: 'mat4x4f' };

/** A uniform's numbers */
export const numbersOf = (uniform: GroundUniform): Float64Array =>
  Float64Array.from([typeof uniform === 'object' && 'value' in uniform ? uniform.value : uniform].flat());

/** A uniform's WGSL type: the one given with its value, else read from how many numbers it holds */
export const typeOf = (uniform: GroundUniform, layer: WgslLayer): string => {
  if (typeof uniform === 'object' && 'type' in uniform) return uniform.type;

  const { length } = numbersOf(uniform);
  const type = TYPES[length];

  if (!type) throw new Error(`isard: a ${layer} layer's uniform of ${length} numbers needs its type`);

  return type;
};

/** The names of the uniforms declared for a layer and their types */
export const uniformTypes = (
  uniforms: Record<string, GroundUniform> = {},
  layer: WgslLayer,
): { names: string[]; types: string[] } => ({
  names: Object.keys(uniforms),
  types: Object.values(uniforms).map((uniform) => typeOf(uniform, layer)),
});

/** The bytes of a typed array */
export const bytesOf = (data: ArrayBufferView): Uint8Array =>
  new Uint8Array(data.buffer, data.byteOffset, data.byteLength);

/** A texture as the engine's call declaring it takes it: its format, its size (no depth: 0), its bytes if it has some */
export const textureValues = (
  texture: GroundTexture,
): [format: string, width: number, height: number, depth: number, data: Uint8Array | undefined] => [
  texture.format,
  texture.width,
  texture.height,
  texture.depth ?? 0,
  texture.data && bytesOf(texture.data),
];

/** The part of a texture new bytes replace: from its corner (the texture's own when left out) in one of its layers
 * (the first when left out) */
export interface TextureRegion {
  x?: number;
  y?: number;
  layer?: number;
  width: number;
  height: number;
}

/** A region as the engine's call updating a texture takes it */
export const regionValues = ({
  x = 0,
  y = 0,
  layer = 0,
  width,
  height,
}: TextureRegion): [x: number, y: number, layer: number, width: number, height: number] => [x, y, layer, width, height];

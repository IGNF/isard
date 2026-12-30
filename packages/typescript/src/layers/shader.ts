/** The page's values of a shader layer (`generated/layers/shader.ts`) as the engine takes them */

import type { ShaderLayerOptions } from '../generated/layers/shader.ts';
import type { GroundTexture, GroundUniform, ShaderAttribute } from '../generated/types.ts';
import type { Engine } from '../generated/wasm/isard_webgpu.js';
import type { LonLat } from '../types.ts';
import { bytesOf, numbersOf, regionValues, type TextureRegion, textureValues, uniformTypes } from './wgsl-values.ts';

/** What a shader layer is made with and keeps: its code, its uniforms' types, how it is drawn */
export const shaderCreation = ({ code, uniforms, topology, blend = 'alpha', ...options }: ShaderLayerOptions) => ({
  code,
  ...uniformTypes(uniforms, 'shader'),
  topologyName: topology ?? 'triangles',
  blendName: blend,
  solid: options.solid ?? blend === 'opaque',
  cull: options.cull ?? false,
  pickable: options.pickable ?? false,
});

export const shaderAnchor = ([lon, lat]: LonLat, altitude: number): [lon: number, lat: number, altitude: number] => [
  lon,
  lat,
  altitude,
];

export const sendAttribute = (
  engine: Engine,
  id: number,
  name: string,
  { data, size, instanced = false }: ShaderAttribute,
): void => {
  engine.setShaderAttribute(id, name, data instanceof Float32Array ? data : Float32Array.from(data), size, instanced);
};

export const sendIndices = (engine: Engine, id: number, indices: ArrayLike<number> | undefined): void => {
  engine.setShaderIndices(id, indices && Uint32Array.from(indices));
};

export const sendCounts = (
  engine: Engine,
  id: number,
  { vertices, instances }: { vertices?: number | undefined; instances?: number | undefined },
): void => {
  engine.setShaderCounts(id, vertices, instances);
};

export const sendShaderUniform = (engine: Engine, id: number, name: string, uniform: GroundUniform): void => {
  engine.setShaderUniform(id, name, numbersOf(uniform));
};

export const sendShaderTexture = (engine: Engine, id: number, name: string, t: GroundTexture): void => {
  engine.setShaderTexture(id, name, ...textureValues(t));
};

export const updateShaderTexture = (
  engine: Engine,
  id: number,
  name: string,
  data: ArrayBufferView,
  region: TextureRegion,
): void => {
  engine.updateShaderTexture(id, name, ...regionValues(region), bytesOf(data));
};

/** The page's values of a shader layer (`layers/shader.api.ts`) as the engine takes them */

import { bytesOf, numbersOf, uniformTypes } from '../relief/ground.ts';
import type { GroundTexture, GroundUniform, ShaderAttribute } from '../types.api.ts';
import type { LonLat } from '../types.ts';
import type { Engine } from '../wasm/isard_webgpu.js';
import type { ShaderLayerOptions } from './shader.api.ts';

/** What a shader layer is made with and keeps: its code, its uniforms' types, how it is drawn */
export const shaderCreation = ({ code, uniforms, topology, blend = 'alpha', ...options }: ShaderLayerOptions) => ({
  code,
  ...uniformTypes(uniforms),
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
  engine.setShaderTexture(id, name, t.format, t.width, t.height, t.depth ?? 0, t.data && bytesOf(t.data));
};

export const updateShaderTexture = (
  engine: Engine,
  id: number,
  name: string,
  data: ArrayBufferView,
  { x = 0, y = 0, layer = 0, width, height }: { x?: number; y?: number; layer?: number; width: number; height: number },
): void => {
  engine.updateShaderTexture(id, name, x, y, layer, width, height, bytesOf(data));
};

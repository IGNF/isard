/**
 * The layers a map's description names whose classes are still written by hand (`relief/ground.ts`,
 * `layers/shader.ts`: the custom layers, L17; `city/trees.ts`): their descriptions, how the map adds them, the keys
 * their `setStyle` and their own setters take, and those setters called. The declared layers' are generated
 * (`map/layer-descriptions.api.ts`); these go there once their classes are declared in Rust.
 */

import type { ModelLayer } from '../city/models.api.ts';
import type { TreeOptions } from '../city/trees.ts';
import type { Layer } from '../layers/layers.ts';
import type { ShaderLayer, ShaderLayerOptions } from '../layers/shader.ts';
import type { GeoMap } from '../map.ts';
import type { GroundLayer, GroundOptions } from '../relief/ground.ts';

/** The hand-written layers by their type and the options of their `add…` method */
export type HandWrittenLayerSpec<P = Record<string, unknown>> =
  | ({ type: 'ground' } & GroundOptions)
  | ({ type: 'shader' } & ShaderLayerOptions)
  | ({ type: 'trees' } & TreeOptions<P>);

/** Their handles by type */
export interface HandWrittenLayerHandles {
  ground: GroundLayer;
  shader: ShaderLayer;
  trees: ModelLayer;
}

type HandWrittenType = HandWrittenLayerSpec['type'];

/** @internal The keys their `setStyle` takes: none */
export const HAND_WRITTEN_STYLE_KEYS: Record<HandWrittenType, ReadonlySet<string>> = {
  ground: new Set(),
  shader: new Set(),
  trees: new Set(),
};

/** @internal The keys they take by a setter of their own (`setHandWritten`) */
export const HAND_WRITTEN_OWN_KEYS: Partial<Record<string, ReadonlySet<string>>> = {
  ground: new Set(['uniforms', 'textures']),
  shader: new Set(['uniforms', 'textures', 'attributes', 'indices', 'vertices', 'instances', 'anchor', 'altitude']),
};

/** @internal Adds a hand-written layer by its description; an unknown type throws */
export const addHandWritten = <P = Record<string, unknown>>(map: GeoMap, spec: HandWrittenLayerSpec<P>): Layer => {
  switch (spec.type) {
    case 'ground':
      return map.addGround(spec);
    case 'shader':
      return map.addShaderLayer(spec);
    case 'trees':
      return map.addTrees<P>(spec);
    default: {
      // Only from an application's configuration, untyped: the cases above and the generated ones cover every type
      const { type }: { type?: unknown } = spec;

      throw new Error(`isard: no layer of type ${String(type)}`);
    }
  }
};

/** Calls a setter of the layer, if its class has it */
const set = (layer: Layer, setter: string, ...args: unknown[]): void => {
  const method: unknown = Reflect.get(layer, setter);

  if (typeof method === 'function') method.apply(layer, args);
};

/** Each entry of a dictionary given to its setter (`setUniform(name, value)`) */
const setEach = (layer: Layer, setter: string, entries: unknown): void => {
  Object.entries(entries ?? {}).forEach(([name, value]) => {
    set(layer, setter, name, value);
  });
};

/** @internal The changed keys of a hand-written layer (`own`) given to its setters, with the description's other
 * values they take (`spec`) */
export const setHandWritten = (layer: Layer, spec: Map<string, unknown>, own: Record<string, unknown>): void => {
  if ('uniforms' in own) setEach(layer, 'setUniform', own.uniforms);
  if ('textures' in own) setEach(layer, 'setTexture', own.textures);
  if ('attributes' in own) setEach(layer, 'setAttribute', own.attributes);
  if ('indices' in own) set(layer, 'setIndices', own.indices);
  if ('vertices' in own || 'instances' in own) {
    set(layer, 'setCounts', { vertices: spec.get('vertices'), instances: spec.get('instances') });
  }
  if ('anchor' in own || 'altitude' in own) set(layer, 'setAnchor', spec.get('anchor'), spec.get('altitude'));
};

/**
 * The layer a map's description names whose options are still written by hand (`city/trees.ts`): its description, how the
 * map adds it, the keys its `setStyle` takes. The declared layers' are generated
 * (`generated/map/layer-descriptions.ts`).
 */

import type { ModelLayer } from '../generated/city/models.ts';
import type { TreeOptions } from '../generated/types.ts';
import type { Layer } from '../layers/layers.ts';
import type { GeoMap } from '../map.ts';

/** The hand-written layers by their type and the options of their `add…` method */
export type HandWrittenLayerSpec<P = Record<string, unknown>> = { type: 'trees' } & TreeOptions<P>;

/** Their handles by type */
export interface HandWrittenLayerHandles {
  trees: ModelLayer;
}

/** @internal The keys their `setStyle` takes: none */
export const HAND_WRITTEN_STYLE_KEYS: Record<HandWrittenLayerSpec['type'], ReadonlySet<string>> = {
  trees: new Set(),
};

/** @internal Adds a hand-written layer by its description; an unknown type throws */
export const addHandWritten = <P = Record<string, unknown>>(map: GeoMap, spec: HandWrittenLayerSpec<P>): Layer => {
  // Only from an application's configuration, untyped: the generated cases and this one cover every type
  const { type }: { type?: unknown } = spec;

  if (type !== 'trees') throw new Error(`isard: no layer of type ${String(type)}`);

  return map.addTrees<P>(spec);
};

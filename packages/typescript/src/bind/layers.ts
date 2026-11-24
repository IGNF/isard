/**
 * What a framework's binding (isard/react, isard/vue) does when the description of a layer changes: the least the
 * layer needs (its data, its style, its instances), or a new layer in its place when what changed is set at creation
 * (its URL, its grid, its nodes). Free of any framework.
 */

import { FEATURE_LAYER_KEYS } from '../data/features.api.ts';
import type { Layer } from '../layers/layers.ts';
import type { GeoMap, LayerSpec } from '../map.ts';

/** A layer as a binding describes it: the options of `map.add`, and the values of its features or nodes
 * (`setValues`: what colors them by a ramp) */
export type BoundLayerSpec<P = Record<string, unknown>> = LayerSpec<P> & { values?: Float32Array };

/** The declared feature layers' keys of one kind (`data/features.api.ts`), as the tables below hold them */
const declared = <K extends 'style' | 'creation' | 'own'>(key: K) =>
  Object.fromEntries(
    Object.entries(FEATURE_LAYER_KEYS).map(([type, keys]) => [
      type,
      key === 'style' ? keys.style : new Set<string>(key === 'creation' ? keys.creation : keys.own),
    ]),
  ) as Record<keyof typeof FEATURE_LAYER_KEYS, K extends 'style' ? 'all' : ReadonlySet<string>>;

/** The keys `setStyle` takes, by layer type; `'all'`: every key but the data (the feature layers) */
const STYLE_KEYS: Record<LayerSpec['type'], 'all' | ReadonlySet<string>> = {
  ...declared('style'),
  volumes: 'all',
  symbols: 'all',
  extrusions: 'all',
  raster: new Set(['opacity', 'saturation']),
  network: new Set(['width', 'max', 'contour', 'opacity', 'halo', 'haloOpacity', 'ramp', 'unreachedColor', 'fade']),
  tiles3d: new Set(['maxScreenSpaceError', 'opacity', 'pointSize', 'color', 'featureColor', 'time']),
  pointcloud: new Set([
    'colorBy',
    'pointSize',
    'maxPointSize',
    'sizeMode',
    'shape',
    'edl',
    'classifications',
    'elevationRange',
    'elevationRamp',
    'intensityRange',
    'maxScreenSpaceError',
    'pointBudget',
  ]),
  models: new Set(),
  trees: new Set(),
  splats: new Set(),
  ground: new Set(),
  shader: new Set(),
  flow: new Set(['colors', 'width', 'opacity', 'height', 'speed', 'density']),
};

/** Keys a layer takes at its creation only, by layer type: a change makes it anew (whatever its style keys say) */
const CREATION_KEYS: Partial<Record<LayerSpec['type'], ReadonlySet<string>>> = declared('creation');

/** Keys a layer takes by a method of its own, by layer type */
const OWN_SETTERS: Partial<Record<LayerSpec['type'], ReadonlySet<string>>> = {
  ...declared('own'),
  symbols: new Set(['data', 'filter']),
  extrusions: new Set(['data', 'filter', 'values', 'drape']),
  raster: new Set(['mask']),
  network: new Set(['costs', 'edgeWidths', 'values']),
  tiles3d: new Set(['facades', 'drape']),
  models: new Set(['instances', 'altitudeReference', 'drape', 'animation']),
  ground: new Set(['uniforms', 'textures']),
  shader: new Set(['uniforms', 'textures', 'attributes', 'indices', 'vertices', 'instances', 'anchor', 'altitude']),
  flow: new Set(['field', 'fields', 'time', 'playing']),
};

/** The keys of a description and their values */
const fields = (spec: BoundLayerSpec): Map<string, unknown> => new Map(Object.entries(spec));

/** What to do with a layer whose description went from `prev` to `next` */
export type LayerChange =
  | { rebuild: true }
  | {
      rebuild: false;
      /** The keys changed, with their new values */
      style: Record<string, unknown>;
      own: Record<string, unknown>;
    };

/**
 * The change from one description to the next, or `undefined` when nothing changed. Values are compared by identity
 * (`same`): data, functions and arrays given anew at each render are changes (keep them in a memo); `map.setSpec`
 * compares JSON by value
 */
export const layerChange = (
  prev: BoundLayerSpec,
  next: BoundLayerSpec,
  same: (a: unknown, b: unknown) => boolean = Object.is,
): LayerChange | undefined => {
  if (prev.type !== next.type) return { rebuild: true };

  const before = fields(prev);
  const after = fields(next);
  const styleKeys = STYLE_KEYS[next.type];
  const own = OWN_SETTERS[next.type];
  const change: Extract<LayerChange, { rebuild: false }> = { rebuild: false, style: {}, own: {} };
  const keys = [...new Set([...before.keys(), ...after.keys()])].filter(
    (key) => key !== 'type' && !same(before.get(key), after.get(key)),
  );

  if (keys.length === 0) return undefined;

  const creation = CREATION_KEYS[next.type];
  const isStyle = (key: string) =>
    key !== 'before' && !creation?.has(key) && (styleKeys === 'all' || styleKeys.has(key));

  // A style or setting taken away: the layer goes back to its defaults, as made anew
  if (keys.some((key) => !after.has(key) || !(own?.has(key) || isStyle(key)))) return { rebuild: true };
  keys.forEach((key) => {
    if (own?.has(key)) change.own[key] = after.get(key);
    else change.style[key] = after.get(key);
  });

  return change;
};

/** The methods a change calls on a layer, those of its type */
type Setter =
  | 'setStyle'
  | 'setFacades'
  | 'setDrape'
  | 'setMask'
  | 'setAnimation'
  | 'setData'
  | 'setFilter'
  | 'setValues'
  | 'setCosts'
  | 'setEdgeWidths'
  | 'setInstances'
  | 'setUniform'
  | 'setTexture'
  | 'setAttribute'
  | 'setIndices'
  | 'setCounts'
  | 'setAnchor'
  | 'setField'
  | 'setFields'
  | 'setTime'
  | 'setPlaying';

/** Calls a setter of the layer, if its type has it */
const set = (layer: Layer, setter: Setter, ...args: unknown[]): void => {
  const method: unknown = Reflect.get(layer, setter);

  if (typeof method === 'function') method.apply(layer, args);
};

/** Applies a change that keeps the layer (`rebuild: false`) */
export const applyLayerChange = (
  layer: Layer,
  next: BoundLayerSpec,
  change: Extract<LayerChange, { rebuild: false }>,
): void => {
  const spec = fields(next);
  const own = change.own;

  if ('data' in own) set(layer, 'setData', own.data);
  if ('filter' in own) set(layer, 'setFilter', own.filter);
  if ('values' in own) set(layer, 'setValues', own.values);
  if ('field' in own) set(layer, 'setField', own.field);
  if ('fields' in own) set(layer, 'setFields', own.fields, spec.get('time'));
  else if ('time' in own) set(layer, 'setTime', own.time);
  if ('playing' in own) set(layer, 'setPlaying', own.playing ?? true);
  if ('costs' in own) set(layer, 'setCosts', own.costs);
  if ('edgeWidths' in own) set(layer, 'setEdgeWidths', own.edgeWidths);
  if ('instances' in own || 'altitudeReference' in own) {
    set(layer, 'setInstances', spec.get('instances'), spec.get('altitudeReference'));
  }
  if ('uniforms' in own) {
    Object.entries(own.uniforms ?? {}).forEach(([name, value]) => {
      set(layer, 'setUniform', name, value);
    });
  }
  if ('textures' in own) {
    Object.entries(own.textures ?? {}).forEach(([name, texture]) => {
      set(layer, 'setTexture', name, texture);
    });
  }
  if ('attributes' in own) {
    Object.entries(own.attributes ?? {}).forEach(([name, attribute]) => {
      set(layer, 'setAttribute', name, attribute);
    });
  }
  if ('indices' in own) set(layer, 'setIndices', own.indices);
  if ('vertices' in own || 'instances' in own) {
    set(layer, 'setCounts', { vertices: spec.get('vertices'), instances: spec.get('instances') });
  }
  if ('anchor' in own || 'altitude' in own) set(layer, 'setAnchor', spec.get('anchor'), spec.get('altitude'));
  if ('facades' in own) set(layer, 'setFacades', own.facades ?? false);
  if ('drape' in own) set(layer, 'setDrape', own.drape);
  if ('mask' in own) set(layer, 'setMask', own.mask);
  if ('animation' in own) set(layer, 'setAnimation', own.animation);
  if (Object.keys(change.style).length > 0) set(layer, 'setStyle', change.style);
};

/** Adds a layer from its description, its values set */
export const addBoundLayer = (map: GeoMap, { values, ...spec }: BoundLayerSpec): Layer => {
  const layer = map.add(spec as LayerSpec);

  if (values) set(layer, 'setValues', values);

  return layer;
};

/** A layer made anew from its description in the place of `old`, its values set */
export const rebuildBoundLayer = (map: GeoMap, old: Layer, { values, ...spec }: BoundLayerSpec): Layer => {
  const layer = map.rebuildLayer(old, spec as LayerSpec);

  if (values) set(layer, 'setValues', values);

  return layer;
};

/**
 * The layers of a binding in their declared order: `order` (default 0) from the bottom up, layers of the same order by
 * their `rank` (where they were declared: a component's taken when it first renders, before its layer may wait for
 * something, its tiles or its data), else by the time they came. A layer added or made anew is moved under the first
 * layer above it
 */
export class LayerOrder {
  private readonly entries: { layer: Layer; order: number; seq: number }[] = [];
  private seq = 0;

  /** The next rank: a component's place among the others, taken as React renders them in their declared order */
  rank(): number {
    this.seq += 1;

    return this.seq;
  }

  /** Places a new layer (at its `rank`, else after every other), or a layer made anew in place of `old` */
  place(layer: Layer, order: number, { old, rank }: { old?: Layer | undefined; rank?: number | undefined } = {}): void {
    const index = old ? this.entries.findIndex((e) => e.layer === old) : -1;
    const entry = index >= 0 ? this.entries[index] : undefined;

    if (entry) {
      entry.layer = layer;
      entry.order = order;
    } else {
      this.entries.push({ layer, order, seq: rank ?? this.rank() });
    }
    this.entries.sort((a, b) => a.order - b.order || a.seq - b.seq);

    const at = this.entries.findIndex((e) => e.layer === layer);
    const above = this.entries[at + 1]?.layer;

    if (above) layer.moveBefore(above);
  }

  /** Forgets a layer removed */
  remove(layer: Layer): void {
    const index = this.entries.findIndex((e) => e.layer === layer);

    if (index >= 0) this.entries.splice(index, 1);
  }
}

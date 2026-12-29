/**
 * What a framework's binding (isard/react) does when the description of a layer changes: the least the
 * layer needs (its data, its style, its instances), or a new layer in its place when what changed is set at creation
 * (its URL, its grid, its nodes). Free of any framework.
 */

import type { Layer } from '../layers/layers.ts';
import { LAYER_CREATION_KEYS, LAYER_OWN_SETTERS, LAYER_STYLE_KEYS } from '../map/layer-descriptions.api.ts';
import type { GeoMap, LayerSpec } from '../map.ts';

/** A layer as a binding describes it: the options of `map.add`, and the values of its features or nodes
 * (`setValues`: what colors them by a ramp) */
export type BoundLayerSpec<P = Record<string, unknown>> = LayerSpec<P> & { values?: Float32Array };

/** Whether a layer of a type takes a key by a setter of its own */
const isOwn = (type: LayerSpec['type'], key: string): boolean => LAYER_OWN_SETTERS[type]?.[key] !== undefined;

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
  const styleKeys = LAYER_STYLE_KEYS[next.type];
  const change: Extract<LayerChange, { rebuild: false }> = { rebuild: false, style: {}, own: {} };
  const keys = [...new Set([...before.keys(), ...after.keys()])].filter(
    (key) => key !== 'type' && !same(before.get(key), after.get(key)),
  );

  if (keys.length === 0) return undefined;

  const creation = LAYER_CREATION_KEYS[next.type];
  const isStyle = (key: string) =>
    key !== 'before' && !creation?.has(key) && (styleKeys === 'all' || styleKeys.has(key));

  // A style or setting taken away: the layer goes back to its defaults, as made anew
  if (keys.some((key) => !after.has(key) || !(isOwn(next.type, key) || isStyle(key)))) return { rebuild: true };
  keys.forEach((key) => {
    if (isOwn(next.type, key)) change.own[key] = after.get(key);
    else change.style[key] = after.get(key);
  });

  return change;
};

/** Calls a setter of the layer, if its class has it */
const set = (layer: Layer, setter: string, ...args: unknown[]): void => {
  const method: unknown = Reflect.get(layer, setter);

  if (typeof method === 'function') method.apply(layer, args);
};

/** Applies a change that keeps the layer (`rebuild: false`): each key by its setter (a value given undefined by the
 * setter's fallback, a dictionary entry by entry, the keys one setter takes together in one call), then the style */
export const applyLayerChange = (
  layer: Layer,
  next: BoundLayerSpec,
  change: Extract<LayerChange, { rebuild: false }>,
): void => {
  const setters = LAYER_OWN_SETTERS[next.type] ?? {};

  /** The setters taking several keys, called already */
  const together = new Set<string>();

  Object.entries(change.own).forEach(([key, value]) => {
    const own = setters[key];

    if (!own) return;
    if ('each' in own) {
      Object.entries(value ?? {}).forEach(([name, entry]) => {
        set(layer, own.each, name, entry);
      });
    } else if ('given' in own) {
      if (together.has(own.setter)) return;
      together.add(own.setter);
      set(layer, own.setter, ...own.given({ ...next }));
    } else set(layer, own[0], value ?? own[1]);
  });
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
 * something, its tiles or its data), else by the time they came. A layer added, made anew or given another `order` is
 * moved under the first layer above it; one raised over all the others goes right over the highest of them
 */
export class LayerOrder {
  private readonly entries: { layer: Layer; order: number; seq: number }[] = [];
  private seq = 0;

  /** The next rank: a component's place among the others, taken as React renders them in their declared order */
  rank(): number {
    this.seq += 1;

    return this.seq;
  }

  /** Places a new layer (at its `rank`, else after every other), a layer made anew in place of `old`, or a layer whose
   * `order` changed (`old` is then the layer itself) */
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

    if (above) {
      layer.moveBefore(above);

      return;
    }

    const below = this.entries[at - 1]?.layer;

    // A new layer is on top already, and so is one that was the highest
    if (!entry || !below || at === index) return;
    // Raised over the others: under the highest of them, which then goes under it. `moveBefore(undefined)` would put it
    // over the labels of a vector basemap too
    layer.moveBefore(below);
    below.moveBefore(layer);
  }

  /** Forgets a layer removed */
  remove(layer: Layer): void {
    const index = this.entries.findIndex((e) => e.layer === layer);

    if (index >= 0) this.entries.splice(index, 1);
  }
}

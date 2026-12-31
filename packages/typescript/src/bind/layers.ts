/**
 * What a framework's binding (isard/react) and `map.setSpec` do when the description of a layer changes: the least the
 * layer needs (its data, its style, its instances), or a new layer in its place when what changed is set at creation
 * (its URL, its grid, its nodes). Free of any framework.
 */

import { LAYER_CREATION_KEYS, LAYER_OWN_SETTERS, LAYER_STYLE_KEYS } from '../generated/map/layer-descriptions.ts';
import type { Layer } from '../layers/layers.ts';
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

/** The keys of a description a layer refused, each with its error */
export type Refusals = ReadonlyMap<string, unknown>;

/** Applies a change that keeps the layer (`rebuild: false`): each key by its setter (a value given undefined by the
 * setter's fallback, a dictionary entry by entry, the keys one setter takes together in one call), then the style. What
 * the layer refuses stops nothing of the rest, and is returned with the description it follows from then on */
export const applyLayerChange = (
  layer: Layer,
  prev: BoundLayerSpec,
  next: BoundLayerSpec,
  change: Extract<LayerChange, { rebuild: false }>,
): { refusals: Refusals; followed: BoundLayerSpec } => {
  const setters = LAYER_OWN_SETTERS[next.type] ?? {};
  const refusals = new Map<string, unknown>();
  /** The entries taken of each dictionary */
  const entries = new Map<string, Record<string, unknown>>();
  /** The calls refused before the style was given: data may be refused for the style it replaces with it */
  const again: { keys: readonly string[]; call: () => void }[] = [];
  const attempt = (keys: readonly string[], setter: string, ...args: unknown[]): void => {
    try {
      set(layer, setter, ...args);
    } catch (error) {
      again.push({ keys, call: () => attempt(keys, setter, ...args) });
      keys.forEach((key) => {
        refusals.set(key, error);
      });
    }
  };
  /** The keys changed that one setter takes together */
  const together = (setter: string): string[] =>
    Object.keys(change.own).filter((key) => {
      const own = setters[key];

      return own && 'given' in own && own.setter === setter;
    });

  Object.entries(change.own).forEach(([key, value]) => {
    const own = setters[key];

    if (!own) return;
    if ('each' in own) {
      const taken: Record<string, unknown> = {};

      entries.set(key, taken);
      Object.entries(value ?? {}).forEach(([name, entry]) => {
        try {
          set(layer, own.each, name, entry);
          taken[name] = entry;
        } catch (error) {
          refusals.set(key, error);
        }
      });
    } else if ('given' in own) {
      const keys = together(own.setter);

      if (keys[0] === key) attempt(keys, own.setter, ...own.given({ ...next }));
    } else attempt([key], own[0], value ?? own[1]);
  });

  const refused = [...again];

  applyStyle(layer, change.style).forEach((error, key) => {
    refusals.set(key, error);
  });
  if (Object.keys(change.style).length > 0) {
    refused.forEach(({ keys, call }) => {
      keys.forEach((key) => {
        refusals.delete(key);
      });
      call();
    });
  }

  const followed = describedWithout(refusals.keys(), prev, next);

  // Of a dictionary refused in part, the layer has the entries it took
  entries.forEach((taken, key) => {
    if (refusals.has(key)) Reflect.set(followed, key, { ...(Reflect.get(prev, key) ?? {}), ...taken });
  });

  return { refusals, followed };
};

/** Gives a layer the keys changed of its style, in one call, or one at a time when that is refused: returns the ones
 * refused */
const applyStyle = (layer: Layer, style: Record<string, unknown>): Refusals => {
  const refusals = new Map<string, unknown>();
  const keys = Object.entries(style);

  if (keys.length > 1) {
    try {
      set(layer, 'setStyle', style);

      return refusals;
    } catch {
      // Given one at a time below, which tells the ones refused
    }
  }
  keys.forEach(([key, value]) => {
    try {
      set(layer, 'setStyle', { [key]: value });
    } catch (error) {
      refusals.set(key, error);
    }
  });

  return refusals;
};

/** The description `next` with the keys `refused` as they are in `prev`: what a layer that followed `prev` follows once
 * given the rest of `next` */
export const describedWithout = (
  refused: Iterable<string>,
  prev: BoundLayerSpec,
  next: BoundLayerSpec,
): BoundLayerSpec => {
  const followed = { ...next };

  [...refused].forEach((key) => {
    if (key in prev) Reflect.set(followed, key, Reflect.get(prev, key));
    else Reflect.deleteProperty(followed, key);
  });

  return followed;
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
 * something, its tiles or its data), else by the time they came. Only the layer placed
 * moves, and only if it is not between those around it (`arrangeLayer`)
 */
export class LayerOrder {
  private readonly entries: { layer: Layer; order: number; seq: number }[] = [];
  private seq = 0;

  constructor(private readonly map: Pick<GeoMap, 'arrangeLayer'>) {}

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

    this.map.arrangeLayer(layer, { below: this.entries[at - 1]?.layer, above: this.entries[at + 1]?.layer });
  }

  /** Forgets a layer removed */
  remove(layer: Layer): void {
    const index = this.entries.findIndex((e) => e.layer === layer);

    if (index >= 0) this.entries.splice(index, 1);
  }
}

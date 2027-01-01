/** What the components of a map share: the map, the order of their layers, the swipe
 * around; the hooks */

import { createContext, useContext, useEffect, useRef, useState } from 'react';
import type { LayerOrder } from '../bind/layers.ts';
import type { VectorTiles } from '../cartography/vectortiles.ts';
import type { Layer as LayerHandle } from '../layers/layers.ts';
import type { FailedSource } from '../map/failures.ts';
import type { GeoMap } from '../map.ts';
import type { MapEvents } from '../types.ts';

export interface Binding {
  map: GeoMap;
  order: LayerOrder;
}

export const MapContext = createContext<Binding | undefined>(undefined);

/** The layers of a `<Swipe>` around, its `<Layer>` children joining it; `other`: the group of its `<SwipeOther>` */
export interface SwipeGroup {
  set(layer: LayerHandle): void;
  unset(layer: LayerHandle): void;
  other?: SwipeGroup;
}

export const SwipeContext = createContext<SwipeGroup | undefined>(undefined);

/** The vector tiles of the `<VectorTiles>` around, once the map is there */
export const VectorTilesContext = createContext<VectorTiles | undefined>(undefined);

/** A component's rank among the layers of the components (`LayerOrder.rank`): taken at its first render, in the
 * declared order, kept after */
export const useRank = (): number | undefined => {
  const binding = useContext(MapContext);
  const [rank] = useState(() => binding?.order.rank());

  return rank;
};

/** The map of the `<IsardMap>` around, once created (undefined before) */
export const useMap = (): GeoMap | undefined => useContext(MapContext)?.map;

/** Listens to an event of the map around while the component is mounted; the listener may change at each render */
export const useMapEvent = <K extends keyof MapEvents>(type: K, listener: (event: MapEvents[K]) => void): void => {
  const map = useMap();
  const latest = useRef(listener);

  latest.current = listener;
  // Listening while mounted, to the listener of the last render; stops when unmounted or the map changes
  useEffect(() => map?.on(type, (event) => latest.current(event)), [map, type]);
};

/**
 * Calls `callback` after each `type` event of the map around (`'render'` by default: an overlay of your own over each
 * frame; `'idle'`: once what is in view is loaded), and at once whenever it changes (its function from a `useCallback`
 * of what it shows), the camera still
 */
export const useMapRedraw = (callback: () => void, type: keyof MapEvents = 'render'): void => {
  const map = useMap();

  useMapEvent(type, callback);
  useEffect(() => {
    if (map) callback();
  }, [map, callback]);
};

/** Numbers standing for the values compared by identity in `propsKey`, the next one */
const identities = { of: new WeakMap<object, number>(), next: 1 };

/** The number of a value compared by identity */
const identity = (value: object): number => {
  const known = identities.of.get(value);

  if (known !== undefined) return known;
  identities.of.set(value, identities.next);
  identities.next += 1;

  return identities.next - 1;
};

/** A value compared by identity: a function, a class's instance (a layer), binary data */
const byIdentity = (value: unknown): value is object =>
  typeof value === 'function' ||
  (typeof value === 'object' &&
    value !== null &&
    !Array.isArray(value) &&
    Object.getPrototypeOf(value) !== Object.prototype &&
    Object.getPrototypeOf(value) !== null);

/** A key of options that changes when they do: plain data compared by value (an object written inline in the JSX
 * keeps its key), functions, layers and binary data by identity */
export const propsKey = (options: object): string =>
  JSON.stringify(options, (_, value: unknown) => (byIdentity(value) ? `#${identity(value)}` : value));

/** The same options while their `propsKey` stays: an object written inline in the JSX, the same from render to render
 * until a value in it changes. The options are read whole at each render: large data in them (a GeoJSON) goes in a memo
 * of its own, given to the map apart */
export const useStableOptions = <T extends object>(options: T): T => {
  const kept = useRef<{ key: string; options: T } | undefined>(undefined);
  const key = propsKey(options);

  if (kept.current?.key !== key) kept.current = { key, options };

  return kept.current.options;
};

/** Tells what the map refused to a component in an effect (a color that is none, a wrong option) as its `error` event
 * (`onMapError`), the console without a listener: thrown from an effect, it would unmount the application's whole tree.
 * Told once the effects of this render are done: the map's own, which listens for `onMapError`, comes after its
 * children's */
export const tellRefusal = (map: GeoMap, what: FailedSource, error: unknown): void => {
  queueMicrotask(() => map.failed(error, what));
};

/** Does what a component asks of the map in an effect; what it refuses is told (`tellRefusal`) */
export const tellingRefusal = (map: GeoMap, what: FailedSource, run: () => void): void => {
  try {
    run();
  } catch (error) {
    tellRefusal(map, what, error);
  }
};

/** What several components give a map together (`<Viewshed>`): how the map takes their values, and those of each map by
 * component */
export interface Collection<T> {
  readonly give: (map: GeoMap, values: T[] | undefined) => void;
  readonly byMap: WeakMap<GeoMap, Map<object, T>>;
}

/** Gives the map the value of its component together with those of the collection's other components mounted: when it
 * changes (compared by value), and without it once unmounted; undefined when none is left */
export const useCollected = <T extends object>({ give, byMap }: Collection<T>, value: T): void => {
  const map = useMap();
  const [component] = useState(() => ({}));
  const stable = useStableOptions(value);

  // Taken off the map's values when unmounted
  useEffect(() => {
    if (!map) return;

    return () => {
      const values = byMap.get(map);

      values?.delete(component);
      give(map, values?.size ? [...values.values()] : undefined);
    };
  }, [map, component, give, byMap]);
  // Among the map's values, set again when it changes
  useEffect(() => {
    if (!map) return;

    const values = byMap.get(map) ?? new Map<object, T>();

    byMap.set(map, values.set(component, stable));
    give(map, [...values.values()]);
  }, [map, component, stable, give, byMap]);
};

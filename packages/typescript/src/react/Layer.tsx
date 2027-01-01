/** `<Layer>`: a layer added when it mounts, updated by the least its props need, removed when it unmounts, in its
 * declared order */

import {
  forwardRef,
  type ReactNode,
  type Ref,
  useContext,
  useEffect,
  useImperativeHandle,
  useRef,
  useState,
} from 'react';
import {
  addBoundLayer,
  applyLayerChange,
  type BoundLayerSpec,
  layerChange,
  type Refusals,
  rebuildBoundLayer,
} from '../bind/layers.ts';
import type { LayerHandles } from '../generated/react/components.tsx';
import type { Layer as LayerHandle } from '../layers/layers.ts';
import type { GeoMap, LayerSpec } from '../map.ts';
import { MapContext, SwipeContext, tellRefusal, useRank } from './context.ts';

export type LayerType = LayerSpec['type'];

export type LayerProps<P = Record<string, unknown>, T extends LayerType = LayerType> = Extract<
  BoundLayerSpec<P>,
  { type: T }
> & {
  /** Its place among the layers of the components, from the bottom up (default 0). Those of the same `order` are drawn in
   * the order they were first declared: to put one above another later, change its `order`, not its place in the JSX */
  order?: number;
  /** The layer, once created and each time it is made anew */
  onLayer?: (layer: LayerHandles<P>[T]) => void;
  ref?: Ref<LayerHandles<P>[T] | undefined>;
};

interface Mounted {
  /** Undefined while the map refuses its description */
  layer: LayerHandle | undefined;
  /** The description the layer follows: the last one given, but for what the map refused of it */
  spec: BoundLayerSpec | undefined;
  /** The last description given */
  given: BoundLayerSpec | undefined;
  /** The messages of what the map refused of it, by key (`WHOLE`: all of it) */
  refused: ReadonlyMap<string, string>;
  order: number;
}

const WHOLE = '';

/** Gives the map the description `spec`, if it is another one: the layer added, what changed of it sent, or the layer
 * made anew in its place. What the map refuses is told, the rest is followed; a value written inline is another one at
 * each render, so an error is told again only when its message changes */
const follow = (map: GeoMap, current: Mounted, spec: BoundLayerSpec): void => {
  const { layer: old, spec: prev, refused } = current;

  if (current.given && !layerChange(current.given, spec)) return;
  current.given = spec;

  const change = prev ? layerChange(prev, spec) : { rebuild: true as const };
  let refusals: Refusals = new Map();
  let anew = change?.rebuild;

  if (old && prev && change && !change.rebuild) {
    const applied = applyLayerChange(old, prev, spec, change);

    refusals = applied.refusals;
    current.spec = applied.followed;
    // Data may be refused only beside the style or the filter it had to replace: the whole description is tried
    anew = Object.keys(change.own).some((key) => refusals.has(key));
  }
  if (anew) {
    try {
      current.layer = old ? rebuildBoundLayer(map, old, spec) : addBoundLayer(map, spec);
      current.spec = spec;
      refusals = new Map();
    } catch (error) {
      // Else what the layer refused is told, key by key
      if (refusals.size === 0) refusals = new Map([[WHOLE, error]]);
    }
  }

  const told = new Set([...refusals].filter(([key, error]) => refused.get(key) !== String(error)).map(([, e]) => e));

  current.refused = new Map([...refusals].map(([key, error]) => [key, String(error)]));
  told.forEach((error) => {
    tellRefusal(map, { layer: old }, error);
  });
};

const LayerComponent = forwardRef<LayerHandle | undefined, Omit<LayerProps, 'ref'>>(function Layer(props, ref) {
  const binding = useContext(MapContext);
  const swipe = useContext(SwipeContext);
  const { order = 0, onLayer, ...rest } = props;
  const spec = rest as BoundLayerSpec;
  const mounted = useRef<Mounted>(undefined);
  const latest = useRef({ spec, order, onLayer });
  const [layer, setLayer] = useState<LayerHandle>();
  const rank = useRank();

  latest.current = { spec, order, onLayer };
  useImperativeHandle(ref, () => layer, [layer]);

  // Watched once the map is there: the effect below adds the layer; removed when unmounted (or when the map goes)
  useEffect(() => {
    if (!binding) return;

    mounted.current = {
      layer: undefined,
      spec: undefined,
      given: undefined,
      order: latest.current.order,
      refused: new Map(),
    };

    return () => {
      const layer = mounted.current?.layer;

      mounted.current = undefined;
      if (!layer) return;
      binding.order.remove(layer);
      swipe?.unset(layer);
      if (binding.map.hasLayer(layer)) layer.remove();
    };
  }, [binding, swipe]);

  // Each render: the layer brought to its description, then to its place
  useEffect(() => {
    const current = mounted.current;

    if (!binding || !current) return;

    const old = current.layer;

    follow(binding.map, current, spec);

    const { layer } = current;

    if (!layer) return;
    if (layer !== old) {
      binding.order.place(layer, order, old ? { old } : { rank });
      if (old) swipe?.unset(old);
      swipe?.set(layer);
      setLayer(layer);
      latest.current.onLayer?.(layer as never);
    } else if (current.order !== order) binding.order.place(layer, order, { old: layer });
    current.order = order;
  });

  return null;
});

/**
 * A layer: the options of its `add…` method with its `type` (`map.add`), and `values` for the layers colored by
 * values. A change of data, style, filter, values or instances updates it; a change of what is set at creation (its
 * URL, grid, nodes…) makes it anew, in its place. Data, functions and arrays are compared by identity: keep them in a
 * memo or a state. The ref and `onLayer` give its handle, typed by its `type`; the properties of its features are
 * inferred from its data or its style functions (`<Layer<Building> …>` to name them)
 */
export const Layer = LayerComponent as <P = Record<string, unknown>, T extends LayerType = LayerType>(
  props: LayerProps<P, T>,
) => ReactNode;

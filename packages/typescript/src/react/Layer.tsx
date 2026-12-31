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
  describedWithout,
  type LayerChange,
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
  /** Its place among the layers of the components: from the bottom up, the same order as declared (default 0) */
  order?: number;
  /** The layer, once created and each time it is made anew */
  onLayer?: (layer: LayerHandles<P>[T]) => void;
  ref?: Ref<LayerHandles<P>[T] | undefined>;
};

interface Mounted {
  /** Undefined while the map refuses its description */
  layer: LayerHandle | undefined;
  /** The description the layer follows */
  spec: BoundLayerSpec | undefined;
  /** What the map refused, by key of the description (`WHOLE`: all of it, no layer made): not given again until it
   * changes */
  refused: Map<string, { value: unknown; message: string }>;
  order: number;
}

const WHOLE = '';

/** Whether a layer refused keys both of its style and besides it */
const hasBoth = ({ own, style }: Extract<LayerChange, { rebuild: false }>, refusals: Refusals): boolean =>
  Object.keys(own).some((key) => refusals.has(key)) && Object.keys(style).some((key) => refusals.has(key));

/** Gives the map the description `spec`: the layer added, what changed of it sent, or the layer made anew in its place.
 * What it refuses is told, the rest is followed; a value written inline is another one at each render, so an error is
 * told again only when its message changes */
const follow = (map: GeoMap, current: Mounted, spec: BoundLayerSpec): void => {
  const { layer: old, spec: prev, refused } = current;
  const held = new Map(
    [...refused].filter(([key, { value }]) => key !== WHOLE && Object.is(Reflect.get(spec, key), value)),
  );
  const next = prev ? describedWithout(held.keys(), prev, spec) : spec;
  const change = prev ? layerChange(prev, next) : { rebuild: true as const };
  const whole = refused.get(WHOLE);

  current.refused = held;
  if (!change) return;
  if (change.rebuild && whole && !layerChange(whole.value as BoundLayerSpec, next)) {
    held.set(WHOLE, whole);

    return;
  }

  let refusals: Refusals = new Map();

  if (old && prev && !change.rebuild) {
    const applied = applyLayerChange(old, prev, next, change);

    refusals = applied.refusals;
    current.spec = applied.followed;
    // New data and the new style that goes with it, each refused beside the other's former value: taken together by a
    // layer made anew
    if (hasBoth(change, refusals)) {
      try {
        current.layer = rebuildBoundLayer(map, old, next);
        current.spec = next;
        refusals = new Map();
      } catch {
        // Refused together too: the layer stays, and what it refused is told
      }
    }
  } else {
    try {
      current.layer = old ? rebuildBoundLayer(map, old, next) : addBoundLayer(map, next);
      current.spec = next;
    } catch (error) {
      refusals = new Map([[WHOLE, error]]);
    }
  }

  const told = new Set<unknown>();

  refusals.forEach((error, key) => {
    const message = String(error);

    held.set(key, { value: key === WHOLE ? next : Reflect.get(next, key), message });
    if (refused.get(key)?.message !== message) told.add(error);
  });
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

    mounted.current = { layer: undefined, spec: undefined, order: latest.current.order, refused: new Map() };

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

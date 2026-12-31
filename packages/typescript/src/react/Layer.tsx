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
  rebuildBoundLayer,
} from '../bind/layers.ts';
import type { LayerHandles } from '../generated/react/components.tsx';
import type { Layer as LayerHandle } from '../layers/layers.ts';
import type { LayerSpec } from '../map.ts';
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
  /** The last description, refused by the map: not given again until it changes */
  refused?: BoundLayerSpec | undefined;
  order: number;
}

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

    mounted.current = { layer: undefined, spec: undefined, order: latest.current.order };

    return () => {
      const layer = mounted.current?.layer;

      mounted.current = undefined;
      if (!layer) return;
      binding.order.remove(layer);
      swipe?.unset(layer);
      if (binding.map.hasLayer(layer)) layer.remove();
    };
  }, [binding, swipe]);

  // Each render: the layer added, what changed sent, or the layer made anew in its place. A description the map refuses
  // is told as the layer's failure, the layer left as it was
  useEffect(() => {
    const current = mounted.current;

    if (!binding || !current) return;

    const { map } = binding;
    const old = current.layer;
    const change = current.spec ? layerChange(current.spec, spec) : { rebuild: true as const };
    const refusedAlready = current.refused !== undefined && !layerChange(current.refused, spec);

    if (!change) current.refused = undefined;
    else if (!refusedAlready) {
      const done = tellRefusal(map, { layer: old }, () => {
        if (!change.rebuild) applyLayerChange(old as LayerHandle, spec, change);
        else current.layer = old ? rebuildBoundLayer(map, old, spec) : addBoundLayer(map, spec);
      });

      current.refused = done ? undefined : spec;
      if (done) current.spec = spec;
    }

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

/** `<Swipe>`: the `<Layer>` in it on one side of a vertical line only, those of its `<SwipeOther>` on the other */

import { type ReactNode, useContext, useEffect, useMemo, useRef } from 'react';
import type { SwipeOptions } from '../generated/types.ts';
import type { Layer as LayerHandle } from '../layers/layers.ts';
import { defined } from '../util/defined.ts';
import { SwipeContext, type SwipeGroup, useMap } from './context.ts';

export interface SwipeProps extends Omit<SwipeOptions, 'layers' | 'other'> {
  /** The `<Layer>` shown on one side of the line only, and a `<SwipeOther>` for the other side */
  children?: ReactNode;
}

/**
 * The `<Layer>` in it shown on one side of a vertical line only, at `position` CSS pixels from the left; the layers in
 * its `<SwipeOther>` on the other side only (two meshes of a place, each on its side)
 */
export const Swipe = (props: SwipeProps): ReactNode => {
  const map = useMap();
  const latest = useRef(props);
  const { position, side } = props;
  const layers = useMemo(() => new Set<LayerHandle>(), []);
  const others = useMemo(() => new Set<LayerHandle>(), []);

  latest.current = props;

  const group = useMemo<SwipeGroup | undefined>(() => {
    if (!map) return undefined;

    const apply = () => map.setSwipe(swipeOptions(latest.current, layers, others));
    const of = (set: Set<LayerHandle>): SwipeGroup => ({
      set: (layer) => {
        set.add(layer);
        apply();
      },
      unset: (layer) => {
        set.delete(layer);
        apply();
      },
    });

    return { ...of(layers), other: of(others) };
  }, [map, layers, others]);

  // The line's position and side sent to the map when they change (the layers in it come and go through the group)
  useEffect(() => {
    if (map && (layers.size > 0 || others.size > 0)) map.setSwipe(swipeOptions({ position, side }, layers, others));
  }, [map, layers, others, position, side]);
  // The swipe taken off the map when unmounted
  useEffect(
    () => () => {
      map?.setSwipe(undefined);
    },
    [map],
  );

  return <SwipeContext.Provider value={group}>{props.children}</SwipeContext.Provider>;
};

/** The swipe of the line's props and the layers of both sides; undefined when no layer is in it */
const swipeOptions = (
  { position, side }: { position: number; side?: SwipeProps['side'] | undefined },
  layers: Set<LayerHandle>,
  others: Set<LayerHandle>,
): SwipeOptions | undefined =>
  layers.size > 0 || others.size > 0
    ? { position, layers: [...layers], other: [...others], ...defined({ side }) }
    : undefined;

/** In a `<Swipe>`: the `<Layer>` in it shown on the other side of the line only */
export const SwipeOther = ({ children }: { children?: ReactNode }): ReactNode => {
  const group = useContext(SwipeContext);

  return <SwipeContext.Provider value={group?.other}>{children}</SwipeContext.Provider>;
};

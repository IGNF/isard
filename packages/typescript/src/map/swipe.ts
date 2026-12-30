/** A swipe between layers (`GeoMap.setSwipe`) as the engine takes it */

import type { SwipeOptions } from '../generated/types.ts';
import type { Layer } from '../layers/layers.ts';

/** The ids of the layers the engine has */
const idsOf = (layers: readonly Layer[] = []): Uint32Array =>
  Uint32Array.from(
    layers.filter((layer) => layer.id >= 0),
    (layer) => layer.id,
  );

/** The line's place (none: no swipe), whether its layers are on its right, their ids, those of the other side's */
export const swipeValues = (
  swipe: SwipeOptions | undefined,
): [x: number, right: boolean, layers: Uint32Array, others: Uint32Array] => {
  const [layers, others] = [idsOf(swipe?.layers), idsOf(swipe?.other)];
  const shown = layers.length > 0 || others.length > 0;

  return [swipe && shown ? swipe.position : Number.NaN, swipe?.side === 'right', layers, others];
};

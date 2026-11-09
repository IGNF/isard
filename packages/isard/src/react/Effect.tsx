/** `<Effect>`: an effect over the frame (`map.addEffect`) */

import { type ReactNode, useEffect, useState } from 'react';
import type { Effect as EffectHandle, EffectOptions } from '../map/effect.ts';
import { useMap } from './context.ts';

export interface EffectProps extends EffectOptions {
  /** Whether it is drawn (default true) */
  enabled?: boolean;
}

/**
 * An effect over the frame in WGSL (`EffectOptions`): added with the map, its numbers and whether it is drawn
 * following its props, made again when its WGSL, `depth`, `ids` or `order` change
 */
export const Effect = ({
  wgsl,
  depth = false,
  ids = false,
  order = 0,
  values,
  enabled = true,
}: EffectProps): ReactNode => {
  const map = useMap();
  const [effect, setEffect] = useState<EffectHandle>();

  useEffect(() => {
    if (!map) return undefined;

    const added = map.addEffect({ wgsl, depth, ids, order });

    setEffect(added);

    return () => {
      added.remove();
    };
  }, [map, wgsl, depth, ids, order]);
  useEffect(() => {
    effect?.setValues(values ?? []);
  }, [effect, values]);
  useEffect(() => {
    effect?.setEnabled(enabled);
  }, [effect, enabled]);

  return null;
};

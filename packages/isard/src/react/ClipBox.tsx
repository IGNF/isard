/** `<ClipBox>`: a box cutting the map's 3D layers, its handles' changes told back */

import { type ReactNode, useEffect } from 'react';
import type { ClipBox as ClipBoxOptions } from '../types.ts';
import { useMap, useMapEvent } from './context.ts';

export interface ClipBoxProps extends ClipBoxOptions {
  /** The box moved or sized by its handles (`handles`): keep it in a state to follow them */
  onChange?: (box: ClipBoxOptions) => void;
}

/** The map's clipping box (`GeoMap.setClipBox`) while mounted */
export const ClipBox = ({ onChange, ...box }: ClipBoxProps): ReactNode => {
  const map = useMap();
  // Numbers, strings and arrays: compared by value
  const options = JSON.stringify(box);

  // The layers whole again when unmounted
  useEffect(() => {
    if (!map) return;

    return () => map.setClipBox(undefined);
  }, [map]);
  useEffect(() => {
    map?.setClipBox(JSON.parse(options) as ClipBoxOptions);
  }, [map, options]);
  useMapEvent('clipbox', (moved) => onChange?.(moved));

  return null;
};

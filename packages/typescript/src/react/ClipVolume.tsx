/** `<ClipVolume>`: a volume cutting the map's 3D layers (a box, a cylinder, a prism on a polygon), its handles' changes
 * told back */

import { type ReactNode, useEffect } from 'react';
import type { ClipVolume as ClipVolumeOptions } from '../types.ts';
import { useMap, useMapEvent } from './context.ts';

export type ClipVolumeProps = ClipVolumeOptions & {
  /** The volume moved or sized by its handles (`handles`): keep it in a state to follow them */
  onChange?: (volume: ClipVolumeOptions) => void;
};

/** The map's clipping volume (`GeoMap.setClipVolume`) while mounted */
export const ClipVolume = ({ onChange, ...volume }: ClipVolumeProps): ReactNode => {
  const map = useMap();
  // Numbers, strings and arrays: compared by value
  const options = JSON.stringify(volume);

  // The layers whole again when unmounted
  useEffect(() => {
    if (!map) return;

    return () => map.setClipVolume(undefined);
  }, [map]);
  useEffect(() => {
    map?.setClipVolume(JSON.parse(options) as ClipVolumeOptions);
  }, [map, options]);
  useMapEvent('clipvolume', (moved) => onChange?.(moved));

  return null;
};

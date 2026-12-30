/** The marker of a `<Marker>` around and its position: a `<Popup>` in it opens on its click, at that position. */

import type { LonLat } from 'isard';
import { createContext } from 'react';
import type { Marker } from '../overlay.ts';

export const MarkerContext = createContext<{ marker: Marker; lonLat: LonLat } | undefined>(undefined);

/**
 * The options a map takes again after its creation, and how: what `<IsardMap>` (React) and `<isard-map>` (the custom
 * element) apply when one changes. The others (`body`, `preset`, `interactive`, the URLs…) are read at creation only
 */
import type { GeoMap } from '../map.ts';
import { defaultBasemap } from '../settings.ts';
import type { GeoMapOptions } from '../types.ts';
import { LIVE_SETTINGS } from './live-options.api.ts';

/** The basemap and its hillshade, set together: one function for both, so that a change of the two sets them once */
const applyBasemap = (map: GeoMap, o: GeoMapOptions): void =>
  map.setBasemap(o.basemap ?? defaultBasemap((o.body ?? 'earth') === 'earth'), o.hillshade ?? 0);

export const LIVE_OPTIONS: { [K in keyof GeoMapOptions]?: (map: GeoMap, options: GeoMapOptions) => void } = {
  quality: (map, o) => map.setQuality(o.quality ?? 'high'),
  targetFrameRate: (map, o) => map.setTargetFrameRate(o.targetFrameRate),
  basemap: applyBasemap,
  hillshade: applyBasemap,
  ...LIVE_SETTINGS,
};

export const isLiveOption = (key: string): key is keyof typeof LIVE_OPTIONS => key in LIVE_OPTIONS;

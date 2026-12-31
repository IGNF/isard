/**
 * The options a map takes again after its creation, and how: what `<IsardMap>` (React), `<isard-map>` (the custom
 * element) and `map.setSpec` apply when one changes. The others (`body`, `preset`, `interactive`, the URLs…) are read at creation only
 */
import { withPreset } from '../cartography/geoplateforme.ts';
import { LIVE_SETTINGS } from '../generated/map/live-options.ts';
import type { GeoMap } from '../map.ts';
import { DEFAULTS, defaultBackground, defaultBasemap } from '../settings.ts';
import type { GeoMapOptions } from '../types.ts';
import { defined } from '../util/defined.ts';
import { DEFAULT_GESTURES } from './gestures.ts';

type Apply = (map: GeoMap, options: GeoMapOptions) => void;

/** An option taken away goes back to its preset's value, when the options name one */
const underPreset =
  (apply: Apply): Apply =>
  (map, options) =>
    apply(map, withPreset(options));

/**
 * The basemap and its hillshade, set together: one function for both, so that a change of the two sets them once. Those
 * of the options: a basemap set by `map.setBasemap` alone gives way to them
 */
const applyBasemap = underPreset((map, options) => {
  const { basemap, body = 'earth', hillshade = 0 } = options;

  map.setBasemap(basemap ?? defaultBasemap(body === 'earth'), hillshade);
});

export const LIVE_OPTIONS: { [K in keyof GeoMapOptions]?: Apply } = {
  quality: (map, o) => map.setQuality(o.quality ?? DEFAULTS.quality),
  // One left out goes back to its default, one given as undefined too
  gestures: (map, { gestures = {} }) => map.setGestures({ ...DEFAULT_GESTURES, ...defined(gestures) }),
  targetFrameRate: (map, o) => map.setTargetFrameRate(o.targetFrameRate),
  basemap: applyBasemap,
  hillshade: applyBasemap,
  ...Object.fromEntries(Object.entries(LIVE_SETTINGS).map(([option, apply]) => [option, underPreset(apply)])),
  background: underPreset((map, { background, body = 'earth' }) =>
    map.setBackground(background ?? defaultBackground(body === 'earth')),
  ),
};

export const isLiveOption = (key: string): key is keyof typeof LIVE_OPTIONS => key in LIVE_OPTIONS;

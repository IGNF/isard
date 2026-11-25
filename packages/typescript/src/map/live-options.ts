/**
 * The options a map takes again after its creation, and how: what `<IsardMap>` (React) and `<isard-map>` (the custom
 * element) apply when one changes. The others (`body`, `preset`, `interactive`, the URLs…) are read at creation only
 */
import type { GeoMap } from '../map.ts';
import type { GeoMapOptions } from '../types.ts';
import { LIVE_SETTINGS } from './live-options.api.ts';

export const LIVE_OPTIONS: { [K in keyof GeoMapOptions]?: (map: GeoMap, options: GeoMapOptions) => void } = {
  quality: (map, o) => map.setQuality(o.quality ?? 'high'),
  targetFrameRate: (map, o) => map.setTargetFrameRate(o.targetFrameRate),
  basemap: (map, o) => {
    if (o.basemap) map.setBasemap(o.basemap, o.hillshade);
  },
  hillshade: (map, o) => {
    if (o.basemap) map.setBasemap(o.basemap, o.hillshade);
  },
  terrain: (map, o) => map.setTerrain(o.terrain ?? false),
  atmosphere: (map, o) => map.setAtmosphere(o.atmosphere),
  projection: (map, o) => map.setProjection(o.projection ?? 'globe'),
  collisions: (map, o) => map.setCollisions(o.collisions ?? {}),
  orthographic: (map, o) => map.setOrthographic(o.orthographic ?? false),
  loading: (map, o) => map.setLoading(o.loading ?? 'immediate'),
  sky: (map, o) => map.setSky(o.sky ?? true),
  sun: (map, o) => map.setSun(o.sun),
  time: (map, o) => {
    if (o.time !== undefined) map.setTime(o.time);
  },
  ...LIVE_SETTINGS,
};

export const isLiveOption = (key: string): key is keyof typeof LIVE_OPTIONS => key in LIVE_OPTIONS;

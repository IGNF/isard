/**
 * What the map's generated readers (`generated/map.ts`, a map method's `convert`) make of the engine's answers: its
 * numbers made the objects the public API gives.
 */
import type { LonLat } from '../geodesy/lon-lat.ts';

/** What `pickSurface` gives of the engine's `surface`: longitude, latitude, height above the relief */
export const surfaceHit = (
  hit: [lon: number, lat: number, height: number] | undefined,
): { lonLat: LonLat; height: number } | undefined => hit && { lonLat: [hit[0], hit[1]], height: hit[2] };

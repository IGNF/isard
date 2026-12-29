/** The height of the French geoid (`GeoMap.geoidHeight`), which the engine's module holds with its grids */

import { loadedEngine } from '../engine-loader.ts';
import type { LonLat } from '../types.ts';

/** The geoid's height at a position, asked of the engine's class: a map without its engine (the GPU lost, the map
 * destroyed) answers as well */
export const geoidHeight = (_map: unknown, [lon, lat]: LonLat): number => loadedEngine().Engine.geoidHeight(lon, lat);

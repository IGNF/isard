/**
 * The LiDAR HD over France examples' levels: a model of LiDAR HD shaded (a WMTS of the Géoplateforme: the surface,
 * the ground or the heights) from the whole country down to zoom 14, its pixels finer at each level; then the points
 * of the tiles around the center (`lidarHd()`), their octree's levels from some metres between points down to all of
 * them. The places to fly to.
 */
import type { LonLat } from 'isard';

/** The models of LiDAR HD, shaded (WMTS layers of the Géoplateforme, made from its points): the surface (MNS: roofs
 * and trees), the bare ground (MNT: the points of the ground only), the heights above it (MNH: the surface less the
 * ground) */
export const MODELS = [
  { name: 'Surface (MNS)', layer: 'IGNF_LIDAR-HD_MNS_ELEVATION.ELEVATIONGRIDCOVERAGE.SHADOW' },
  { name: 'Ground (MNT)', layer: 'IGNF_LIDAR-HD_MNT_ELEVATION.ELEVATIONGRIDCOVERAGE.SHADOW' },
  { name: 'Heights (MNH)', layer: 'IGNF_LIDAR-HD_MNH_ELEVATION.ELEVATIONGRIDCOVERAGE.SHADOW' },
] as const;

/** Their Web Mercator matrix set */
export const MODEL_SET = 'PM_0_18';

/** The zoom the points come from */
export const POINTS_ZOOM = 14;

/** Places to fly to, close enough for the points */
export const PLACES: { name: string; center: LonLat; zoom: number; pitch: number; bearing: number }[] = [
  { name: 'Viaduc de Millau', center: [3.0222, 44.0772], zoom: 15.6, pitch: 70, bearing: 160 },
  { name: 'Notre-Dame de Paris', center: [2.3499, 48.853], zoom: 17.2, pitch: 60, bearing: -60 },
  { name: 'Pont du Gard', center: [4.5354, 43.9475], zoom: 17, pitch: 65, bearing: 70 },
  { name: 'Mer de Glace', center: [6.9177, 45.9167], zoom: 14.6, pitch: 70, bearing: 200 },
];

/** Metres a pixel of the models covers at a zoom and latitude (tiles of 256 pixels) */
const surfacePixel = (zoom: number, lat: number): number =>
  (40_075_016.7 * Math.cos((lat * Math.PI) / 180)) / 256 / 2 ** Math.min(Math.round(zoom), 18);

/** What the view shows at a zoom: the model shaded and its pixel, or the points and the tiles they come from */
export const level = (zoom: number, lat: number, { points, files }: { points: number; files: number }): string =>
  zoom < POINTS_ZOOM
    ? `Zoom ${zoom.toFixed(1)}: the model shaded, a pixel ≈ ${surfacePixel(zoom, lat).toFixed(0)} m. Points from zoom ${POINTS_ZOOM}.`
    : `Zoom ${zoom.toFixed(1)}: ${(points / 1e6).toFixed(2)} M points of LiDAR HD, from ${files} tiles.`;

/**
 * The 3D scenes of the benchmark (issue #178), each played the same way by its engines (`runner.ts`): the view of
 * France, a flight to the scene, an orbit, back to France, then a jump to a spot of it never seen. The Lille photomesh
 * (`tiles3d`) is the first; the three others are the IGN's own data: its buildings in 3D, its LiDAR HD, its relief under
 * its orthophotos.
 */
import type { Pose } from './scenario.ts';

/** A scene: where its flight goes and where its jump lands, their names in the phases */
export interface Scene {
  target: Pose;
  targetName: string;
  jump: Pose;
  jumpName: string;
}

export type SceneName = 'tiles3d' | 'buildings' | 'lidar' | 'relief';

/** The view every scene starts from and comes back to */
export const FRANCE: Pose = { lon: 2.5, lat: 46.6, range: 3_000_000, tilt: 0, heading: 0 };

export const SCENES: Record<SceneName, Scene> = {
  tiles3d: {
    target: { lon: 3.0632, lat: 50.6369, range: 1500, tilt: 60, heading: 20 },
    targetName: 'Lille',
    // Vieux-Lille close up: the mesh loads from nothing
    jump: { lon: 3.0598, lat: 50.6435, range: 600, tilt: 55, heading: 200 },
    jumpName: 'Vieux-Lille',
  },
  buildings: {
    // The Opéra, then Montmartre
    target: { lon: 2.3322, lat: 48.8705, range: 1500, tilt: 60, heading: -20 },
    targetName: 'the Opéra',
    jump: { lon: 2.3431, lat: 48.8867, range: 600, tilt: 55, heading: 160 },
    jumpName: 'Montmartre',
  },
  lidar: {
    // The square kilometre of the Île de la Cité, then close up on Notre-Dame
    target: { lon: 2.3527, lat: 48.8518, range: 1200, tilt: 55, heading: 30 },
    targetName: 'the Île de la Cité',
    jump: { lon: 2.3499, lat: 48.853, range: 250, tilt: 60, heading: 250 },
    jumpName: 'Notre-Dame',
  },
  relief: {
    // The Mont Blanc from the Italian side, then the Barre des Écrins
    target: { lon: 6.8652, lat: 45.8326, range: 9000, tilt: 70, heading: 200 },
    targetName: 'the Mont Blanc',
    jump: { lon: 6.3584, lat: 44.9227, range: 6000, tilt: 70, heading: 0 },
    jumpName: 'the Écrins',
  },
};

/** The IGN's Bâtiments 3D, through the benchmark's server: its own answers the pages of a few origins only */
export const BUILDINGS = `${location.origin}/proxy/bat3/tileset.json`;

/** Their color by their height to the eaves (`hauteur`, metres): the same ramp for every engine */
export const buildingColor = (height: unknown): string => {
  const h = typeof height === 'number' ? height : 0;

  if (h < 6) return '#f2e6c9';
  if (h < 12) return '#e8b86b';
  if (h < 20) return '#d9773a';
  if (h < 30) return '#b8442a';

  return '#7a1f2b';
};

/** One COPC file of the LiDAR HD: the Île de la Cité's square kilometre (100 MB, 29 million points) */
export const LIDAR =
  'https://data.geopf.fr/telechargement/download/LiDARHD-NUALID/NUALHD_1-0__LAZ_LAMB93_KE_2025-06-06/LHD_FXX_0652_6862_PTS_LAMB93_IGN69.copc.laz';

/** What every engine draws of the points: their budget, size (CSS pixels) and screen-space error */
export const POINTS = { budget: 2_000_000, size: 2, error: 1.5 };

/** The relief's layers for iTowns, as its Géoplateforme examples set them: the SRTM3 far away, the RGE ALTI (HIGHRES,
 * served from level 6 to 14) from level 11 (isard's `terrain: { model: 'ign' }` reads the RGE ALTI through the WMS) */
export const ELEVATION = [
  { layer: 'ELEVATION.ELEVATIONGRIDCOVERAGE.SRTM3', tileMatrixSet: 'WGS84G_1_10', zoom: { min: 1, max: 10 } },
  { layer: 'ELEVATION.ELEVATIONGRIDCOVERAGE.HIGHRES', tileMatrixSet: 'WGS84G_6_14', zoom: { min: 11, max: 14 } },
].map((source) => ({ url: 'https://data.geopf.fr/wmts', format: 'image/x-bil;bits=32', ...source }));

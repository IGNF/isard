/** A virtual point cloud: four tiles of LiDAR HD in the heart of Paris, the camera over the four */
import type { PointCloudStats, Tiles3dStats } from 'isard';

/** Over the corner the four tiles share, by the Pont Neuf: the Louvre, the Île de la Cité, the Latin Quarter */
export const CAMERA = { center: [2.3459, 48.8563] as [number, number], zoom: 15.6, pitch: 55, bearing: -20 };

/** What is drawn: the files open, their points, those loading */
export const counters = (s: PointCloudStats | Tiles3dStats | undefined): string =>
  s && 'files' in s
    ? `${s.files} files open, ${(s.points / 1e6).toFixed(2)} M points in ${s.nodes} nodes, ${s.inFlight} loading`
    : '…';

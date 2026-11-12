/** The example A Potree point cloud: iTowns' sample lion (Potree 2.0, BROTLI), not georeferenced (metres around its
 * scan), stood in the Tuileries by a local Transverse Mercator whose origin is there, and the camera before it */
export const POTREE_URL =
  'https://raw.githubusercontent.com/iTowns/iTowns2-sample-data/master/pointclouds/potree2.0/lion/metadata.json';
/** Its local metres in Paris: x east and y north of the Tuileries (2.3290° E, 48.8634° N) */
export const LION_FRAME = { lon0: 2.329, k0: 1, x0: 0, y0: -5_414_437 };
// The whole lion in view: its scan stands 2.5 to 7.2 m over the ground (its floor at z 2.5), framed as fitBounds would
export const POTREE_CAMERA = { center: [2.32902, 48.86345] as [number, number], zoom: 20.8, pitch: 65, bearing: 0 };

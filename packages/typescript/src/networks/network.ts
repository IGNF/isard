/** Web host · networks — a network's nodes and lines projected by the page for the engine; knows nothing of how they
 * are drawn (the layer, its options and its style are declared in Rust: `generated/networks/network.ts`). */

import { loadedEngine } from '../engine-loader.ts';
import type { NetworkOptions } from '../generated/networks/network.ts';
import { mercatorX, mercatorY } from '../util/geo.ts';

/** What `addNetwork` gives the engine, made once and kept for an engine made anew (the GPU lost): the nodes and the
 * lines' points in Mercator [0, 1], y towards the south, as 32-bit offsets from the first node (exact to the
 * centimetre across a region, half the memory of 64-bit numbers: millions of points for a region). Projected here:
 * `Math.tan` and `Math.log` run natively, several times faster than in WebAssembly. Arrays that are not a network's
 * throw here, whether the map has its engine or not */
export const networkGeometry = ({ nodes, edges, lines }: NetworkOptions) => {
  loadedEngine().checkNetwork(nodes.length, edges, lines?.start, lines?.points.length);

  const origin = Float64Array.of(mercatorX(nodes[0] ?? 0), mercatorY(nodes[1] ?? 0));

  return {
    origin,
    nodes: mercatorOffsets(nodes, origin),
    edges,
    lineStart: lines?.start,
    linePoints: lines && mercatorOffsets(lines.points, origin),
  };
};

/** Longitudes and latitudes (degrees, interleaved) as Mercator offsets from `origin` */
const mercatorOffsets = (lonLat: Float64Array, origin: Float64Array): Float32Array => {
  const [originX = 0, originY = 0] = origin;
  const offsets = new Float32Array(lonLat.length);

  for (let i = 0; i < lonLat.length; i += 2) {
    offsets[i] = mercatorX(lonLat[i] ?? 0) - originX;
    offsets[i + 1] = mercatorY(lonLat[i + 1] ?? 0) - originY;
  }

  return offsets;
};

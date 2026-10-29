/** A line network colored by a value per node (travel times, water depths…) as a layer */

import type { Engine } from '../engine-type.ts';
import type { LayerHost, NetworkOptions, NetworkStyle } from '../types.ts';
import { parseColor, rampTexels } from '../util/color.ts';
import { mercatorX, mercatorY } from '../util/geo.ts';
import type { NetworkStats } from '../wasm/isard.js';
import { stops } from './features.ts';
import { Layer } from './layers.ts';

/** Line network colored by a value per node (travel time, water depth…) */
export class NetworkLayer extends Layer {
  private values: Float32Array | undefined;
  /** Node and line positions in Mercator, kept for a context loss: f32 offsets from an origin (exact to the centimetre
   * across a region, half the memory of f64) */
  private kept: { origin: [number, number]; nodes: Float32Array; lines: Float32Array | undefined } | undefined;

  /** @internal */
  constructor(
    map: LayerHost,
    private geometry: { nodes: Float64Array; edges: Uint32Array; lines: NetworkOptions['lines'] | undefined },
    private costs: Float32Array | undefined,
    private style: NetworkStyle,
    private edgeWidths: Float32Array | undefined,
  ) {
    super(map);
  }

  /** One value per node, in node order; negative (or 1e30 and above) = unreached. Costs one texture upload, drawn
   * next frame. */
  setValues(values: Float32Array): void {
    this.values = values;
    this.map.engine.setNetworkValues(this.id, values);
    this.map.requestRender();
  }

  /** Costs of the edges, A → B then B → A (see `NetworkOptions.costs`), when the way the network is travelled
   * changes; undefined: values interpolated along the edges. The geometry stays on the graphics card. */
  setCosts(costs: Float32Array | undefined): void {
    this.costs = costs;
    this.map.engine.setNetworkCosts(this.id, costs);
    this.map.requestRender();
  }

  setStyle(style: Partial<NetworkStyle>): void {
    const ramp = this.style.ramp;

    this.style = { ...this.style, ...style };
    this.map.engine.setNetworkStyle(this.id, networkStyle(this.style));
    if (this.style.ramp !== ramp)
      this.map.engine.setNetworkRamp(this.id, this.style.ramp && rampTexels(this.style.ramp).rgba);
    this.map.requestRender();
  }

  /** Width factor of each edge (undefined: 1 for all) */
  setEdgeWidths(widths: Float32Array | undefined): void {
    this.edgeWidths = widths;
    this.map.engine.setNetworkScales(this.id, widths);
    this.map.requestRender();
  }

  /** Pieces in all and drawn in the last frame */
  stats(): NetworkStats | undefined {
    return this.map.engine.networkStats(this.id);
  }

  /** @internal */
  protected create(engine: Engine): number {
    const { nodes, edges, lines } = this.geometry;
    const mercator = ((): { nodes: Float64Array; lines: Float64Array | undefined } => {
      if (this.kept) {
        const { origin, nodes: n, lines: l } = this.kept;

        return { nodes: unpack(n, origin), lines: l && unpack(l, origin) };
      }

      // Mercator here: Math.tan and Math.log run natively, several times faster than in WebAssembly
      const projected = { nodes: mercatorPoints(nodes), lines: lines && mercatorPoints(lines.points) };
      const origin: [number, number] = [projected.nodes[0] ?? 0, projected.nodes[1] ?? 0];

      this.kept = {
        origin,
        nodes: pack(projected.nodes, origin),
        lines: projected.lines && pack(projected.lines, origin),
      };
      // The degrees are not needed again: millions of points for a region
      this.geometry = { nodes: EMPTY, edges, lines: lines && { start: lines.start, points: EMPTY } };

      return projected;
    })();
    const id = engine.addNetwork(
      mercator.nodes,
      edges,
      lines?.start,
      mercator.lines,
      this.costs,
      networkStyle(this.style),
    );

    if (this.style.ramp) engine.setNetworkRamp(id, rampTexels(this.style.ramp).rgba);
    if (this.edgeWidths) engine.setNetworkScales(id, this.edgeWidths);
    if (this.values) engine.setNetworkValues(id, this.values);

    return id;
  }
}

/** The 25 numbers of a network style for the engine */
const networkStyle = (style: NetworkStyle): Float32Array => {
  const { width, halo, max, contour, opacity, haloOpacity, unreachedColor, fade } = style;

  return Float32Array.from([
    ...stops(width),
    ...stops(halo),
    max,
    contour,
    opacity,
    haloOpacity,
    ...parseColor(unreachedColor),
    fade,
  ]);
};

const EMPTY = new Float64Array(0);

/** Interleaved points as f32 offsets from an origin, and back */
const pack = (points: Float64Array, [ox, oy]: [number, number]): Float32Array => {
  const out = new Float32Array(points.length);

  for (let i = 0; i < points.length; i += 2) {
    out[i] = (points[i] ?? 0) - ox;
    out[i + 1] = (points[i + 1] ?? 0) - oy;
  }

  return out;
};

const unpack = (points: Float32Array, [ox, oy]: [number, number]): Float64Array => {
  const out = new Float64Array(points.length);

  for (let i = 0; i < points.length; i += 2) {
    out[i] = (points[i] ?? 0) + ox;
    out[i + 1] = (points[i + 1] ?? 0) + oy;
  }

  return out;
};

/** Longitudes and latitudes (degrees, interleaved) to Mercator [0, 1], y towards the south */
const mercatorPoints = (lonLat: Float64Array): Float64Array => {
  const out = new Float64Array(lonLat.length);

  for (let i = 0; i < lonLat.length; i += 2) {
    out[i] = mercatorX(lonLat[i] ?? 0);
    out[i + 1] = mercatorY(lonLat[i + 1] ?? 0);
  }

  return out;
};

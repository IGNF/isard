/** Lines of sight (`GeoMap.lineOfSight`, `GeoMap.addLineOfSight`): whether a point sees another, measured by the
 * engine (the solid scene's depth drawn from the one looking at the other, read back a frame or two later), the first
 * surface in the way placed along the line, and the relief's profile under it; the lines drawn given to the engine
 * again in a new engine. */

import { rgb } from '../settings.ts';
import type { LonLat } from '../types.ts';
import type { Engine } from '../wasm/isard_webgpu.js';

/** A point of a line of sight: where it stands, and metres above the ground (a roof's height, an eye's) */
export type SightPoint = [lon: number, lat: number, height?: number];

export interface LineOfSightEnds {
  /** The point looking: metres above what is drawn there (the relief, a roof, a mesh), default 1.7 (eye level) */
  from: SightPoint;
  /** The point looked at: metres above what is drawn there, default 0 (on it) */
  to: SightPoint;
}

export interface LineOfSightOptions extends LineOfSightEnds {
  /** A CSS color for the line up to the first surface in the way, all of it if none (default `#2f9e44`) */
  visibleColor?: string;
  /** A CSS color past that surface (default `#e03131`) */
  hiddenColor?: string;
  /** CSS pixels (default 3) */
  width?: number;
}

/** A point of the relief's profile under a line: metres from its start, the relief's altitude there (undefined where
 * none is loaded), the line's */
export interface SightProfilePoint {
  distance: number;
  ground: number | undefined;
  line: number;
}

/** What a line of sight measured */
export interface LineOfSightResult {
  /** Whether the first point sees the second: nothing in the way, or a surface at the second itself */
  visible: boolean;
  /** Metres from the first point to the second */
  distance: number;
  /** The first surface in the way, short of the second point (the relief, the 3D Tiles, the extrusions, the models):
   * where it stands, metres above the ground there (where the relief is loaded), metres from the first point */
  obstacle?: { lonLat: LonLat; height: number | undefined; distance: number };
  /** The ends' altitudes, metres: each its height over the surface drawn under it (the relief, a roof, a mesh) */
  altitudes: [from: number, to: number];
  /** The relief under the line, `PROFILE` points from its start to its end */
  profile: SightProfilePoint[];
}

/** @internal What a line of sight needs of its map */
export interface SightHost {
  engine(): Engine;
  requestRender(): void;
  elevationAt(lonLat: LonLat): number | undefined;
  /** Resolves once everything in view is loaded and drawn (the relief along the lines drawn among it) */
  whenIdle(): Promise<void>;
  /** Gives the engine the lines drawn, the map's all */
  drawSights(): void;
  /** Forgets a removed line */
  forget(line: LineOfSight): void;
}

/** Points of a profile */
const PROFILE = 64;

/** The six numbers of a line the engine takes */
const numbersOf = ({ from, to }: LineOfSightEnds): [number, number, number, number, number, number] => [
  from[0],
  from[1],
  from[2] ?? 1.7,
  to[0],
  to[1],
  to[2] ?? 0,
];

/** Measures the line between `ends` once the map has loaded what it was loading (the relief along a line drawn, off
 * the view too: the measure is the one the line will keep), at most half of `timeout` (a map that never rests: a video
 * playing), then once the engine has (a frame or two): rejected after `timeout` milliseconds */
export const measureSight = async (
  host: Pick<SightHost, 'engine' | 'elevationAt' | 'requestRender' | 'whenIdle'>,
  ends: LineOfSightEnds,
  timeout = 5000,
): Promise<LineOfSightResult> => {
  const numbers = Float64Array.from(numbersOf(ends));
  const until = performance.now() + timeout;

  await Promise.race([host.whenIdle(), new Promise((resolve) => setTimeout(resolve, timeout / 2))]);

  for (;;) {
    const measured = host.engine().lineOfSight(numbers);

    if (measured) {
      const [fraction = Number.POSITIVE_INFINITY, distance = 0, seen = 0, start = 0, end = 0] = measured;

      return resultOf(host, ends, { fraction, distance, visible: seen > 0.5, altitudes: [start, end] });
    }
    if (performance.now() >= until) throw new Error('isard: the line of sight was not measured in time');
    host.requestRender();
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
};

/** The result of a measure: the obstacle placed along the line, the relief's profile under it */
const resultOf = (
  host: Pick<SightHost, 'elevationAt'>,
  ends: LineOfSightEnds,
  {
    fraction,
    distance,
    visible,
    altitudes: [start, end],
  }: { fraction: number; distance: number; visible: boolean; altitudes: [number, number] },
): LineOfSightResult => {
  const [fromLon, fromLat, , toLon, toLat] = numbersOf(ends);
  const at = (f: number): LonLat => [fromLon + (toLon - fromLon) * f, fromLat + (toLat - fromLat) * f];
  // The line's altitude from its ends' (the engine's: their heights over the surfaces drawn under them)
  const lineAt = (f: number) => start + (end - start) * f;
  const profile = Array.from({ length: PROFILE }, (_, i): SightProfilePoint => {
    const f = i / (PROFILE - 1);

    return { distance: distance * f, ground: host.elevationAt(at(f)), line: lineAt(f) };
  });

  if (visible || !Number.isFinite(fraction)) return { visible, distance, altitudes: [start, end], profile };

  const lonLat = at(fraction);
  const ground = host.elevationAt(lonLat);

  return {
    visible,
    distance,
    obstacle: {
      lonLat,
      height: ground === undefined ? undefined : lineAt(fraction) - ground,
      distance: distance * fraction,
    },
    altitudes: [start, end],
    profile,
  };
};

/** A line of sight drawn: green up to the first surface in the way, red past it; measured again as the tiles arrive */
export class LineOfSight {
  private ends: LineOfSightEnds;
  private readonly host: SightHost;
  /** The colors (RGB 0-1) and the width the engine takes */
  readonly style: { visible: number[]; hidden: number[]; width: number };

  /** @internal */
  constructor(host: SightHost, options: LineOfSightOptions) {
    this.host = host;
    this.ends = { from: options.from, to: options.to };
    this.style = {
      visible: rgb(options.visibleColor ?? '#2f9e44'),
      hidden: rgb(options.hiddenColor ?? '#e03131'),
      width: options.width ?? 3,
    };
  }

  /** Moves its ends */
  setEnds(ends: LineOfSightEnds): void {
    this.ends = ends;
    this.host.drawSights();
  }

  /** What it measures: once the engine has, a frame or two from now (rejected after `timeout` milliseconds) */
  measure({ timeout = 5000 } = {}): Promise<LineOfSightResult> {
    return measureSight(this.host, this.ends, timeout);
  }

  /** Takes it off the map */
  remove(): void {
    this.host.forget(this);
    this.host.drawSights();
  }

  /** @internal Its ends, colors and width, as the engine takes them (`setSightLines`) */
  numbers(): number[] {
    return [...numbersOf(this.ends), ...this.style.visible, ...this.style.hidden, this.style.width];
  }
}

/** Gives the engine `lines`, none taking the drawn lines off */
export const drawSights = (engine: Engine, lines: readonly LineOfSight[]): void => {
  engine.setSightLines(Float64Array.from(lines.flatMap((line) => line.numbers())));
};

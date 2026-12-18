/** Lines of sight (`GeoMap.lineOfSight`, `GeoMap.addLineOfSight`): the page's side of them. The engine measures a
 * line (the solid scene's depth drawn from the one looking at the other, read back a frame or two later) and builds
 * its result, the first surface in the way and the relief's profile under it (`isard_analysis::visibility::sight`,
 * whose objects are generated into `types.api.ts`); here the wait for that measure, and the lines drawn, given to the
 * engine again in a new engine. */

import type { LineOfSightEnds, LineOfSightOptions, LineOfSightResult } from '../types.api.ts';
import type { Engine } from '../wasm/isard_webgpu.js';

/** A point of a line of sight: where it stands, and metres above the ground (a roof's height, an eye's) */
export type SightPoint = [lon: number, lat: number, height?: number];

/** @internal What a line of sight needs of its map */
export interface SightHost {
  engine(): Engine;
  requestRender(): void;
  /** Resolves once everything in view is loaded and drawn (the relief along the lines drawn among it) */
  whenIdle(): Promise<void>;
  /** Gives the engine the lines drawn, the map's all */
  drawSights(): void;
  /** Forgets a removed line */
  forget(line: LineOfSight): void;
}

/** Measures the line between `ends` once the map has loaded what it was loading (the relief along a line drawn, off
 * the view too: the measure is the one the line will keep), at most half of `timeout` (a map that never rests: a video
 * playing), then once the engine has (a frame or two): rejected after `timeout` milliseconds */
export const measureSight = async (
  host: Pick<SightHost, 'engine' | 'requestRender' | 'whenIdle'>,
  ends: LineOfSightEnds,
  timeout = 5000,
): Promise<LineOfSightResult> => {
  const until = performance.now() + timeout;

  await Promise.race([host.whenIdle(), new Promise((resolve) => setTimeout(resolve, timeout / 2))]);

  for (;;) {
    const measured: LineOfSightResult | undefined = host.engine().lineOfSight(ends);

    if (measured) return measured;
    if (performance.now() >= until) throw new Error('isard: the line of sight was not measured in time');

    host.requestRender();
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
};

/** A line of sight drawn: green up to the first surface in the way, red past it; measured again as the tiles arrive */
export class LineOfSight {
  private readonly host: SightHost;
  /** @internal Its ends, colors and width, as the engine takes them (`setSightLines`) */
  options: LineOfSightOptions;

  /** @internal */
  constructor(host: SightHost, options: LineOfSightOptions) {
    this.host = host;
    this.options = options;
  }

  /** Moves its ends */
  setEnds(ends: LineOfSightEnds): void {
    this.options = { ...this.options, from: ends.from, to: ends.to };
    this.host.drawSights();
  }

  /** What it measures: once the engine has, a frame or two from now (rejected after `timeout` milliseconds) */
  measure({ timeout = 5000 } = {}): Promise<LineOfSightResult> {
    return measureSight(this.host, this.options, timeout);
  }

  /** Takes it off the map */
  remove(): void {
    this.host.forget(this);
    this.host.drawSights();
  }
}

/** Gives the engine `lines`, none taking the drawn lines off */
export const drawSights = (engine: Engine, lines: readonly LineOfSight[]): void => {
  engine.setSightLines(lines.map((line) => line.options));
};

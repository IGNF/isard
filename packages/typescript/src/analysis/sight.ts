/** Lines of sight (`GeoMap.lineOfSight`, `GeoMap.addLineOfSight`): the page's side of them. The engine measures a
 * line (the solid scene's depth drawn from the one looking at the other, read back a frame or two later) and builds
 * its result, the first surface in the way and the relief's profile under it (`isard_analysis::visibility::sight`,
 * whose objects are generated into `types.api.ts`); here the wait for that measure, and the lines drawn, given to the
 * engine again in a new engine. */

import type { GeoMap } from '../map.ts';
import type { LineOfSightEnds, LineOfSightOptions, LineOfSightResult } from '../types.api.ts';

/** @internal What a line of sight needs of its map */
type SightMap = Pick<GeoMap, 'engine' | 'requestRender' | 'whenIdle' | 'sightLines'>;

/** @internal Measures the line between `ends` once the map has loaded what it was loading (the relief along a line
 * drawn, off the view too: the measure is the one the line will keep), at most half of `timeout` (a map that never
 * rests: a video playing), then once the engine has (a frame or two): rejected after `timeout` milliseconds */
export const lineOfSight = async (
  map: SightMap,
  ends: LineOfSightEnds,
  { timeout = 5000 }: { timeout?: number | undefined } = {},
): Promise<LineOfSightResult> => {
  const until = performance.now() + timeout;

  await Promise.race([map.whenIdle(), new Promise((resolve) => setTimeout(resolve, timeout / 2))]);

  for (;;) {
    const measured: LineOfSightResult | undefined = map.engine.lineOfSight(ends);

    if (measured) return measured;
    if (performance.now() >= until) throw new Error('isard: the line of sight was not measured in time');

    map.requestRender();
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
};

/** A line of sight drawn: green up to the first surface in the way, red past it; measured again as the tiles arrive */
export class LineOfSight {
  private readonly map: SightMap;
  /** @internal Its ends, colors and width, as the engine takes them (`setSightLines`) */
  options: LineOfSightOptions;

  /** @internal */
  constructor(map: SightMap, options: LineOfSightOptions) {
    this.map = map;
    this.options = options;
  }

  /** Moves its ends */
  setEnds(ends: LineOfSightEnds): void {
    const before = this.options;

    this.options = { ...before, from: ends.from, to: ends.to };
    try {
      drawSights(this.map);
    } catch (error) {
      // Refused: the line stays where it was
      this.options = before;
      throw error;
    }
  }

  /** What it measures: once the engine has, a frame or two from now (rejected after `timeout` milliseconds) */
  measure(options?: { timeout?: number | undefined }): Promise<LineOfSightResult> {
    return lineOfSight(this.map, this.options, options);
  }

  /** Takes it off the map */
  remove(): void {
    this.map.sightLines.delete(this);
    drawSights(this.map);
  }
}

/** @internal Gives the engine the map's lines, none taking the drawn lines off */
export const drawSights = ({ engine, sightLines }: SightMap): void => {
  engine.setSightLines([...sightLines].map((line) => line.options));
};

/** @internal Gives a new engine the map's lines; one it refuses (set while the GPU was lost, with no engine to refuse
 * it) is told to `refused` and taken off the map */
export const restoreSights = (map: SightMap, refused: (error: unknown) => void): void => {
  if (map.sightLines.size === 0) return;

  [...map.sightLines].forEach((line) => {
    try {
      map.engine.setSightLines([line.options]);
    } catch (error) {
      map.sightLines.delete(line);
      refused(error);
    }
  });
  drawSights(map);
};

/** @internal A line of sight put on the map, unless the engine refuses it */
export const addLineOfSight = (map: SightMap, options: LineOfSightOptions): LineOfSight => {
  const line = new LineOfSight(map, options);

  map.sightLines.add(line);
  try {
    drawSights(map);
  } catch (error) {
    map.sightLines.delete(line);
    throw error;
  }

  return line;
};

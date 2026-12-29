/** A GPU timing as `GeoMap.gpuTimings` gives it: the frame of the map it measured */
export interface FrameTiming {
  frame: number;
}

/**
 * Makes a reader that gives each GPU timing once. `GeoMap.gpuTimings` answers with its last timing until a newer one
 * comes, and the page asks at each of its frames: a map drawing less often than the page (`targetFrameRate`, a still
 * map) gives the same timing several times in a row.
 *
 * `profile.ts` runs it in the page, from its source text: it may use nothing outside its own body.
 */
export const eachTimingOnce = () => {
  let lastFrame: number | undefined;

  return <T extends FrameTiming>(timing: T | undefined): T | undefined => {
    if (!timing || timing.frame === lastFrame) return undefined;

    lastFrame = timing.frame;

    return timing;
  };
};

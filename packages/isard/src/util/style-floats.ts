/**
 * The floats of a feature's style in the engine (`setFeatureStyle`, `render::features::TEXELS`), for the page's
 * layers and the vector tiles' workers alike: what each holds.
 */

/** Floats per feature */
export const FLOATS = 32;

/** Where a feature's style holds what */
export const STYLE = {
  /** Its color (RGBA) at the first zoom of its range */
  color: 0,
  /** Its second color (RGBA): at the last zoom of its range, a circle's stroke's; a line's or a building's pattern
   * there instead (its place in the icon atlas, texels) */
  second: 4,
  /** Its size: four zooms, then its value at each (a line's width, a building's height, a circle's radius); a fill's
   * pattern's place in the icon atlas at its values */
  size: 8,
  /** Its second size, the same way (a line's offset, a building's base, a circle's stroke's width); a fill's pattern's
   * pixel ratio at its first zoom */
  size2: 16,
  /** The zooms it is drawn from and to */
  range: 24,
  /** A line's blur (CSS pixels) */
  blur: 26,
  /** A building's landmark flag, in a line's blur's place (1: drawn as a monument, no office windows, floodlit at
   * night) */
  landmark: 26,
  /** A line's or a building's pattern's pixel ratio */
  patternRatio: 27,
  /** A fill's pattern by its name's index past one, the page putting its place instead (not kept by the engine) */
  fillPattern: 28,
  /** A line's or a building's, the same way */
  linePattern: 29,
} as const;

/**
 * The floats of a feature's style in the engine (`setFeatureStyle`, `isard_graphic_engine::renderer::feature_tables::FLOATS`), for the page's
 * feature layers (lines, circles, fills, extrusions): what each holds. A vector tile's features are styled apart, per
 * primitive, by the vector tiles module (`isard_data::style`).
 */

/** Floats per feature */
export const FLOATS = 32;

/** Where a feature's style holds what */
export const STYLE = {
  /** Its color (RGBA) */
  color: 0,
  /** Its second color (RGBA): a circle's stroke's */
  second: 4,
  /** Its size: four zooms, then its value at each (a line's width, a building's height, a circle's radius) */
  size: 8,
  /** Its second size, the same way (a building's base, a circle's stroke's width) */
  size2: 16,
} as const;

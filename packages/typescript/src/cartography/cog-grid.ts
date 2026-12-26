/**
 * The grid of a Cloud-Optimized GeoTIFF, for the engine to plan its tiles: read on the page by the archives module
 * (`archives.ts`, which reads the tiles in the workers too), with the colors of its values, asked of the engine, which
 * opens the grid.
 */

import { loadedEngine } from '../engine-loader.ts';
import { type CrsLike, forwardMany, getCrs, inverseMany } from '../geodesy/geodesy.api.ts';
import type { Ramp } from '../util/color.ts';
import { cogValueRange, describeCog } from '../wasm/isard_archives.js';
import { withArchives } from './archives.ts';

/** 256 RGBA texels of a ramp over its value range, and that range */
export const rampTexels = (ramp: Ramp): { rgba: Uint8Array; min: number; max: number } => {
  const values = ramp.map(([value]) => value);

  return {
    rgba: loadedEngine().rampColors(
      Float64Array.from(values),
      ramp.map(([, color]) => color),
    ),
    min: ramp.length > 0 ? Math.min(...values) : 0,
    max: ramp.length > 0 ? Math.max(...values) : 1,
  };
};

/** The colors of a COG of one sample without a ramp: grey between the least and greatest values of its coarsest
 * level */
const greyOverValues = async (url: string) => {
  const range = await withArchives(url, () => cogValueRange(url));

  return (
    range &&
    rampTexels([
      [range[0], '#000000'],
      [range[1], '#ffffff'],
    ])
  );
};

/**
 * The grid of a COG as the engine takes it (`addRaster`'s `grid`, `setTerrain`'s `cogs`): read from the file's head
 * with its first tile (`open`, the file's URL absolute), its CRS's conversions the geodesy module's (`crs`, else the
 * CRS of the EPSG code its keys give), one sample colored by `ramp` (else grey; a relief reads its values: `false`)
 */
export const cogGrid = ({ crs, ramp }: { crs?: CrsLike | undefined; ramp?: Ramp | undefined | false }) => ({
  open: async (url: string) => {
    const cog = await withArchives(url, () => describeCog(url));
    const named = crs ?? (cog.epsg === undefined ? undefined : `EPSG:${cog.epsg}`);

    if (named === undefined) throw new Error(`isard: the CRS of ${url} is one of its own: give it (crs)`);

    const resolved = getCrs(named);
    const grey = ramp === undefined && cog.takesColors ? await greyOverValues(url) : undefined;
    const colors = ramp ? rampTexels(ramp) : grey;

    return {
      ids: cog.ids,
      numbers: cog.numbers,
      extent: cog.extent,
      ...(colors ? { colors } : {}),
      forward: (points: Float64Array) => forwardMany(resolved, points),
      inverse: (points: Float64Array) => inverseMany(resolved, points),
    };
  },
});

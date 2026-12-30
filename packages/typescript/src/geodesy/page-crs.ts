/**
 * The page's CRS as the engine asks for it (a point cloud's files, `addPointCloud`'s `crs`): the engine's module holds
 * no geodesy tables, so a file's coordinates are taken back to longitudes and latitudes by the geodesy module, a batch
 * of points at a time
 */

import {
  type ApplicationCrs,
  type Crs,
  type CrsLike,
  epsgCode,
  getCrs,
  inverseMany,
  isKnownCrs,
} from '../generated/geodesy/geodesy.ts';

/** A file's CRS as the engine takes it: its x, y pairs back to longitudes, latitudes (degrees), and its EPSG code */
export interface PageCrs {
  inverse(xy: Float64Array): Float64Array;
  /** The EPSG code it is, if one (the geoid's default: Lambert-93, the CC zones) */
  code?: number;
}

/** A CRS's inverse over a batch of x, y pairs, the pairs given left as they are */
const inverseOf =
  (crs: Crs | ApplicationCrs) =>
  (xy: Float64Array): Float64Array => {
    const out = xy.slice();

    inverseMany(crs, out);

    return out;
  };

/**
 * The page's CRS of a file, asked by the engine for each file (it reads the file's WKT itself:
 * `isard_geodesy::file_crs`): `crs` if given, else the CRS registered (`registerCrs`) or built in that the file's EPSG
 * code names; undefined for an unknown one. The engine gives the file's WKT first, which it has already tried itself
 */
export const pageCrs =
  (crs?: CrsLike) =>
  (_wkt: string | undefined, code: number | undefined): PageCrs | undefined => {
    if (crs !== undefined) {
      const named = typeof crs === 'string' ? epsgCode(crs) : undefined;

      return { inverse: inverseOf(getCrs(crs)), ...(named === undefined ? {} : { code: named }) };
    }

    if (code === undefined) return undefined;

    const name = `EPSG:${code}`;

    return isKnownCrs(name) ? { inverse: inverseOf(getCrs(name)), code } : undefined;
  };

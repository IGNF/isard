/**
 * The CRS of a WKT definition (a Shapefile's or a GeoPackage's `.prj`): read by the texts module (`readWkt`), its
 * projection made by the geodesy module (`lambertConformalConic`, `transverseMercator`), two modules compiled apart
 * (`geodesy/module.ts`), hence this function written here and not generated.
 */

import {
  type ApplicationCrs,
  type CrsLike,
  isKnownCrs,
  lambertConformalConic,
  readWkt,
  transverseMercator,
} from '../generated/geodesy/geodesy.ts';

/** Longitudes and latitudes written latitude first */
const LAT_LON: ApplicationCrs = { forward: ([lon, lat]) => [lat, lon], inverse: ([lat, lon]) => [lon, lat] };

/**
 * The CRS of a WKT definition (a Shapefile's or a GeoPackage's `.prj`, OGC or ESRI flavour), read by the geodesy
 * module (`isard_geodesy::file_crs`): its EPSG code when it names one, else a Lambert Conformal Conic or a Transverse
 * Mercator made from its parameters, Web Mercator by its ESRI name, longitudes and latitudes for a geographic CRS on
 * WGS 84's datum. Read longitude first whatever its axes say (a GeoPackage's coordinates are x then y); `axisOrder`
 * honours them (a WFS's output in EPSG:4326, the IGN's shapefiles latitude first as their `.prj` says). Undefined for
 * one it cannot place (`registerCrs` names it): a datum other than WGS 84's (ED50, OSGB36, the NTF), a unit other than
 * the metre (US feet), another method
 */
export const crsOfWkt = (wkt: string, options: { axisOrder?: boolean } = {}): CrsLike | undefined => {
  const read = readWkt(wkt);

  if (read.code !== undefined) {
    const name = `EPSG:${read.code}`;

    // The axes of longitudes and latitudes isard places: a datum it does not know stays refused, whatever its axes
    return options.axisOrder && read.latitudeFirst && isKnownCrs(name) ? LAT_LON : name;
  }
  if (read.method === 'conic') return lambertConformalConic(read);

  return read.method === 'transverse' ? transverseMercator(read) : undefined;
};

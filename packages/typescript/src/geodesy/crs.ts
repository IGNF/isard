/**
 * Coordinate reference systems of the data: a CRS turns longitudes and latitudes (degrees) into its coordinates
 * (`forward`) and back (`inverse`). The map stays in Web Mercator (or the globe): data in another CRS is reprojected
 * into it, as rasters (see `TileGrid`) or as GeoJSON (`reproject`).
 *
 * Built in, computed by the geodesy module (`crates/domain/geodesy`: the engine's and the command line's projections, one
 * implementation; `geodesy/module.ts`), exact to a micrometre against PROJ: EPSG:4326 (and the geographic ETRS89, RGF93), EPSG:3857, Lambert-93
 * (EPSG:2154), the nine conic zones CC42 to CC50 (EPSG:3942 to 3950), the UTM zones of WGS 84 (EPSG:32601 to 32660
 * north, 32701 to 32760 south) and of ETRS89 (EPSG:25828 to 25838), the French overseas territories' grids (the
 * Antilles' RGAF09 UTM 20 N, EPSG:5490; French Guiana's RGFG95 UTM 22 N, 2972; Réunion's RGR92 UTM 40 S, 2975;
 * Mayotte's RGM04 UTM 38 S, 4471; Saint Pierre and Miquelon's RGSPM06 UTM 21 N, 4467), the polar stereographic grids
 * (NSIDC's north, EPSG:3413; the Arctic's, 3995; the Antarctic's, 3031; the UPS, 32661 and 32761). WGS 84, ETRS89 and RGF93 are taken as one datum:
 * they differ by less than a metre. Any other CRS is plugged in as an object with `forward` and `inverse`, such as
 * `proj4('EPSG:27572')`, directly or by name through `registerCrs`.
 */

import type { Feature, FeatureCollection, FeatureData, Geometry, Position } from '../util/geojson.ts';
import { isRecord } from '../util/guards.ts';
import { areaOfUse as moduleAreaOfUse } from '../wasm/isard_geodesy.js';
import { epsgCode, readWkt } from './geodesy.api.ts';
import { Converter, geodesy, lastPoint } from './module.ts';

/** A CRS: longitudes and latitudes (degrees) to its coordinates (x east, y north), and back. A converter of proj4
 * (`proj4('EPSG:2154')`) is one */
export interface Crs {
  forward(lonLat: [number, number]): readonly number[];
  inverse(xy: [number, number]): readonly number[];
}

/** A CRS by name (`'EPSG:2154'`, `'urn:ogc:def:crs:EPSG::2154'`, `'CRS:84'`…; built in or registered), or itself */
export type CrsLike = string | Crs;

/** An ellipsoid: semi-major axis (metres) and flattening */
type Ellipsoid = [a: number, f: number];
const GRS80: Ellipsoid = [6378137, 1 / 298.257222101];
const WGS84: Ellipsoid = [6378137, 1 / 298.257223563];

/** A CRS computed by the geodesy module: a point at a time, or arrays of them in one call (`forwardMany`) */
interface Converted extends Crs {
  readonly converter: Converter;
}

const isConverted = (crs: Crs): crs is Converted => 'converter' in crs && crs.converter instanceof Converter;

/** A CRS on a converter of the geodesy module */
const converted = (converter: Converter): Converted => ({
  converter,
  forward: ([lon, lat]) => {
    converter.forward(lon, lat);

    const out = lastPoint();

    return [out[0] ?? Number.NaN, out[1] ?? Number.NaN];
  },
  inverse: ([x, y]) => {
    converter.inverse(x, y);

    const out = lastPoint();

    return [out[0] ?? Number.NaN, out[1] ?? Number.NaN];
  },
});

/**
 * Lambert Conformal Conic with two standard parallels, or one where they are equal (EPSG method 9802), angles in
 * degrees: the projection of Lambert-93 and of the CC zones, and of many national grids
 */
export const lambertConformalConic = (p: {
  /** Semi-major axis (metres) and flattening (default GRS80) */
  ellipsoid?: [a: number, f: number];
  lat0: number;
  lon0: number;
  lat1: number;
  lat2: number;
  x0: number;
  y0: number;
}): Crs => {
  const [a, f] = p.ellipsoid ?? GRS80;

  geodesy();

  return converted(Converter.lcc(a, f, p.lat0, p.lon0, p.lat1, p.lat2, p.x0, p.y0));
};

/**
 * Polar stereographic, angles in degrees: of a standard parallel `latTs` (its scale true there; EPSG method 9829,
 * variant B: NSIDC's north, the Arctic's, the Antarctic's grids), or of a scale `k0` at the pole (9810, variant A: the
 * Universal Polar Stereographic's). North of the pole of `north`, x east along the meridian 90° east of `lon0`, y north
 * along the one 180° from it (south: along `lon0`)
 */
export const polarStereographic = (p: {
  /** Semi-major axis (metres) and flattening (default WGS 84) */
  ellipsoid?: [a: number, f: number];
  north: boolean;
  /** The standard parallel (variant B), else `k0` */
  latTs?: number;
  /** The scale at the pole (variant A) */
  k0?: number;
  lon0: number;
  x0: number;
  y0: number;
}): Crs => {
  const [a, f] = p.ellipsoid ?? WGS84;

  geodesy();

  return converted(Converter.polar(a, f, p.north, p.latTs ?? Number.NaN, p.k0 ?? 1, p.lon0, p.x0, p.y0));
};

/**
 * Transverse Mercator (EPSG method 9807) by Krüger's series to the sixth order (Karney, 2011), angles in degrees:
 * exact to the tenth of a millimetre within 4000 km of the central meridian. The projection of the UTM zones
 */
export const transverseMercator = (p: {
  /** Semi-major axis (metres) and flattening (default GRS80) */
  ellipsoid?: [a: number, f: number];
  lon0: number;
  /** Scale on the central meridian */
  k0: number;
  x0: number;
  y0: number;
}): Crs => {
  const [a, f] = p.ellipsoid ?? GRS80;

  geodesy();

  return converted(Converter.tm(a, f, p.lon0, p.k0, p.x0, p.y0));
};

/** Longitudes and latitudes themselves */
const GEOGRAPHIC: Crs = {
  forward: ([lon, lat]) => [lon, lat],
  inverse: ([x, y]) => [x, y],
};

/** The numbers the geodesy module converts in one call (32 768 points, 512 KB): an array is copied into its memory
 * and back, a part at a time, so that its memory, which never shrinks, stays this small whatever the data */
const CHUNK = 65_536;

/** An array of points a part at a time, each `CHUNK` numbers at most and whole points of `stride` numbers */
const inChunks = (points: Float64Array, stride: number, convert: (chunk: Float64Array) => void): void => {
  const size = CHUNK - (CHUNK % stride);

  for (let at = 0; at < points.length; at += size) convert(points.subarray(at, Math.min(points.length, at + size)));
};

/**
 * Points (x, y pairs, or `stride` numbers each, the rest left alone) of a CRS converted in place: longitudes and
 * latitudes to its coordinates. One call to the geodesy module for all of them for a CRS it computes (a point at a
 * time for an application's)
 */
export const forwardMany = (crs: Crs, points: Float64Array, stride = 2): void => {
  if (crs === GEOGRAPHIC) return;
  if (isConverted(crs)) {
    inChunks(points, stride, (chunk) => {
      crs.converter.forwardMany(chunk, stride);
    });

    return;
  }
  for (let i = 0; i + 1 < points.length; i += stride) {
    const [x = Number.NaN, y = Number.NaN] = crs.forward([points[i] ?? 0, points[i + 1] ?? 0]);

    points[i] = x;
    points[i + 1] = y;
  }
};

/** Points of a CRS converted in place: its coordinates to longitudes and latitudes (`forwardMany`'s inverse) */
export const inverseMany = (crs: Crs, points: Float64Array, stride = 2): void => {
  if (crs === GEOGRAPHIC) return;
  if (isConverted(crs)) {
    inChunks(points, stride, (chunk) => {
      crs.converter.inverseMany(chunk, stride);
    });

    return;
  }
  for (let i = 0; i + 1 < points.length; i += stride) {
    const [lon = Number.NaN, lat = Number.NaN] = crs.inverse([points[i] ?? 0, points[i + 1] ?? 0]);

    points[i] = lon;
    points[i + 1] = lat;
  }
};

/** The meridians' convergence of a built-in CRS at a longitude and latitude (degrees, its grid's north clockwise from
 * the true north), exactly; undefined for another CRS */
export const convergenceOf = (crs: Crs, [lon, lat]: readonly [number, number]): number | undefined => {
  if (crs === GEOGRAPHIC) return 0;

  return isConverted(crs) ? crs.converter.convergence(lon, lat) : undefined;
};

/** The CRSs registered by the application, by name */
const registered = new Map<string, Crs>();
/** The built-in CRSs made so far, by EPSG code (undefined: not built in) */
const made = new Map<number, Crs | undefined>();

/**
 * Where a built-in CRS is meant to be used, as the EPSG registry gives it: `[west, south, east, north]` in degrees
 * (Lambert-93's: mainland France and Corsica). Undefined for a CRS without one, a registered one, or an object
 */
export const areaOfUse = (crs: CrsLike): [west: number, south: number, east: number, north: number] | undefined => {
  if (typeof crs !== 'string' || registered.has(normalize(crs))) return undefined;

  const code = epsgCode(crs);
  const [west, south, east, north] = (code === undefined ? undefined : moduleAreaOfUse(code)) ?? [];

  return west === undefined || south === undefined || east === undefined || north === undefined
    ? undefined
    : [west, south, east, north];
};

/** The geographic codes: WGS 84, ETRS89, RGF93 (taken as one datum) */
const GEOGRAPHIC_CODES = new Set([4326, 4258, 4171]);

/** A built-in CRS by EPSG code (made once); undefined if not built in */
const builtin = (code: number): Crs | undefined => {
  if (GEOGRAPHIC_CODES.has(code)) return GEOGRAPHIC;

  const known = made.get(code);

  if (known !== undefined || made.has(code)) return known;

  geodesy();

  const converter = Converter.epsg(code);
  const crs = converter && converted(converter);

  made.set(code, crs);

  return crs;
};

/** Whether a CRS name is longitudes and latitudes (needs no reprojection) */
export const isGeographic = (name: string): boolean => {
  const code = epsgCode(name);

  return !registered.has(normalize(name)) && code !== undefined && builtin(code) === GEOGRAPHIC;
};

/** Whether a CRS name is known: registered, or built in */
export const isKnownCrs = (name: string): boolean => {
  const code = epsgCode(name);

  return registered.has(normalize(name)) || (code !== undefined && builtin(code) !== undefined);
};

/** Whether a CRS name is built in and not registered: the workers know it (they do not see those registered) */
export const isBuiltInCrs = (name: string): boolean => {
  const code = epsgCode(name);

  return !registered.has(normalize(name)) && code !== undefined && builtin(code) !== undefined;
};

const normalize = (name: string) => {
  const code = epsgCode(name);

  return code === undefined ? name.trim().toUpperCase() : `EPSG:${code}`;
};

/**
 * Names a CRS for every place that takes one (`registerCrs('EPSG:27572', proj4('EPSG:27572'))`): the `crs` of a tile
 * grid, the `crs` member of GeoJSON, `reproject`. A registered name wins over a built-in one
 */
export const registerCrs = (name: string, crs: Crs): void => {
  registered.set(normalize(name), crs);
};

/** The CRS of a name (registered or built in), or the CRS given; throws for an unknown name */
export const getCrs = (crs: CrsLike): Crs => {
  if (typeof crs !== 'string') return crs;

  const found = registered.get(normalize(crs));

  if (found) return found;

  const code = epsgCode(crs);

  const c = code === undefined ? undefined : builtin(code);

  if (c) return c;
  throw new Error(`isard: unknown CRS ${crs}: registerCrs('${crs}', proj4('${crs}')) names it`);
};

/** Longitudes and latitudes written latitude first */
const LAT_LON: Crs = { forward: ([lon, lat]) => [lat, lon], inverse: ([lat, lon]) => [lon, lat] };

/**
 * The CRS of a WKT definition (a Shapefile's or a GeoPackage's `.prj`, OGC or ESRI flavour), read by the geodesy
 * module (`isard_geodesy::file_crs`): its EPSG code when it names one, else a Lambert Conformal Conic or a Transverse
 * Mercator made from its parameters, Web Mercator by its ESRI name, longitudes and latitudes for a geographic CRS on
 * WGS 84's datum. Read longitude first whatever its axes say (a GeoPackage's coordinates are x then y); `axisOrder`
 * honours them (a WFS's output in EPSG:4326, the IGN's shapefiles latitude first as their `.prj` says). Undefined for one it cannot place (`registerCrs` names it): a datum
 * other than WGS 84's (ED50, OSGB36, the NTF), a unit other than the metre (US feet), another method
 */
export const crsOfWkt = (wkt: string, options: { axisOrder?: boolean } = {}): CrsLike | undefined => {
  const read = readWkt(wkt);
  const ellipsoid: [number, number] = [read.a, read.f];

  if (options.axisOrder && read.latitudeFirst) return LAT_LON;
  if (read.code !== undefined) return `EPSG:${read.code}`;
  if (read.method === 'conic') {
    const { lat0, lon0, lat1, lat2, x0, y0 } = read;

    return lambertConformalConic({ ellipsoid, lat0, lon0, lat1, lat2, x0, y0 });
  }

  return read.method === 'transverse'
    ? transverseMercator({ ellipsoid, lon0: read.lon0, k0: read.k0, x0: read.x0, y0: read.y0 })
    : undefined;
};

/** The name in the legacy `crs` member of GeoJSON (`{ type: 'name', properties: { name } }`), if any */
export const crsOf = (data: unknown): string | undefined => {
  const member = isRecord(data) ? data.crs : undefined;
  const properties = isRecord(member) ? member.properties : undefined;
  const name = isRecord(properties) ? properties.name : undefined;

  return typeof name === 'string' ? name : undefined;
};

/** A geometry with its positions mapped */
const mapGeometry = (g: Geometry, f: (p: Position) => Position): Geometry => {
  switch (g.type) {
    case 'Point':
      return { type: g.type, coordinates: f(g.coordinates) };
    case 'MultiPoint':
    case 'LineString':
      return { type: g.type, coordinates: g.coordinates.map(f) };
    case 'MultiLineString':
    case 'Polygon':
      return { type: g.type, coordinates: g.coordinates.map((line) => line.map(f)) };
    case 'MultiPolygon':
      return { type: g.type, coordinates: g.coordinates.map((poly) => poly.map((line) => line.map(f))) };
    case 'GeometryCollection':
      return { type: g.type, geometries: g.geometries.map((child) => mapGeometry(child, f)) };
  }
};

/** Each position of a geometry, in `mapGeometry`'s order */
const visit = (g: Geometry, f: (p: Position) => void): void => {
  switch (g.type) {
    case 'Point':
      f(g.coordinates);
      break;
    case 'MultiPoint':
    case 'LineString':
      g.coordinates.forEach(f);
      break;
    case 'MultiLineString':
    case 'Polygon':
      g.coordinates.forEach((line) => {
        line.forEach(f);
      });
      break;
    case 'MultiPolygon':
      g.coordinates.forEach((poly) => {
        poly.forEach((line) => {
          line.forEach(f);
        });
      });
      break;
    case 'GeometryCollection':
      g.geometries.forEach((child) => {
        visit(child, f);
      });
  }
};

/**
 * GeoJSON in `from` (default: the CRS its `crs` member names) as GeoJSON in longitudes and latitudes, for the feature
 * layers: `map.addFills({ data: reproject(parcels, 'EPSG:2154') })`. The features are copied with new geometries, their
 * properties shared; altitudes are kept. Data without a CRS, or in longitudes and latitudes, comes back as it is.
 * The feature layers do this by themselves for a collection whose `crs` member names its CRS (a WFS's output in
 * EPSG:2154)
 */
export const reproject = <P>(data: FeatureData<P>, from?: CrsLike): FeatureCollection<P> => {
  const featuresOf = (): Feature<P>[] => {
    if (Array.isArray(data)) return data;
    if (data.type === 'FeatureCollection') return data.features;

    return [data];
  };
  const features = featuresOf();
  const source = from ?? crsOf(data);

  if (source === undefined || (typeof source === 'string' && isGeographic(source))) {
    return { type: 'FeatureCollection', features };
  }

  const crs = getCrs(source);
  const geometries = features.flatMap((feature) => (feature.geometry ? [feature.geometry] : []));
  // Every position in one array, converted in one call, then the geometries made again from it
  let count = 0;

  geometries.forEach((g) => {
    visit(g, () => {
      count += 1;
    });
  });

  const xy = new Float64Array(2 * count);
  let k = 0;

  geometries.forEach((g) => {
    visit(g, (p) => {
      xy[k] = p[0];
      xy[k + 1] = p[1];
      k += 2;
    });
  });
  inverseMany(crs, xy);
  k = 0;

  const f = (p: Position): Position => {
    const [lon = Number.NaN, lat = Number.NaN] = [xy[k], xy[k + 1]];

    k += 2;

    return p.length > 2 ? [lon, lat, ...p.slice(2)] : [lon, lat];
  };

  return {
    type: 'FeatureCollection',
    features: features.map(
      (feature): Feature<P> => ({
        ...feature,
        geometry: feature.geometry && mapGeometry(feature.geometry, f),
      }),
    ),
  };
};

/** WGS 84's first eccentricity squared */
const WGS84_E2 = 0.006694379990141317;

/**
 * The bearing (degrees, clockwise from true north) at which a projected CRS's grid north points up at a position:
 * its meridian convergence there (Lambert-93: 0 on the 3° E meridian, some -5.4° at Brest and 3.4° at Strasbourg), as
 * PROJ gives it (`tests/fixtures/crs.json`) and the command line turns panoramas by (`isard attitudes`)
 */
export const gridNorth = (crs: CrsLike, [lon, lat]: [number, number]): number => {
  const c = getCrs(crs);
  // A built-in CRS's, exactly (the geodesy module); another's from a step of its grid
  const exact = convergenceOf(c, [lon, lat]);

  if (exact !== undefined) return exact;

  const [x = 0, y = 0] = c.forward([lon, lat]);
  // Ten metres of the CRS's north either side, back to longitudes and latitudes; in metres of the ground on the
  // ellipsoid, a degree of longitude the parallel's radius N cos φ, one of latitude the meridian's M:
  // N / M = (1 - e² sin² φ) / (1 - e²)
  const [lon1 = lon, lat1 = lat] = c.inverse([x, y - 10]);
  const [lon2 = lon, lat2 = lat] = c.inverse([x, y + 10]);
  const sin = Math.sin((lat * Math.PI) / 180);
  const east = ((lon2 - lon1) * Math.cos((lat * Math.PI) / 180) * (1 - WGS84_E2 * sin * sin)) / (1 - WGS84_E2);
  const north = lat2 - lat1;

  return (Math.atan2(east, north) * 180) / Math.PI;
};

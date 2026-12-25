/**
 * GeoJSON in another CRS reprojected to longitudes and latitudes, for the feature layers: every position in one array,
 * converted in one call (`inverseMany`), then the geometries made again from it. The data trade's (GeoJSON read in
 * columns, slice 17, will take it over); the CRSs themselves are the geodesy module's (`geodesy/geodesy.api.ts`).
 */

import {
  type ApplicationCrs,
  type Crs,
  type CrsLike,
  getCrs,
  inverseMany,
  isGeographic,
} from '../geodesy/geodesy.api.ts';
import type { Feature, FeatureCollection, FeatureData, Geometry, Position } from '../util/geojson.ts';
import { isRecord } from '../util/guards.ts';

/** The name in the legacy `crs` member of GeoJSON (`{ type: 'name', properties: { name } }`), if any */
export const crsOf = (data: unknown): string | undefined => {
  const member = isRecord(data) ? data.crs : undefined;
  const properties = isRecord(member) ? member.properties : undefined;
  const name = isRecord(properties) ? properties.name : undefined;

  return typeof name === 'string' ? name : undefined;
};

/** The CRS to convert positions from; undefined for longitudes and latitudes, which none or a geographic one names */
export const projectedCrs = (crs: CrsLike | undefined): Crs | ApplicationCrs | undefined =>
  crs === undefined || (typeof crs === 'string' && isGeographic(crs)) ? undefined : getCrs(crs);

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
  const source = projectedCrs(from ?? crsOf(data));

  if (!source) return { type: 'FeatureCollection', features };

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
  inverseMany(source, xy);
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

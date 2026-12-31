/** GeoJSON, the parts isard reads: positions, geometries, features and their collections (in the page and in the
 * workers) */

import { isRecord } from './guards.ts';

export type Position = [lon: number, lat: number, ...rest: number[]];
export type Geometry =
  | { type: 'Point'; coordinates: Position }
  | { type: 'MultiPoint'; coordinates: Position[] }
  | { type: 'LineString'; coordinates: Position[] }
  | { type: 'MultiLineString'; coordinates: Position[][] }
  | { type: 'Polygon'; coordinates: Position[][] }
  | { type: 'MultiPolygon'; coordinates: Position[][][] }
  | { type: 'GeometryCollection'; geometries: Geometry[] };
export type Properties = Record<string, unknown>;
export interface Feature<P = Properties> {
  type: 'Feature';
  geometry: Geometry | null;
  properties: P;
  id?: string | number;
}
export interface FeatureCollection<P = Properties> {
  type: 'FeatureCollection';
  features: Feature<P>[];
  /** The CRS of the coordinates, a legacy member (GeoJSON of 2008, the output of a WFS in another CRS): the feature
   * layers reproject a collection that names one (see `reproject`) */
  crs?: { type: 'name'; properties: { name: string } };
}
/** What a feature layer takes: a collection, its features, one feature, or a geometry alone (a feature without
 * properties) */
export type FeatureData<P = Properties> = FeatureCollection<P> | Feature<P>[] | Feature<P> | Geometry;

const GEOMETRY_TYPES: ReadonlySet<unknown> = new Set<Geometry['type']>([
  'Point',
  'MultiPoint',
  'LineString',
  'MultiLineString',
  'Polygon',
  'MultiPolygon',
  'GeometryCollection',
]);

/** Whether a value is a GeoJSON geometry, by its type */
export const isGeometry = (value: unknown): value is Geometry => isRecord(value) && GEOMETRY_TYPES.has(value.type);

/** Whether data is a collection of features. Its features are not looked at: there may be a million */
export const isCollection = <P>(data: FeatureData<P>): data is FeatureCollection<P> => {
  const given: unknown = data;

  return isRecord(given) && given.type === 'FeatureCollection' && Array.isArray(given.features);
};

/** The features of data as given: a collection's, an array of them, one, or a geometry alone; an error for anything
 * else, which would draw nothing */
export const givenFeatures = <P>(data: FeatureData<P>): Feature<P>[] => {
  if (Array.isArray(data)) return data;
  if (isCollection(data)) return data.features;
  if (isGeometry(data)) return [{ type: 'Feature', geometry: data, properties: {} as P }];
  if (isRecord(data) && data.type === 'Feature') return [data];

  throw new Error(
    'isard: data: GeoJSON features expected (a URL: map.load({ type, data: url }); another file: { url, format })',
  );
};

/** Whether a value is GeoJSON features as the feature layers take them: a FeatureCollection, a Feature, an array of
 * them, or a geometry (a downloaded file checked before it is drawn) */
export const isFeatureData = (value: unknown): value is FeatureData => {
  if (Array.isArray(value)) return value.every((f) => isRecord(f) && f.type === 'Feature');
  if (!isRecord(value)) return false;

  return (
    isGeometry(value) ||
    value.type === 'Feature' ||
    (value.type === 'FeatureCollection' && Array.isArray(value.features))
  );
};

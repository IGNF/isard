/** GeoJSON, the parts isard reads: positions, geometries, features and their collections (in the page and in the
 * workers) */

import { isRecord } from '../util/guards.ts';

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
/** What a feature layer takes: a collection, its features, or one feature */
export type FeatureData<P = Properties> = FeatureCollection<P> | Feature<P>[] | Feature<P>;

/** Whether a value is GeoJSON features as the feature layers take them: a FeatureCollection, a Feature, or an array of
 * them (a downloaded file checked before it is drawn) */
export const isFeatureData = (value: unknown): value is FeatureData => {
  if (Array.isArray(value)) return value.every((f) => isRecord(f) && f.type === 'Feature');
  if (!isRecord(value)) return false;

  return value.type === 'Feature' || (value.type === 'FeatureCollection' && Array.isArray(value.features));
};

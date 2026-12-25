/**
 * GeoJSON geometries made from the flat arrays a reader gives (`isard_data::features::mixed_geometries`), each of its
 * own type: a GeoPackage's features, whose positions were converted to longitudes and latitudes in one call before.
 */

import type { Geometry, Position } from './features.ts';

/** Geometries one after the other: each one's type (WKB's) then its counts, from the outermost; the x, y and the height
 * of each position, NaN for one without */
export interface MixedGeometries {
  shapes: Uint32Array;
  positions: Float64Array;
  heights: Float64Array;
}

/** The geometries in their order, one a call: null for a feature without one */
export const geometriesOf = ({ shapes, positions, heights }: MixedGeometries): (() => Geometry | null) => {
  let shape = 0;
  let next = 0;

  const count = () => shapes[shape++] ?? 0;
  const position = (): Position => {
    const i = next++;
    const [x = Number.NaN, y = Number.NaN, z = Number.NaN] = [positions[2 * i], positions[2 * i + 1], heights[i]];

    return Number.isNaN(z) ? [x, y] : [x, y, z];
  };
  /** As many items as the next count says */
  const list = <T>(item: () => T): T[] => {
    const items: T[] = [];

    // For each position of a file: a loop
    for (let left = count(); left > 0; left -= 1) items.push(item());

    return items;
  };
  const line = () => list(position);
  const polygon = () => list(line);
  const geometry = (): Geometry | null => {
    switch (count()) {
      case 1:
        return { type: 'Point', coordinates: position() };
      case 2:
        return { type: 'LineString', coordinates: line() };
      case 3:
        return { type: 'Polygon', coordinates: polygon() };
      case 4:
        return { type: 'MultiPoint', coordinates: line() };
      case 5:
        return { type: 'MultiLineString', coordinates: polygon() };
      case 6:
        return { type: 'MultiPolygon', coordinates: list(polygon) };
      case 7:
        return { type: 'GeometryCollection', geometries: list(geometry).filter((g) => g !== null) };
      default:
        return null;
    }
  };

  return geometry;
};

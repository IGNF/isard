/** The tallest buildings of a BD TOPO collection (its WFS's GeoJSON), each with its footprint and its altitudes:
 * plain data and functions, for the examples that run isard in a page of their own too (React Native) */

/** The district searched: around the Opéra (west, south, east, north) */
export const DISTRICT: [number, number, number, number] = [2.325, 48.867, 2.338, 48.875];

/** The color of the building found, the others the layer's */
export const HIGHLIGHT = '#ff5a1f';

/** A building found: its BD TOPO id (`cleabs`, Bâtiments 3D's too), what it is used for, its height (m), its footprint
 * (west, south, east, north) and the altitudes (NGF-IGN69) of its ground and its roof */
export interface Tall {
  cleabs: string;
  use: string;
  height: number;
  bounds: [west: number, south: number, east: number, north: number];
  ground: number;
  roof: number;
}

const isRecord = (value: unknown): value is Record<string, unknown> => typeof value === 'object' && value !== null;

const isPosition = (value: unknown): value is [number, number] =>
  Array.isArray(value) && typeof value[0] === 'number' && typeof value[1] === 'number';

/** Every position of a geometry's coordinates, however deep they are nested (polygons, multipolygons) */
const positions = (coordinates: unknown): [number, number][] => {
  if (isPosition(coordinates)) return [coordinates];

  return Array.isArray(coordinates) ? coordinates.flatMap(positions) : [];
};

const number = (value: unknown): number | undefined => (typeof value === 'number' ? value : undefined);

/** A feature of the collection as a building, if it has an id, a height and its ground's altitude */
const buildingOf = (feature: unknown): Tall[] => {
  if (!isRecord(feature) || !isRecord(feature.properties) || !isRecord(feature.geometry)) return [];

  const { cleabs, usage_1: use, hauteur, altitude_minimale_sol, altitude_maximale_toit } = feature.properties;
  const [height, ground] = [number(hauteur), number(altitude_minimale_sol)];
  const all = positions(feature.geometry.coordinates);

  if (typeof cleabs !== 'string' || !height || ground === undefined || all.length === 0) return [];

  const lons = all.map(([lon]) => lon);
  const lats = all.map(([, lat]) => lat);

  return [
    {
      cleabs,
      use: typeof use === 'string' ? use : 'Unknown',
      height,
      bounds: [Math.min(...lons), Math.min(...lats), Math.max(...lons), Math.max(...lats)],
      ground,
      // The roof's altitude where the BD TOPO has one (not Paris yet), else its ground's and its height
      roof: number(altitude_maximale_toit) ?? ground + height,
    },
  ];
};

/** The `count` tallest buildings of a GeoJSON collection, tallest first */
export const tallestOf = (collection: unknown, count: number): Tall[] =>
  (isRecord(collection) && Array.isArray(collection.features) ? collection.features : [])
    .flatMap(buildingOf)
    .sort((a, b) => b.height - a.height)
    .slice(0, count);

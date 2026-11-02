/** The BD TOPO's buildings (its WFS's GeoJSON) as Find a building reads them: each with its footprint and the
 * altitudes of its ground and its roof; the one at an address. Plain data and functions, for the examples that run
 * isard in a page of their own too (React Native, Python) */

/** The color of the building found, the others the layer's */
export const HIGHLIGHT = '#ff5a1f';

/** A building: its BD TOPO id (`cleabs`, Bâtiments 3D's too), what it is used for, its height (m), its footprint
 * (west, south, east, north) and the altitudes (NGF-IGN69) of its ground and its roof */
export interface Building {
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

/** A feature as a building, if it has an id, a height and its ground's altitude */
const buildingOf = (feature: unknown): Building[] => {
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

/** The buildings of a GeoJSON collection */
export const buildingsOf = (collection: unknown): Building[] =>
  (isRecord(collection) && Array.isArray(collection.features) ? collection.features : []).flatMap(buildingOf);

/** The box searched around an address: some 15 metres each way (its point stands on the facade, by the street) */
export const around = ([lon, lat]: [number, number]): [number, number, number, number] => {
  const dlat = 15 / 111_320;
  const dlon = dlat / Math.cos((lat * Math.PI) / 180);

  return [lon - dlon, lat - dlat, lon + dlon, lat + dlat];
};

/** The building whose footprint's box is nearest a point (0 inside it) */
export const nearest = (buildings: Building[], [lon, lat]: [number, number]): Building | undefined =>
  buildings
    .map((building) => {
      const [west, south, east, north] = building.bounds;
      const dx = Math.max(west - lon, 0, lon - east);
      const dy = Math.max(south - lat, 0, lat - north);

      return { building, distance: dx * dx + dy * dy };
    })
    .sort((a, b) => a.distance - b.distance)[0]?.building;

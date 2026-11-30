import { clamp } from './math.ts';
/**
 * Web Mercator in [0, 1] across the world (y towards the south), for the page and the workers alike: the positions
 * sent to the engine, the tiles of a view, the flights, the label candidates of the vector tiles.
 */

/** Radians in a degree */
export const RAD = Math.PI / 180;

/** The Earth's circumference at the equator, metres (Web Mercator's sphere: WGS 84's major axis), rounded to the
 * millimetre: `isard-geodesy`'s `WEB_MERCATOR_WORLD` is the exact one, which the ported slices use */
export const EARTH_METRES = 40_075_016.686;

/** Metres in a degree of latitude (and of longitude at the equator), on that sphere */
export const METRES_PER_DEGREE = EARTH_METRES / 360;

/** The latitude where Web Mercator is square: the edges of the map */
const MAX_LAT = 85.051128779806589;

/** Mercator x of a longitude (degrees) */
export const mercatorX = (lon: number): number => {
  return (lon + 180) / 360;
};

/** Mercator y of a latitude (degrees), clamped to the edges of the map */
export const mercatorY = (lat: number): number => {
  const phi = clamp(lat, -MAX_LAT, MAX_LAT) * RAD;

  return 0.5 - Math.log(Math.tan(Math.PI / 4 + phi / 2)) / (2 * Math.PI);
};

/** Longitude (degrees) of a Mercator x */
export const longitude = (x: number): number => {
  return x * 360 - 180;
};

/** Latitude (degrees) of a Mercator y */
export const latitude = (y: number): number => {
  return (Math.atan(Math.sinh(Math.PI * (1 - 2 * y))) * 180) / Math.PI;
};

/** Mercator x, y of a longitude and latitude */
export const toMercator = ([lon, lat]: readonly [number, number, ...unknown[]]): [x: number, y: number] => {
  return [mercatorX(lon), mercatorY(lat)];
};

/** Longitude and latitude of a Mercator x, y */
export const fromMercator = ([x, y]: readonly [number, number]): [lon: number, lat: number] => {
  return [longitude(x), latitude(y)];
};

/** Metres per Mercator unit at a Mercator y (towards the south, [0, 1]): the circumference at its latitude (a roof's
 * slopes, a tile's cells run in metres). The vector tiles' buildings use `isard-geodesy`'s `web_mercator_metres_at`;
 * this copy serves the GeoJSON extrusions, the placed objects and the streets' wind until their slices */
export const metresAt = (y: number): number => EARTH_METRES * Math.cos(Math.atan(Math.sinh(Math.PI * (1 - 2 * y))));

/** Metres across a tile of level `z` and row `y` at its middle */
export const tileMetres = (z: number, y: number): number => metresAt((y + 0.5) / 2 ** z) / 2 ** z;

/** A tile's URL from its source's template: every {z}, {x} and {y} replaced (`z` a level, or a WMTS matrix's id) */
export const tileUrl = (template: string, z: number | string, x: number, y: number): string =>
  template.replaceAll('{z}', String(z)).replaceAll('{x}', String(x)).replaceAll('{y}', String(y));

/**
 * Gaussian splats of one file, placed by hand (`map.addSplats`): a scene captured in its own axes (a SOG file, PlayCanvas's
 * compressed splats), set on the globe at a position, turned and scaled. Drawn as a 3D Tiles layer of one tile, the file
 * its content, its root's transform the placement: the same loading, decoding workers, memory and drawing as the splats
 * of 3D Tiles.
 */

import type { Layer } from '../layers/layers.ts';

/** How a file of splats is placed (`map.addSplats`) */
export interface SplatsOptions {
  /** URL of the file: SOG (`.sog`, version 2) */
  url: string;
  /** Where the scene's origin stands: longitude, latitude (degrees), height over the ellipsoid (metres, 0 if left out) */
  position: [lon: number, lat: number, height?: number];
  /** Degrees the scene's x axis is turned by, clockwise as a compass turns (0: x east, 90: x south) */
  heading?: number;
  /** Metres a unit of the scene (1 by default) */
  scale?: number;
  /** The scene's up axis: `'y'` (glTF's, PlayCanvas's: the default), `'-y'` (the 3DGS trainers' and COLMAP's, y down) or
   * `'z'` */
  up?: 'y' | '-y' | 'z';
  /** The radius of the scene in its units, for the camera to know when it is in view (100 by default) */
  radius?: number;
  /** 0 to 1 */
  opacity?: number;
  /** Drawn under this layer */
  before?: Layer;
}

/** WGS 84: its major axis (metres) and its first eccentricity squared */
const [A, E2] = [6_378_137, (1 / 298.257223563) * (2 - 1 / 298.257223563)];

/** The column-major matrix from the scene's axes (z up, x turned by `heading` from the east, `scale` metres a unit) to
 * ECEF at `lon`, `lat`, `height`: east, north, up there */
const placement = (lon: number, lat: number, height: number, heading: number, scale: number): number[] => {
  const [l, p, h] = [(lon * Math.PI) / 180, (lat * Math.PI) / 180, (heading * Math.PI) / 180];
  const n = A / Math.sqrt(1 - E2 * Math.sin(p) ** 2);
  const origin = [
    (n + height) * Math.cos(p) * Math.cos(l),
    (n + height) * Math.cos(p) * Math.sin(l),
    (n * (1 - E2) + height) * Math.sin(p),
  ];
  const east = [-Math.sin(l), Math.cos(l), 0];
  const north = [-Math.sin(p) * Math.cos(l), -Math.sin(p) * Math.sin(l), Math.cos(p)];
  const up = [Math.cos(p) * Math.cos(l), Math.cos(p) * Math.sin(l), Math.sin(p)];
  // Clockwise from the north: x from the east toward the south as the heading grows
  const x = east.map((e, i) => (e * Math.cos(h) - (north[i] ?? 0) * Math.sin(h)) * scale);
  const y = north.map((v, i) => (v * Math.cos(h) + (east[i] ?? 0) * Math.sin(h)) * scale);
  const z = up.map((v) => v * scale);

  return [...x, 0, ...y, 0, ...z, 0, ...origin, 1];
};

/** `url` against the page's address: the tileset is a `data:` URL, which resolves nothing */
const absolute = (url: string): string => {
  const base = typeof document === 'undefined' ? undefined : document.baseURI;

  return URL.canParse(url, base) ? new URL(url, base).href : url;
};

/** A 4 × 4 column-major matrix with its y and z axes turned over (a half turn about x) */
const turnedOver = (m: number[]): number[] => m.map((v, i) => (i >= 4 && i < 12 ? -v : v));

/** The tileset of one tile holding the file, as a `data:` URL for `addTiles3d` */
export const splatsTileset = (options: SplatsOptions): string => {
  const { url, position, heading = 0, scale = 1, up = 'y', radius = 100 } = options;
  const [lon, lat, height = 0] = position;
  const placed = placement(lon, lat, height, heading, scale);
  // y up as a glTF's (the decoder turns it to z up); y down turned over after it, z up as it is
  const transform = up === '-y' ? turnedOver(placed) : placed;
  const tileset = {
    asset: { version: '1.1', gltfUpAxis: up === 'z' ? 'Z' : 'Y' },
    geometricError: 0,
    root: {
      boundingVolume: { sphere: [0, 0, 0, radius] },
      geometricError: 0,
      refine: 'REPLACE',
      transform,
      content: { uri: absolute(url) },
    },
  };

  return `data:application/json,${encodeURIComponent(JSON.stringify(tileset))}`;
};

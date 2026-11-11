/** NITF files on the map (`GeoMap.addNitf`): each image placed by its corners as a raster layer (`nitf.ts`) */

import type { NitfImage } from '../data/nitf.ts';
import type { Layer } from '../layers/layers.ts';
import type { RasterLayer } from '../layers/raster.ts';
import type { GeoMap } from '../map.ts';
import type { TileGrid } from './grid.ts';
import { openNitf, TILE } from './nitf.ts';

type LonLat = [lon: number, lat: number];

/** An image's place: a column and row (fractions of its size) to a longitude and latitude, bilinear between its
 * corners */
const bilinear = ([tl, tr, br, bl]: [LonLat, LonLat, LonLat, LonLat], u: number, v: number): LonLat => [
  (1 - v) * ((1 - u) * tl[0] + u * tr[0]) + v * ((1 - u) * bl[0] + u * br[0]),
  (1 - v) * ((1 - u) * tl[1] + u * tr[1]) + v * ((1 - u) * bl[1] + u * br[1]),
];

/** The column and row fractions of a longitude and latitude in an image (the bilinear map inverted, Newton's method) */
const inverseBilinear = (corners: [LonLat, LonLat, LonLat, LonLat], [lon, lat]: LonLat): [number, number] => {
  let [u, v] = [0.5, 0.5];

  for (let i = 0; i < 8; i += 1) {
    const [x, y] = bilinear(corners, u, v);
    const [tl, tr, br, bl] = corners;
    // The derivatives along u and along v
    const du: LonLat = [
      (1 - v) * (tr[0] - tl[0]) + v * (br[0] - bl[0]),
      (1 - v) * (tr[1] - tl[1]) + v * (br[1] - bl[1]),
    ];
    const dv: LonLat = [
      (1 - u) * (bl[0] - tl[0]) + u * (br[0] - tr[0]),
      (1 - u) * (bl[1] - tl[1]) + u * (br[1] - tr[1]),
    ];
    const det = du[0] * dv[1] - du[1] * dv[0];

    if (Math.abs(det) < 1e-18) break;

    const [ex, ey] = [lon - x, lat - y];

    u += (ex * dv[1] - ey * dv[0]) / det;
    v += (du[0] * ey - du[1] * ex) / det;
    if (Math.abs(ex) + Math.abs(ey) < 1e-12) break;
  }

  return [u, v];
};

/** An image's grid: its pixels (x its columns, y minus its rows) placed by its corners, a level each halving */
export const nitfGrid = (image: NitfImage): TileGrid | undefined => {
  const { corners, columns, rows } = image;

  if (!corners) return undefined;

  const levels = Math.max(0, Math.ceil(Math.log2(Math.max(columns, rows) / TILE)));
  const lons = corners.map(([lon]) => lon);
  const lats = corners.map(([, lat]) => lat);

  return {
    crs: {
      forward: (lonLat) => {
        const [u, v] = inverseBilinear(corners, lonLat);

        return [u * columns, -v * rows];
      },
      inverse: ([x, y]) => bilinear(corners, x / columns, -y / rows),
    },
    matrices: Array.from({ length: levels + 1 }, (_, level) => {
      const size = TILE * 2 ** level;

      return {
        id: level,
        resolution: 2 ** level,
        origin: [0, 0] as [number, number],
        tileWidth: TILE,
        tileHeight: TILE,
        matrixWidth: Math.ceil(columns / size),
        matrixHeight: Math.ceil(rows / size),
      };
    }),
    bounds: [Math.min(...lons), Math.min(...lats), Math.max(...lons), Math.max(...lats)],
  };
};

/** Options of `GeoMap.addNitf` */
export interface NitfOptions {
  /** The file's URL (a `blob:` URL of a file dropped on the page) */
  url: string;
  /** Its images drawn, by their index (default all those with corners) */
  images?: number[];
  opacity?: number;
  /** Credits, HTML */
  attribution?: string;
  /** Under this layer */
  before?: Layer;
}

/** The URL made absolute against the page: the workers read the file too */
const absolute = (url: string): string => {
  const location: unknown = Reflect.get(globalThis, 'location');
  const base = typeof location === 'object' && location !== null ? Reflect.get(location, 'href') : undefined;

  try {
    return typeof base === 'string' ? new URL(url, base).href : url;
  } catch {
    return url;
  }
};

/** @internal `GeoMap.addNitf`: each image placed by its corners as a raster layer */
export const nitfLayers = async (map: Pick<GeoMap, 'addRaster'>, options: NitfOptions): Promise<RasterLayer[]> => {
  const url = absolute(options.url);
  const { file } = await openNitf(url);
  const indexes = options.images ?? file.images.map((_, i) => i);

  return indexes.flatMap((index) => {
    const image = file.images[index];
    const grid = image && nitfGrid(image);

    return grid
      ? [
          map.addRaster({
            url: `nitf://${url}/${index}/{z}/{x}/{y}`,
            grid,
            ...(options.opacity === undefined ? {} : { opacity: options.opacity }),
            ...(options.attribution ? { attribution: options.attribution } : {}),
            ...(options.before ? { before: options.before } : {}),
          }),
        ]
      : [];
  });
};

/** The OGC API examples' services: public demonstrations of OGC API - Features and OGC API - Tiles (CORS open) */

import type { OgcSource, Style } from 'isard';

/** ldproxy's demonstration of the vineyards of Rhineland-Palatinate: features (Parts 1 to 3) and vector tiles */
export const VINEYARDS = 'https://demo.ldproxy.net/vineyards';

/** Its collection */
export const COLLECTION = 'vineyards';

/** The wine regions of its vineyards (`region`, a queryable: filtered by CQL2) */
export const REGIONS = ['Mosel', 'Rheinhessen', 'Pfalz', 'Nahe', 'Mittelrhein', 'Ahr'];

/** The tileset of its vector tiles, in Web Mercator */
export const VINEYARD_TILES = `${VINEYARDS}/collections/vineyards/tiles/WebMercatorQuad`;

/** Its vector tilesets, the one in another grid than Web Mercator taken by `tileMatrixSet`: `AdV_25832`, the German
 * surveys' tiling in ETRS89 / UTM zone 32N (EPSG:25832) */
export const VINEYARD_TILESETS = `${VINEYARDS}/collections/vineyards/tiles`;
export const VINEYARD_GRID = 'AdV_25832';

/** The style of the vineyards from a tileset: filled, outlined */
export const vineyardStyle = (vineyards: OgcSource): Style => ({
  version: 8,
  sources: { vineyards },
  layers: [
    {
      id: 'fills',
      type: 'fill',
      source: 'vineyards',
      'source-layer': 'vineyards',
      paint: { 'fill-color': '#7b2d5b', 'fill-opacity': 0.5 },
    },
    {
      id: 'outlines',
      type: 'line',
      source: 'vineyards',
      'source-layer': 'vineyards',
      paint: { 'line-color': '#3d0f2b', 'line-width': 1.5 },
    },
  ],
});

/** Where the example looks: the Moselle's bends at Bernkastel-Kues */
export const MOSEL = { center: [7.06, 49.925] as [number, number], zoom: 13 };

/** The credit of the vineyards' data */
export const VINEYARD_CREDIT = 'Vineyards: Landwirtschaftskammer Rheinland-Pfalz, ldproxy';

/** CubeWerx's demonstration of OGC API - Tiles over Daraa (Syria), the OGC's testbed data: a mosaic of images as a
 * map tileset, the roads as a vector tileset (their tiles' layer `TransportationGroundCrv`); each a list of tilesets,
 * its Web Mercator one taken */
export const DARAA = 'https://test.cubewerx.com/cubewerx/cubeserv/demo/ogcapi/Daraa';
export const MOSAIC_TILES = `${DARAA}/collections/Daraa_mosaic_2019/map/tiles`;
export const ROAD_TILES = `${DARAA}/collections/TransportationGroundCrv/tiles`;
/** Their credit */
export const DARAA_CREDIT = 'Daraa: OGC testbed data, CubeWerx';

/** The vineyards' color */
export const WINE = '#7b2d5b';

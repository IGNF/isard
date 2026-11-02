/** The OGC API examples' services: public demonstrations of OGC API - Features and OGC API - Tiles (CORS open) */

/** ldproxy's demonstration of the vineyards of Rhineland-Palatinate: features (Parts 1 to 3) and vector tiles */
export const VINEYARDS = 'https://demo.ldproxy.net/vineyards';

/** Its collection */
export const COLLECTION = 'vineyards';

/** The wine regions of its vineyards (`region`, a queryable: filtered by CQL2) */
export const REGIONS = ['Mosel', 'Rheinhessen', 'Pfalz', 'Nahe', 'Mittelrhein', 'Ahr'];

/** The tileset of its vector tiles, in Web Mercator */
export const VINEYARD_TILES = `${VINEYARDS}/collections/vineyards/tiles/WebMercatorQuad`;

/** CubeWerx's demonstration of OGC API - Tiles over Daraa (Syria), the OGC's testbed data: a mosaic of images as a
 * map tileset, the roads as a vector tileset (their tiles' layer `TransportationGroundCrv`); each a list of tilesets,
 * its Web Mercator one taken */
export const DARAA = 'https://test.cubewerx.com/cubewerx/cubeserv/demo/ogcapi/Daraa';
export const MOSAIC_TILES = `${DARAA}/collections/Daraa_mosaic_2019/map/tiles`;
export const ROAD_TILES = `${DARAA}/collections/TransportationGroundCrv/tiles`;

/** The vineyards' color */
export const WINE = '#7b2d5b';

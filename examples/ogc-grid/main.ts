/**
 * Vector tiles in another grid (#252): the vineyards of the Moselle from ldproxy's OGC API - Tiles, its tileset in
 * ETRS89 / UTM zone 32N (`AdV_25832`, the German surveys' tiling) as the source of a style (`ogcSource(url,
 * { tileMatrixSet })`), its tiles redrawn as Web Mercator ones by the map's workers: each from the tiles of about its
 * size, every point taken through UTM to longitudes and latitudes, cut to the tile.
 */
import { GeoMap, ogcSource } from 'isard';
import { MOSEL, VINEYARD_CREDIT, VINEYARD_GRID, VINEYARD_TILESETS, vineyardStyle } from '../shared/ogcapi.ts';
import { element } from '../shared/page.ts';

const map = await GeoMap.create(element('map'), { ...MOSEL, basemap: 'osm-positron', projection: 'mercator' });
const vineyards = await ogcSource(VINEYARD_TILESETS, { tileMatrixSet: VINEYARD_GRID });

map.vectorTiles({ style: vineyardStyle(vineyards), attribution: VINEYARD_CREDIT }).vectors();

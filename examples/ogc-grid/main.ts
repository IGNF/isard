/**
 * Vector tiles in another grid (#252): Cologne's land use from North Rhine-Westphalia's cadastre as OGC API - Tiles
 * (Geobasis NRW), its tileset in ETRS89 / UTM zone 32N (`AdV_25832`, the German surveys' tiling) as the source of a
 * style (`ogcSource(url, { tileMatrixSet })`), its tiles redrawn as Web Mercator ones by the map's workers: each from
 * the tiles of about its size, every point taken through UTM to longitudes and latitudes, cut to the tile.
 */
import { GeoMap, ogcSource } from 'isard';
import { COLOGNE, LAND_USE_GRID, LAND_USE_TILESETS, landUseStyle, NRW_CREDIT } from '../shared/ogcapi.ts';
import { element } from '../shared/page.ts';

const map = await GeoMap.create(element('map'), { ...COLOGNE, basemap: 'osm-positron', projection: 'mercator' });
const cadastre = await ogcSource(LAND_USE_TILESETS, { tileMatrixSet: LAND_USE_GRID });

map.vectorTiles({ style: landUseStyle(cadastre), attribution: NRW_CREDIT }).vectors();

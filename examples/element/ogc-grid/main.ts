/**
 * Vector tiles in another grid (#252): Cologne's land use from North Rhine-Westphalia's cadastre, an OGC API - Tiles
 * tileset in UTM zone 32N (`ogcSource(url, { tileMatrixSet })`), redrawn as Web Mercator tiles by the map's workers.
 *
 * As a web component: `<isard-map>` in the page (index.html), its options as attributes, the map awaited from it
 * (`ready`).
 */
import { ogcSource } from 'isard';
import { defineIsardMap } from 'isard/element';
import { LAND_USE_GRID, LAND_USE_TILESETS, landUseStyle, NRW_CREDIT } from '../../shared/ogcapi.ts';
import { mapElement } from '../../shared/page.ts';

defineIsardMap();

const map = await mapElement().ready;
const cadastre = await ogcSource(LAND_USE_TILESETS, { tileMatrixSet: LAND_USE_GRID });

map.vectorTiles({ style: landUseStyle(cadastre), attribution: NRW_CREDIT }).vectors();

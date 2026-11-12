/**
 * Vector tiles in another grid (#252): the Moselle's vineyards from an OGC API - Tiles tileset in UTM zone 32N
 * (`ogcSource(url, { tileMatrixSet })`), redrawn as Web Mercator tiles by the map's workers.
 *
 * As a web component: `<isard-map>` in the page (index.html), its options as attributes, the map awaited from it
 * (`ready`).
 */
import { ogcSource } from 'isard';
import { defineIsardMap } from 'isard/element';
import { VINEYARD_CREDIT, VINEYARD_GRID, VINEYARD_TILESETS, vineyardStyle } from '../../shared/ogcapi.ts';
import { mapElement } from '../../shared/page.ts';

defineIsardMap();

const map = await mapElement().ready;
const vineyards = await ogcSource(VINEYARD_TILESETS, { tileMatrixSet: VINEYARD_GRID });

map.vectorTiles({ style: vineyardStyle(vineyards), attribution: VINEYARD_CREDIT }).vectors();

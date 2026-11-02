/**
 * OGC API - Tiles: two collections' tilesets read from their metadata (`ogcTiles`: their tiles' URL template, their
 * levels, their kind), their Web Mercator one taken from each list. A mosaic of images over Daraa (a map tileset) as a
 * raster layer (`ogcMapTiles`), under its roads (a vector tileset) as the source of a MapLibre style
 * (`ogcSource`), drawn as geometry (`vectors()`). CubeWerx's demonstration, the OGC's testbed data.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the map awaited from
 * it (`ready`).
 */

import { ogcMapTiles, ogcSource } from 'isard';
import { defineIsardMap } from 'isard/element';
import { MOSAIC_TILES, ROAD_TILES } from '../../shared/ogcapi.ts';
import { mapElement } from '../../shared/page.ts';

defineIsardMap();

const map = await mapElement().ready;

map.addRaster(await ogcMapTiles(MOSAIC_TILES, { attribution: 'Daraa: OGC testbed data, CubeWerx' }));
map
  .vectorTiles({
    style: {
      version: 8,
      sources: { roads: await ogcSource(ROAD_TILES) },
      layers: [
        {
          id: 'roads',
          type: 'line',
          source: 'roads',
          'source-layer': 'TransportationGroundCrv',
          paint: { 'line-color': '#ffcc33', 'line-width': 2 },
        },
      ],
    },
    attribution: 'Daraa: OGC testbed data, CubeWerx',
  })
  .vectors();

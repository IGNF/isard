/**
 * OGC API - Tiles: two collections' tilesets read from their metadata (`ogcTiles`: their tiles' URL template, their
 * levels, their kind), their Web Mercator one taken from each list. A mosaic of images over Daraa (a map tileset) as a
 * raster layer (`ogcMapTiles`), under its roads (a vector tileset) as the source of a MapLibre style
 * (`ogcVectorSource`), drawn as geometry (`vectors()`). CubeWerx's demonstration, the OGC's testbed data.
 */
import { GeoMap, ogcMapTiles, ogcVectorSource } from 'isard';
import { MOSAIC_TILES, ROAD_TILES } from '../shared/ogcapi.ts';
import { element } from '../shared/page.ts';

const map = await GeoMap.create(element('map'), {
  center: [36.105, 32.615],
  zoom: 14,
  basemap: 'none',
  projection: 'mercator',
});

map.addRaster(await ogcMapTiles(MOSAIC_TILES, { attribution: 'Daraa: OGC testbed data, CubeWerx' }));
map
  .vectorTiles({
    style: {
      version: 8,
      sources: { roads: await ogcVectorSource(ROAD_TILES) },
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

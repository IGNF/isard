"""OGC API - Tiles: two collections' tilesets read from their metadata in the page, their Web Mercator one taken from
each list: a mosaic of images over Daraa (a map tileset) as a raster layer (`ogcMapTiles`), under its roads (a vector
tileset) as the source of a MapLibre style (`ogcVectorSource`), drawn as geometry. CubeWerx's demonstration, the OGC's
testbed data."""

from isard_map import Map

DARAA = "https://test.cubewerx.com/cubewerx/cubeserv/demo/ogcapi/Daraa"
CREDIT = "Daraa: OGC testbed data, CubeWerx"

m = Map(center=(36.105, 32.615), zoom=14, basemap="none", projection="mercator")
isard = m.module("isard")
m.js.add_raster(isard.ogc_map_tiles(f"{DARAA}/collections/Daraa_mosaic_2019/map/tiles", attribution=CREDIT))
roads = isard.ogc_vector_source(f"{DARAA}/collections/TransportationGroundCrv/tiles")
style = {
    "version": 8,
    "sources": {"roads": roads},
    "layers": [
        {
            "id": "roads",
            "type": "line",
            "source": "roads",
            "source-layer": "TransportationGroundCrv",
            "paint": {"line-color": "#ffcc33", "line-width": 2},
        }
    ],
}
m.vector_tiles(style=style, attribution=CREDIT).vectors()
m

"""Vector tiles in another grid (#252): the Moselle's vineyards from ldproxy's OGC API - Tiles, its tileset in ETRS89 /
UTM zone 32N (`AdV_25832`, the German surveys' tiling) as the source of a style (`ogc_source(url, tile_matrix_set=…)`,
read in the page), its tiles redrawn as Web Mercator ones by the map's workers, filled and outlined."""

from isard_map import Map

VINEYARDS = "https://demo.ldproxy.net/vineyards/collections/vineyards/tiles"
CREDIT = "Vineyards: Landwirtschaftskammer Rheinland-Pfalz, ldproxy"

m = Map(center=(7.06, 49.925), zoom=13, basemap="osm-positron", projection="mercator")
isard = m.module("isard")
style = {
    "version": 8,
    "sources": {"vineyards": isard.ogc_source(VINEYARDS, tile_matrix_set="AdV_25832")},
    "layers": [
        {
            "id": "fills",
            "type": "fill",
            "source": "vineyards",
            "source-layer": "vineyards",
            "paint": {"fill-color": "#7b2d5b", "fill-opacity": 0.5},
        },
        {
            "id": "outlines",
            "type": "line",
            "source": "vineyards",
            "source-layer": "vineyards",
            "paint": {"line-color": "#3d0f2b", "line-width": 1.5},
        },
    ],
}
m.vector_tiles(style=style, attribution=CREDIT).vectors()
m

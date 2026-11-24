"""Vector tiles in another grid (#252): Cologne's land use from North Rhine-Westphalia's cadastre as OGC API - Tiles
(Geobasis NRW), its tileset in ETRS89 / UTM zone 32N (`AdV_25832`, the German surveys' tiling) as the source of a
style (`ogc_source(url, tile_matrix_set=…)`, read in the page), its tiles redrawn as Web Mercator ones by the map's
workers, filled by their use and outlined."""

from isard_map import Map

LAND_USE = "https://ogc-api.nrw.de/lika/v1/collections/nutzung/tiles"
CREDIT = "Cadastre: Geobasis NRW, Bezirksregierung Köln (dl-de/zero-2-0)"

# The land use's colors, by its use (`nutzart`); others grey
USES = {
    "Wohnbaufläche": "#ecc9a4",
    "Fläche gemischter Nutzung": "#e3b48c",
    "Industrie- und Gewerbefläche": "#c9a9cc",
    "Fläche besonderer funktionaler Prägung": "#dba3a3",
    "Sport-, Freizeit- und Erholungsfläche": "#b5d99c",
    "Friedhof": "#a3c696",
    "Wald": "#7cae76",
    "Gehölz": "#95bf8b",
    "Landwirtschaft": "#efe9b3",
    "Fließgewässer": "#94c1e6",
    "Stehendes Gewässer": "#94c1e6",
    "Hafenbecken": "#94c1e6",
    "Straßenverkehr": "#ffffff",
    "Weg": "#f6f3ec",
    "Platz": "#f1ede5",
    "Bahnverkehr": "#cbc6be",
}

m = Map(center=(6.962, 50.938), zoom=15, basemap="osm-positron", projection="mercator")
isard = m.module("isard")
style = {
    "version": 8,
    "sources": {"cadastre": isard.ogc_source(LAND_USE, tile_matrix_set="AdV_25832")},
    "layers": [
        {
            "id": "uses",
            "type": "fill",
            "source": "cadastre",
            "source-layer": "nutzung",
            "paint": {
                "fill-color": ["match", ["get", "nutzart"], *[v for use in USES.items() for v in use], "#dddddd"]
            },
        },
        {
            "id": "parcels",
            "type": "line",
            "source": "cadastre",
            "source-layer": "nutzung",
            "paint": {"line-color": "#8c7f73", "line-width": 0.5},
        },
    ],
}
m.vector_tiles(style=style, attribution=CREDIT).vectors()
m

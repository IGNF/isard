"""Vector basemaps: OpenFreeMap's Positron drawn from its vector tiles (OpenStreetMap data, the OpenMapTiles schema),
and a subset of the style on its own raster layer, restyled: the rivers and water areas in a strong blue, over the
basemap (they could go over a flood layer). Or the style's own water layers drawn as geometry (`vectors()`): sharp at
any zoom, recolored without cutting the tiles again, a river picked by a click."""

from isard_map import Map, js

BLUE = "#2f7fc4"

m = Map(center=(1.909, 47.902), zoom=13, basemap="osm-positron", projection="mercator")

# The rivers of the basemap's data, drawn by their own layers (the style's source and its source layers)
tiles = m.vector_tiles()
rivers = tiles.raster(
    layers=js("() => false"),
    extra_layers=[
        {
            "id": "water",
            "type": "fill",
            "source-layer": "water",
            "paint": {"fill-color": BLUE, "fill-opacity": 0.55},
        },
        {
            "id": "rivers",
            "type": "line",
            "source-layer": "waterway",
            "layout": {"line-cap": "round", "line-join": "round"},
            "paint": {"line-color": BLUE, "line-width": {"stops": [[10, 1], [16, 5]]}},
        },
    ],
)

# The same rivers as geometry: the style's water layers (Positron's `water` and `waterway`), recolored at run time
water = tiles.vectors(layers=js("(layer) => ['water', 'waterway'].includes(layer['source-layer'] ?? '')"))
water.set_paint_property("water", "fill-color", BLUE)
water.set_paint_property("waterway", "line-color", BLUE)
water.set_visible(False)
# The rivers as geometry in place of the raster layer:
# rivers.set_style(opacity=0)
# water.set_visible(True)

# A river or a lake picked: its name in a popup
popup = m.new("Popup")


def name(click):
    """The name of the water under a click, if it has one"""

    def show(hit):
        label = (((hit or {}).get("feature") or {}).get("properties") or {}).get("name")
        if isinstance(label, str) and click["lonLat"]:
            popup.set_lon_lat(click["lonLat"]).set_text(label).add_to(m)
        else:
            popup.remove()

    m.pick_feature(click["point"], {"layers": [water]}, then=show)


m.on("click", name)
m

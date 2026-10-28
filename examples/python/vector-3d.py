"""A 3D vector map: Paris drawn from OpenFreeMap's Liberty style entirely as geometry, its buildings raised with
roofs generated from their outlines, the trees of its parks and woods, their shadows on a summer evening, its labels
over them. A click picks a building, a road or a park and names its style layer."""

import datetime

from isard_map import Map, ref

m = Map(
    center=(2.3376, 48.8606),
    zoom=16.2,
    pitch=65,
    bearing=30,
    basemap="none",
    # A summer evening, the 21st of June at 19:15 in Paris: the sun low in the west, the shadows long toward the east
    sun={"date": datetime.datetime(2026, 6, 21, 17, 15)},
)

tiles = m.vector_tiles(style=ref("OPENFREEMAP_STYLES.liberty"))
# The buildings with roofs generated from their outlines (the tiles have no roof shapes)
city = tiles.vectors(roofs="generated")
# The buildings opaque: the style's let the streets and their labels show through them
city.set_paint_property("building-3d", "fill-extrusion-opacity", 1)

tiles.trees(colors={"crown": [0.2, 0.42, 0.12, 1]})
tiles.lamps()
tiles.furniture()
tiles.labels()


def describe(click):
    """What is under a click: the feature's style layer and its name or height"""
    m.pick_feature(click["point"], {"layers": [city]}, then=lambda hit: hit and print(hit["feature"]["layer"]))


m.on("click", describe)
m

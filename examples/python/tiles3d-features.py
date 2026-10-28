"""3D Tiles features: a city of blocks from the 3D Tiles samples (Cesium's, b3dm with batch tables) picked one by one,
each with its properties (`pick_feature` on a 3D Tiles layer: the batch table of 3D Tiles 1.0, the property table of
`EXT_structural_metadata` in 1.1); the layer tinted by a color (`set_style(color=…)`), or each building colored by its
height (`set_style(feature_color=…)`: a thematic map, the color of each feature from its properties)."""

from isard_map import Map, js

m = Map(
    center=(-75.6123, 40.0425),
    zoom=17.6,
    pitch=55,
    bearing=30,
    basemap="osm-positron",
    projection="mercator",
    tiles3d=True,
)
city = m.js.add_tiles3d(
    url="https://raw.githubusercontent.com/CesiumGS/3d-tiles-samples/main/1.0/TilesetWithRequestVolume/city/tileset.json",
    color="#9ec5fe",
)

# A building's color by its height (its batch table's `Height`): < 9 m, 9–10.5 m, 10.5–12 m, ≥ 12 m; none without one
HEIGHT_COLOR = js(
    """(p) => typeof p.Height !== 'number' ? undefined
      : p.Height < 9 ? '#fde725' : p.Height < 10.5 ? '#5ec962' : p.Height < 12 ? '#21918c' : '#3b528b'"""
)
# By height: city.set_style(feature_color=HEIGHT_COLOR); another tint: city.set_style(color="#f4a261")


def describe(hit):
    """A building's properties, its numbers rounded"""
    properties = (((hit or {}).get("feature") or {}).get("properties")) or {}
    for name, value in properties.items():
        print(f"{name}: {round(value, 6) if isinstance(value, float) else value}")


m.on("click", lambda click: m.pick_feature(click["point"], {"layers": [city]}, then=describe))
m

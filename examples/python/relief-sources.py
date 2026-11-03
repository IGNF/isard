"""A relief of several sources: the IGN's terrain model (RGE ALTI, France only) composed over the worldwide Terrain
Tiles, where the IGN's has no altitudes (Italy and Switzerland, beyond the Mont Blanc); `PIT` digs a pit within a
polygon (`mode: "subtract"`). `terrain` with `sources` lays each over those before it, in the tiles of the relief: the
Sentinel-2 image draped over it follows the composed surface."""

from isard_map import Map

SENTINEL = "https://sentinel-cogs.s3.us-west-2.amazonaws.com/sentinel-s2-l2a-cogs/31/T/GL/2025/8/S2A_31TGL_20250808_0_L2A/TCI.tif"
PIT = True

sources = [{"model": "terrain-tiles"}, {"model": "ign"}]
if PIT:
    ring = [[6.688, 45.906], [6.702, 45.905], [6.704, 45.912], [6.69, 45.913], [6.688, 45.906]]
    sources.append({"height": 250, "mode": "subtract", "mask": {"type": "Polygon", "coordinates": [ring]}})

# The pit close up: the relief's tiles are three levels coarser than the image
camera = (
    dict(center=(6.696, 45.909), zoom=14.2, pitch=55, bearing=135)
    if PIT
    else dict(center=(6.87, 45.85), zoom=11.6, pitch=64, bearing=200)
)
m = Map(
    **camera,
    basemap="osm-positron",
    terrain={"sources": sources},
    projection="mercator",
)
m.add("raster", url=SENTINEL, attribution="Copernicus Sentinel-2 data 2025 (ESA)")
m

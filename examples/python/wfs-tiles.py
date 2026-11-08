"""A WFS followed as the camera moves: the BD TOPO's buildings of Paris asked for tile by tile around the view, raised
to their height; never the whole city at once."""

from isard_map import Map, js

m = Map(
    center=(2.3376, 48.8606),
    zoom=15.6,
    pitch=55,
    bearing=-20,
    basemap="ign-plan-grey-vector",
    projection="mercator",
)
buildings = m.js.add_extrusions(
    data={"type": "FeatureCollection", "features": []}, height=js("(p) => p.hauteur ?? 6"), color="#d9d6cc"
)
m.follow_wfs(buildings, type_name="BDTOPO_V3:batiment", zoom=16)
m

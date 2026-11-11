"""Elevations from DTED (#267): the relief of the Mont Blanc read from a DTED level 1 cell (`.dt1`: 1201 x 1201 posts
3" apart over its degree), composed over the worldwide Terrain Tiles (`terrain` and its `sources`): within the cell's
degree its heights, beyond it the tiles'."""

from isard_map import Map, prop

COPERNICUS = "Copernicus DEM GLO-30 © DLR e.V. 2010-2014, Airbus 2014-2018, Copernicus"
DTED = "https://cdn.jsdelivr.net/gh/graffkevin/isard-data@v8/dted/n45e006.dt1"

m = Map(
    center=(6.87, 45.86),
    zoom=11.4,
    pitch=66,
    bearing=150,
    basemap="ign-ortho",
    terrain={"sources": [{"model": "terrain-tiles"}, {"url": DTED, "attribution": COPERNICUS}]},
    projection="mercator",
)
# The summit named, on the cell's relief
summit = {
    "type": "FeatureCollection",
    "features": [
        {
            "type": "Feature",
            "properties": {"name": "Mont Blanc"},
            "geometry": {"type": "Point", "coordinates": [6.8652, 45.8326]},
        }
    ],
}
m.add("symbols", data=summit, text=prop("name"), size=14, color="#1f2933", halo_color="#fff", halo_width=2)
m

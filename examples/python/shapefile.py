"""A Shapefile: the communes around Lyon from the IGN's ADMIN EXPRESS, a zipped Shapefile in Lambert-93, read with
geopandas (reprojected to longitudes and latitudes from its .prj as it goes to the map), colored by their population
through a ramp of values, outlined, named."""

import pathlib

import geopandas
from isard_map import Map, prop

communes = geopandas.read_file(pathlib.Path(__file__).parent.parent / "shapefile" / "communes-lyon.zip")

m = Map(center=(4.87, 45.79), zoom=10.4, projection="mercator")
# One value per feature, colored by the ramp
m.add_fills(
    communes,
    color="#999",
    opacity=0.6,
    ramp=[[0, "#fff5eb"], [5_000, "#fdbe85"], [20_000, "#fd8d3c"], [100_000, "#d94701"], [500_000, "#7f2704"]],
    values=communes["population"].tolist(),
)
m.add_lines(communes, color="#fff", width=[[9, 0.5], [14, 2]])
m.add(
    "symbols",
    communes,
    text=prop("nom_offici"),
    size=[[10, 10], [14, 14]],
    color="#1d2433",
    halo_color="#fff",
    halo_width=1.5,
    min_zoom=10.5,
)
m

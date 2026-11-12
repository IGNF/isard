"""A polar view (#252): the map drawn flat in NSIDC's north polar stereographic projection (`projection="EPSG:3413"`),
Greenland as the Arctic's maps draw it, its grid in kilometres, the pointer's coordinates in it, the compass facing its
north. The data stays Web Mercator's: past 85° of latitude, the pole left blank."""

from isard_map import Map

POLAR = "EPSG:3413"

m = Map(center=(-40, 74), zoom=2.6, projection=POLAR)
m.add_crs_grid(crs=POLAR)
m.add_control(m.new("NavigationControl", north=POLAR), "top-right")
m.add_control(m.new("CoordinatesControl", crs=POLAR, label="EPSG:3413"), "bottom-left")
m

"""OGC API - Features: the vineyards of the Moselle from an OGC API - Features service (ldproxy's demonstration of the
vineyards of Rhineland-Palatinate), filtered by the server (a CQL2 filter: `region = 'Mosel'`), read as a GeoDataFrame
(`ogc_features`, its pages followed by their `next` links), drawn as fills and outlines."""

from isard_map import Map, ogc_features

WINE = "#7b2d5b"

# Another region: "Rheinhessen", "Pfalz", "Nahe", "Mittelrhein", "Ahr"
vineyards = ogc_features("https://demo.ldproxy.net/vineyards", "vineyards", filter="region = 'Mosel'")

m = Map(center=(7.45, 49.85), zoom=8.2, basemap="osm-positron", projection="mercator")
m.add_fills(vineyards, color=WINE, opacity=0.45)
m.add_lines(vineyards, color=WINE, width=1)
m

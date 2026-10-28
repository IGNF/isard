"""Swipe: two states of a place on either side of a line. The IGN orthophotos of 1950-1965 over today's (Saint-Denis
and the Stade de France, built since), the old ones shown left of the line only (`set_swipe`), the line in the middle
of the map."""

from isard_map import Map, js

m = Map(center=(2.3601, 48.9245), zoom=15.5, basemap="ign-ortho", projection="mercator")
old = m.add_raster(m.module("isard").geoplateforme_wmts("ORTHOIMAGERY.ORTHOPHOTOS.1950-1965", max_zoom=18))

# The line in the middle, kept there as the map changes size (another place: position=300, CSS pixels from the left)
m.set_swipe(position=js("map.getContainer().clientWidth / 2"), layers=[old])
m.on("resize", lambda size: m.set_swipe(position=size["width"] / 2, layers=[old]))
m

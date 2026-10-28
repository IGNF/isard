"""Paris by night: the 3D vector map of OpenFreeMap's Liberty style (`vectors()`, `trees()`, `labels()`) once the sun
has set (a date of the night): the scene in the blue of the night, the windows of the buildings lit floor by floor, the
streets glowing, the labels over them. The night falls by itself as the sun sets, the lights coming on."""

import datetime

from isard_map import Map, ref

m = Map(
    center=(2.3322, 48.8705),
    zoom=16.4,
    pitch=70,
    bearing=-20,
    basemap="none",
    # The 21st of June, 23:30 in Paris
    sun={"date": datetime.datetime(2026, 6, 21, 21, 30)},
)
# Another hour of the day (UTC), the sun where it stands then: the evening at 21:00 in Paris
# m.set_sun(date=datetime.datetime(2026, 6, 21, 19, 0))

tiles = m.vector_tiles(style=ref("OPENFREEMAP_STYLES.liberty"))
city = tiles.vectors(roofs="generated")
# The buildings opaque: the style's let the streets and their labels show through them (`fill-extrusion-opacity` 0.8)
city.set_paint_property("building-3d", "fill-extrusion-opacity", 1)

tiles.trees(colors={"crown": [0.2, 0.42, 0.12, 1]})
tiles.lamps()
tiles.furniture()
tiles.labels()
m

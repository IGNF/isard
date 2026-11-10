"""Camera controls: the gestures set in the map's options (`gestures`: the wheel off, so that the notebook scrolls over
the map; the turn twice as fast), changed later with `set_gestures`."""

from isard_map import Map

m = Map(
    center=(2.3499, 48.853),
    zoom=16.5,
    pitch=50,
    bearing=-20,
    projection="mercator",
    basemap="osm-liberty",
    gestures={"scroll_zoom": False, "rotate_speed": 2},
)
# Later: the double click off, while a drawing takes them
m.set_gestures(double_click_zoom=False)
m

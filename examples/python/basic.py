"""A map in a notebook: the Château de Vincennes, marked; a click moves the camera there."""

from isard_map import Map

VINCENNES = (2.4358, 48.8427)

m = Map(center=VINCENNES, zoom=15, projection="mercator")
m.add_circles(
    {
        "type": "Feature",
        "properties": {"name": "Château de Vincennes"},
        "geometry": {"type": "Point", "coordinates": VINCENNES},
    },
    color="#e8590c",
    radius=8,
    stroke_color="#fff",
    stroke_width=2,
)


def follow(click):
    """A click elsewhere: a short move there"""
    if click["lon_lat"]:
        m.ease_to(center=click["lon_lat"], duration=500)


m.on_click(follow)
m

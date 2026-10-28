"""3D panels: elements of the page standing in 3D (`Panel`, any element: a video, an iframe, a page): a photo 40
metres wide on the forecourt of the Sacré-Cœur and a sign below it, both facing the camera's first view; markers raised
30 and 60 metres above the ground, their stems down to it (`Marker`'s `height`). Placed after each frame by a CSS 3D
transform from the camera."""

import json

from isard_map import Map, js

PHOTO = "https://www.itowns-project.org/itowns-sample-data-small/images/140616/Paris-140616_0740-300-00001_0000482.jpg"

m = Map(
    center=(2.3431, 48.8858),
    zoom=17.2,
    pitch=62,
    bearing=160,
    basemap="ign-plan-grey-vector",
    terrain={"model": "ign"},
    projection="mercator",
)


def element(tag, style, **properties):
    """An element made in the page: its CSS and its properties (`src`, `textContent`…)"""
    made = {**properties, "style": style}
    return js(f"Object.assign(document.createElement({json.dumps(tag)}), {json.dumps(made)})")


# Any element stands in 3D: a video, an iframe, a page; here a photo of a street of Paris
screen = element(
    "img",
    "display: block; width: 480px; height: 270px; object-fit: cover; border: 6px solid #1d2433; background: #000",
    src=PHOTO,
    alt="A street of Paris",
)
m.new("Panel", element=screen, width=40, heading=340, height=4).set_lon_lat([2.3431, 48.8861]).add_to(m)

sign = element(
    "div",
    "width: 320px; height: 120px; display: flex; align-items: center; justify-content: center; background: #1c7ed6;"
    " color: #fff; font: 600 30px system-ui, sans-serif; border: 4px solid #fff",
    textContent="Square Louise-Michel",
)
m.new("Panel", element=sign, width=30, heading=340, height=2).set_lon_lat([2.3433, 48.8848]).add_to(m)

for lon_lat, height in [((2.3418, 48.8859), 30), ((2.3446, 48.8857), 60)]:
    m.new("Marker", height=height).set_lon_lat(list(lon_lat)).add_to(m)
m
